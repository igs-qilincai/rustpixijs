//! What is drawn into: color, samples, depth and stencil, and when they have to be kept.

mod pass;

use rpixi_core::interface::{AttachmentSetId, ColorAttachment, DepthStencilAttachment, TextureId};
use rpixi_core::shapes::Rectangle;

pub use pass::{Clear, DrawPass};

use crate::gpu::{Gpu, PassTimes};
use crate::registry::{GpuResources, ScratchTexture};
use crate::texture::{Blitter, ScratchPool};

/// Depth and stencil in one texture, which all backends support together with multisampling.
pub const DEPTH_STENCIL: wgpu::TextureFormat = wgpu::TextureFormat::Depth24PlusStencil8;

/// Like PixiJS, which has no other number of samples either.
const SAMPLES: u32 = 4;

/// Scissors are in physical pixels. Reverse them within the viewport, including when
/// the viewport starts partway down the image.
pub(crate) fn flipped_top(top: u32, height: u32, y: u32, h: u32) -> u32 {
    top + height
        .saturating_sub(y.saturating_sub(top))
        .saturating_sub(h)
}

/// How many samples an antialiased target of this format gets.
pub(crate) fn sample_count(gpu: &Gpu, format: wgpu::TextureFormat, antialias: bool) -> u32 {
    let needed = wgpu::TextureFormatFeatureFlags::MULTISAMPLE_X4
        | wgpu::TextureFormatFeatureFlags::MULTISAMPLE_RESOLVE;
    if antialias && gpu.format_features(format).flags.contains(needed) {
        SAMPLES
    } else {
        1
    }
}

/// How a pass begins and ends.
#[derive(Clone, Copy, Debug)]
pub(crate) struct PassOptions {
    /// Straight red, green, blue and alpha. `None` keeps what is there.
    pub clear: Option<[f32; 4]>,
    pub clear_depth: bool,
    pub clear_stencil: bool,
    /// Whether the pass needs depth and stencil.
    pub depth_stencil: bool,
    /// Number of consecutive colors actually bound for this pass.
    pub color_count: usize,
    /// Whether somebody reads the image after this pass.
    pub resolve: bool,
    /// Whether no other pass of the same call follows.
    pub last: bool,
}

/// The pixels of a part of a target: left, top, width and height. `frame` is in logical units of the first mipmap level,
/// `size` is that of the level in pixels.
///
/// Ported from PixiJS v8.24.0 src/rendering/renderers/shared/renderTarget/RenderTargetSystem.ts (MIT, see
/// THIRD_PARTY_NOTICES.md).
pub(crate) fn frame_pixels(
    frame: &Rectangle,
    resolution: f32,
    mip_level: u32,
    size: (u32, u32),
) -> [u32; 4] {
    let scale = 1_i64 << mip_level.min(62);
    // Like upstream, which cuts off the fraction instead of rounding down. That matters for negative numbers.
    let pixels = |length: f32| (f64::from(length) * f64::from(resolution) + 0.5) as i32 as i64;
    let part = |start: f32, length: f32, available: u32| {
        let mut start = pixels(start).div_euclid(scale);
        let mut length = -(-pixels(length)).div_euclid(scale);
        if start < 0 {
            length += start;
            start = 0;
        }
        let available = i64::from(available.max(1));
        let start = start.min(available - 1);
        (start as u32, length.min(available - start).max(1) as u32)
    };
    let (x, width) = part(frame.x, frame.width, size.0);
    let (y, height) = part(frame.y, frame.height, size.1);
    [x, y, width, height]
}

/// A color target with everything that belongs to it.
///
/// A multisampled target can only be continued with its samples. If all that is left is the resolved image, edges
/// drawn later are blended with colors that are blended already. So samples, depth and stencil are kept after every
/// pass, unless it is certain that nobody draws into the target again.
#[derive(Debug)]
pub(crate) struct Attachments {
    color: wgpu::TextureView,
    pub(crate) additional: Vec<(TextureId, Attachments)>,
    /// Whether `color` is an image of a window.
    is_window: bool,
    /// The image of a window that cannot be read, and the texture that `color` is instead.
    window: Option<(wgpu::TextureView, ScratchTexture)>,
    width: u32,
    height: u32,
    /// The part to draw into: left, top, width and height in pixels.
    viewport: [u32; 4],
    /// The mipmap level and the layer of the texture.
    place: (u32, u32),
    /// Applies to a single call. Cleared before the target is returned to the store.
    flip_y: bool,
    settings: Option<Box<DrawSettings>>,
    samples: u32,
    /// Whether the pixels are not premultiplied.
    straight: bool,
    /// Whether nothing is drawn after the last pass of a call without clearing.
    once: bool,
    multisampled: Option<ScratchTexture>,
    depth_stencil: Option<ScratchTexture>,
    /// Set that most recently wrote the automatic depth and stencil samples.
    automatic_owner: Option<AttachmentSetId>,
    /// Borrowed for one render call. Never enters the scratch texture pool.
    pub(crate) explicit: Option<Box<(DepthStencilAttachment, wgpu::TextureView)>>,
    /// Whether something was drawn. Otherwise the content counts as transparent.
    drawn: bool,
    samples_kept: bool,
    depth_kept: bool,
    stencil_kept: bool,
}

#[derive(Debug)]
struct DrawSettings {
    set: Option<AttachmentSetId>,
    color: ColorAttachment,
    clear_depth: Option<bool>,
    clear_stencil: Option<bool>,
}

impl Attachments {
    /// `once` promises that the target is cleared before it is drawn into again.
    pub const fn new(
        color: wgpu::TextureView,
        (width, height): (u32, u32),
        samples: u32,
        once: bool,
    ) -> Self {
        Self {
            color,
            additional: Vec::new(),
            is_window: false,
            window: None,
            width,
            height,
            viewport: [0, 0, width, height],
            place: (0, 0),
            flip_y: false,
            settings: None,
            samples,
            straight: false,
            once,
            multisampled: None,
            depth_stencil: None,
            automatic_owner: None,
            explicit: None,
            drawn: false,
            samples_kept: false,
            depth_kept: false,
            stencil_kept: false,
        }
    }

    pub const fn color(&self) -> &wgpu::TextureView {
        &self.color
    }

    /// The part to draw into: left, top, width and height in pixels.
    pub const fn viewport(&self) -> [u32; 4] {
        self.viewport
    }

    /// `None` for everything.
    pub fn set_viewport(&mut self, part: Option<[u32; 4]>) {
        self.viewport = part.unwrap_or([0, 0, self.width, self.height]);
    }

    /// Which mipmap level and layer of its texture the image is.
    pub const fn set_place(&mut self, mip_level: u32, layer: u32) {
        self.place = (mip_level, layer);
    }

    pub fn configure(
        &mut self,
        set: Option<AttachmentSetId>,
        color: ColorAttachment,
        flip_y: bool,
        clear_depth: Option<bool>,
        clear_stencil: Option<bool>,
    ) {
        self.flip_y = flip_y;
        self.settings = Some(Box::new(DrawSettings {
            set,
            color,
            clear_depth,
            clear_stencil,
        }));
    }

    pub const fn flip_y(&self) -> bool {
        self.flip_y
    }

    pub fn end_draw(&mut self) {
        self.flip_y = false;
        self.settings = None;
        self.explicit = None;
    }

    pub fn scissor(&self, rect: [u32; 4]) -> [u32; 4] {
        if !self.flip_y {
            return rect;
        }
        let [x, y, w, h] = rect;
        let [_, top, _, height] = self.viewport;
        [x, flipped_top(top, height, y, h), w, h]
    }

    /// The whole image, to copy from.
    pub fn copy_source(&self) -> wgpu::TexelCopyTextureInfo<'_> {
        let (mip_level, z) = self.place;
        wgpu::TexelCopyTextureInfo {
            mip_level,
            origin: wgpu::Origin3d { x: 0, y: 0, z },
            ..self.color.texture().as_image_copy()
        }
    }

    pub const fn set_straight(&mut self, straight: bool) {
        self.straight = straight;
    }

    /// A straight color as the target holds it.
    fn stored(&self, color: [f64; 4]) -> wgpu::Color {
        // wgpu panics in the browser if a number is not finite.
        let finite = |value: f64| {
            if value.is_finite() {
                value.clamp(f32::MIN as f64, f32::MAX as f64)
            } else {
                0.0
            }
        };
        let [red, green, blue, alpha]: [f64; 4] = color.map(finite);
        let factor = if self.straight { 1.0 } else { alpha };
        wgpu::Color {
            r: red * factor,
            g: green * factor,
            b: blue * factor,
            a: alpha,
        }
    }

    pub const fn samples(&self) -> u32 {
        self.samples
    }

    /// What pipelines draw into, for filters that begin their own passes.
    pub fn output(&self) -> &wgpu::TextureView {
        self.multisampled
            .as_ref()
            .map_or(&self.color, |texture| &texture.view)
    }

    pub fn depth_slice(&self) -> Option<u32> {
        (self.output().texture().dimension() == wgpu::TextureDimension::D3).then_some(self.place.1)
    }

    pub fn depth_only(&self) -> bool {
        self.color.texture().format().is_depth_stencil_format()
    }

    /// Depth from the last drawing pass, when that pass stored it.
    pub(crate) fn kept_depth(&self) -> Option<&wgpu::Texture> {
        self.depth_stencil
            .as_ref()
            .filter(|_| self.depth_kept)
            .map(|d| d.view.texture())
    }

    /// Move a set's retained samples into its newly added depth texture. A
    /// different set over the same color must not inherit this automatic buffer.
    pub(crate) fn take_automatic_depth(&mut self, set: AttachmentSetId) -> Option<ScratchTexture> {
        if self.automatic_owner != Some(set) || !self.depth_kept || !self.stencil_kept {
            return None;
        }
        self.automatic_owner = None;
        self.depth_kept = false;
        self.stencil_kept = false;
        self.depth_stencil.take()
    }

    pub fn depth_stencil(&self) -> Option<&wgpu::TextureView> {
        self.explicit
            .as_deref()
            .map(|(_, view)| view)
            .or_else(|| self.depth_stencil.as_ref().map(|texture| &texture.view))
    }

    /// Continues with another empty image of the same size and format, such as the next one of a window.
    pub fn replace_color(&mut self, color: wgpu::TextureView) {
        match &mut self.window {
            Some((window, _)) => *window = color,
            None => self.color = color,
        }
        self.forget_content();
    }

    pub const fn set_window(&mut self) {
        self.is_window = true;
    }

    /// Whether [`Attachments::make_readable`] can be used.
    pub const fn is_window(&self) -> bool {
        self.is_window
    }

    /// Whether the target can be drawn into after the call, without clearing.
    pub const fn is_kept(&self) -> bool {
        !self.once
    }

    /// Whether backdrops can be copied from it.
    pub fn is_readable(&self) -> bool {
        let usage = self.color.texture().usage();
        usage.contains(wgpu::TextureUsages::COPY_SRC)
    }

    /// From now on, draws into a texture that can be read. It starts empty. [`Attachments::show`] has to copy it into
    /// the image of the window.
    ///
    /// Like `useBackBuffer` of PixiJS, but only for windows that need it.
    pub fn make_readable(
        &mut self,
        gpu: &Gpu,
        resources: &mut GpuResources,
        pool: &mut ScratchPool,
    ) {
        let format = self.color.texture().format();
        let (width, height) = (self.width, self.height);
        let texture = if self.once {
            pool.exact(gpu, resources, width, height, format, 1)
        } else {
            resources.create_scratch(
                gpu,
                &ScratchPool::descriptor(width, height, format, 1, gpu.is_gl()),
            )
        };
        let window = std::mem::replace(&mut self.color, texture.view.clone());
        self.window = Some((window, texture));
        self.forget_content();
    }

    /// Ends a call. Returns whether the window got a copy.
    pub fn show(
        &mut self,
        gpu: &Gpu,
        pool: &mut ScratchPool,
        blitter: &mut Blitter,
        encoder: &mut wgpu::CommandEncoder,
    ) -> bool {
        let Some((window, _)) = &self.window else {
            return false;
        };
        blitter.copy(gpu, encoder, &self.color, self.place, window);
        if self.once
            && let Some((window, texture)) = self.window.take()
        {
            self.color = window;
            pool.recycle(&texture);
        }
        true
    }

    /// Counts as if something had been drawn already.
    pub const fn assume_content(&mut self) {
        self.drawn = true;
    }

    /// Counts as if nothing had been drawn yet.
    pub const fn forget_content(&mut self) {
        self.drawn = false;
        self.samples_kept = false;
        self.depth_kept = false;
        self.stencil_kept = false;
    }

    /// Creates what a pass needs and is still missing.
    fn complete(
        &mut self,
        gpu: &Gpu,
        resources: &mut GpuResources,
        pool: &mut ScratchPool,
        depth_stencil: bool,
    ) {
        let (width, height) = (self.width, self.height);
        let format = self.color.texture().format();
        let mut create = |format| {
            if self.once {
                return pool.exact(gpu, resources, width, height, format, self.samples);
            }
            let descriptor = wgpu::TextureDescriptor {
                label: Some("attachment"),
                ..ScratchPool::descriptor(width, height, format, self.samples, gpu.is_gl())
            };
            resources.create_scratch(gpu, &descriptor)
        };
        if self.samples > 1 && self.multisampled.is_none() && !self.depth_only() {
            self.multisampled = Some(create(format));
            self.samples_kept = false;
        }
        if depth_stencil && self.depth_stencil.is_none() && self.explicit.is_none() {
            self.depth_stencil = Some(create(DEPTH_STENCIL));
            self.depth_kept = false;
            self.stencil_kept = false;
        }
    }

    /// Prepares the target for somebody who begins passes without [`Attachments::begin`]. Returns whether the first one
    /// has to clear it, because there is nothing in it yet.
    pub fn open(
        &mut self,
        gpu: &Gpu,
        resources: &mut GpuResources,
        pool: &mut ScratchPool,
        blitter: &mut Blitter,
        encoder: &mut wgpu::CommandEncoder,
        depth_stencil: bool,
    ) -> bool {
        self.complete(gpu, resources, pool, depth_stencil);
        let is_empty = !std::mem::replace(&mut self.drawn, true);
        if let Some(samples) = &self.multisampled {
            if !is_empty && !self.samples_kept {
                blitter.copy(gpu, encoder, &self.color, self.place, &samples.view);
            }
            self.samples_kept = true;
        }
        is_empty
    }

    /// Whether something was drawn that is still there.
    pub const fn has_content(&self) -> bool {
        self.drawn
    }

    /// Gives everything except for the image back to the pool, after the last pass.
    pub fn recycle(&mut self, pool: &mut ScratchPool) {
        if self.once {
            for texture in [self.multisampled.take(), self.depth_stencil.take()]
                .into_iter()
                .flatten()
            {
                pool.recycle(&texture);
            }
        }
    }

    fn prepare_color(
        &mut self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        blitter: &mut Blitter,
        options: &PassOptions,
    ) -> wgpu::LoadOp<wgpu::Color> {
        let transparent = wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT);
        let mut clear = options.clear.map(|channels| channels.map(f64::from));
        if let Some(settings) = &self.settings {
            if settings.color.load {
                clear = None;
            } else if clear.is_some() && settings.color.clear_value.is_some() {
                clear = settings.color.clear_value;
            }
        }
        let load = match clear {
            Some(color) => wgpu::LoadOp::Clear(self.stored(color)),
            None if !self.drawn => transparent,
            None => {
                // Somebody else drew the image, or it was drawn when the target had no samples.
                if let Some(samples) = &self.multisampled
                    && !self.samples_kept
                {
                    blitter.copy(gpu, encoder, &self.color, self.place, &samples.view);
                }
                wgpu::LoadOp::Load
            }
        };
        self.samples_kept = self.multisampled.is_some() && !(self.once && options.last);
        self.drawn = true;
        load
    }

    fn color_attachment(
        &self,
        load: wgpu::LoadOp<wgpu::Color>,
        options: &PassOptions,
    ) -> wgpu::RenderPassColorAttachment<'_> {
        let keep = !(self.once && options.last);
        let store = |keep| {
            if keep {
                wgpu::StoreOp::Store
            } else {
                wgpu::StoreOp::Discard
            }
        };
        match &self.multisampled {
            Some(samples) => wgpu::RenderPassColorAttachment {
                view: &samples.view,
                depth_slice: None,
                resolve_target: options.resolve.then_some(&self.color),
                ops: wgpu::Operations {
                    load,
                    store: store(keep),
                },
            },
            None => wgpu::RenderPassColorAttachment {
                view: &self.color,
                depth_slice: self.depth_slice(),
                resolve_target: None,
                ops: wgpu::Operations {
                    load,
                    store: wgpu::StoreOp::Store,
                },
            },
        }
    }

    /// Begins a pass that draws into the target.
    pub fn begin<'e>(
        &mut self,
        gpu: &Gpu,
        resources: &mut GpuResources,
        pool: &mut ScratchPool,
        blitter: &mut Blitter,
        encoder: &'e mut wgpu::CommandEncoder,
        options: &PassOptions,
    ) -> wgpu::RenderPass<'e> {
        self.complete(gpu, resources, pool, options.depth_stencil);
        let clear_depth = self
            .settings
            .as_mut()
            .and_then(|settings| settings.clear_depth.take())
            .unwrap_or(options.clear_depth);
        let clear_stencil = self
            .settings
            .as_mut()
            .and_then(|settings| settings.clear_stencil.take())
            .unwrap_or(options.clear_stencil);
        let mut loads = [wgpu::LoadOp::Load; 4];
        let depth_only = self.depth_only();
        if !depth_only {
            loads[0] = self.prepare_color(gpu, encoder, blitter, options);
        }
        for (index, (_, other)) in self.additional.iter_mut().enumerate() {
            other.complete(gpu, resources, pool, false);
            loads[index + 1] = other.prepare_color(gpu, encoder, blitter, options);
        }
        let keep = !(self.once && options.last);
        let store = |keep| {
            if keep {
                wgpu::StoreOp::Store
            } else {
                wgpu::StoreOp::Discard
            }
        };
        let explicit = self.explicit.as_ref().map(|pair| pair.0);
        let depth_kept = (explicit.is_some() || self.depth_kept) && !clear_depth;
        let stencil_kept = (explicit.is_some() || self.stencil_kept) && !clear_stencil;
        let set = self.settings.as_ref().and_then(|settings| settings.set);
        if explicit.is_some() {
            // A different set may use its own explicit buffer between draws.
            if self.automatic_owner == set {
                self.automatic_owner = None;
            }
        } else if options.depth_stencil {
            self.automatic_owner = set;
        }
        if explicit.is_none() {
            // A pass without depth or stencil keeps the previous scratch attachment
            // unless the caller cleared it. An explicit attachment never replaces it.
            self.depth_kept = if options.depth_stencil {
                keep
            } else {
                depth_kept
            };
            self.stencil_kept = if options.depth_stencil {
                keep
            } else {
                stencil_kept
            };
        }
        let depth_stencil = self
            .depth_stencil()
            .filter(|_| options.depth_stencil)
            .map(|view| wgpu::RenderPassDepthStencilAttachment {
                view,
                depth_ops: (!explicit.is_some_and(|d| d.depth_read_only)).then(|| {
                    wgpu::Operations {
                        load: if depth_kept {
                            wgpu::LoadOp::Load
                        } else {
                            wgpu::LoadOp::Clear(explicit.map_or(1., |d| d.depth_clear_value))
                        },
                        store: store(keep),
                    }
                }),
                stencil_ops: (!explicit.is_some_and(|d| d.stencil_read_only)).then(|| {
                    wgpu::Operations {
                        load: if stencil_kept {
                            wgpu::LoadOp::Load
                        } else {
                            wgpu::LoadOp::Clear(
                                explicit.map_or(0, |d| u32::from(d.stencil_clear_value)),
                            )
                        },
                        store: store(keep),
                    }
                }),
            });
        let mut colors = [const { None }; 4];
        for (i, target) in (!depth_only)
            .then_some(&*self)
            .into_iter()
            .chain(self.additional.iter().map(|(_, a)| a))
            .enumerate()
        {
            colors[i] = Some(target.color_attachment(loads[i], options));
        }
        let mut colors = &colors[..usize::from(!depth_only) + self.additional.len()];
        if colors.len() > options.color_count {
            // Secondary attachments only need their load, clear and resolve here.
            // No geometry is replayed, so stencil and depth update exactly once.
            drop(encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("preserve secondary colors"),
                color_attachments: &colors[options.color_count..],
                ..Default::default()
            }));
            colors = &colors[..options.color_count];
        }
        let times = gpu.time_next_pass();
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("rpixi"),
            color_attachments: colors,
            depth_stencil_attachment: depth_stencil,
            timestamp_writes: times.as_ref().map(PassTimes::writes),
            occlusion_query_set: None,
            multiview_mask: None,
        });
        if self.viewport != [0, 0, self.width, self.height] {
            let [x, y, width, height] = self.viewport.map(|length| length as f32);
            pass.set_viewport(x, y, width, height, 0.0, 1.0);
        }
        pass
    }

    pub fn release(self, resources: &mut GpuResources) {
        // The pool owns the others.
        if !self.once {
            let copied = self.window.map(|(_, texture)| texture);
            for texture in [self.multisampled, self.depth_stencil, copied]
                .into_iter()
                .flatten()
            {
                resources.release_texture(texture.handle);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flipped_coordinate_uses_the_viewport_origin() {
        assert_eq!(super::flipped_top(7, 12, 7, 4), 15);
        assert_eq!(super::flipped_top(7, 12, 15, 4), 7);
        assert_eq!(super::flipped_top(7, 12, 10, 6), 10);
    }

    #[test]
    fn frames_are_rounded_and_stay_inside() {
        let pixels = |x, y, width, height, resolution, mip_level, size| {
            let frame = Rectangle::new(x, y, width, height);
            frame_pixels(&frame, resolution, mip_level, size)
        };
        let size = (64, 64);
        assert_eq!(pixels(4.0, 8.0, 16.0, 12.0, 1.0, 0, size), [4, 8, 16, 12]);
        assert_eq!(pixels(4.0, 8.0, 16.0, 12.0, 2.0, 0, size), [8, 16, 32, 24]);
        assert_eq!(pixels(0.4, 0.5, 9.5, 9.4, 1.0, 0, size), [0, 1, 10, 9]);
        // Smaller levels cover at least the same area.
        assert_eq!(pixels(3.0, 4.0, 5.0, 6.0, 1.0, 1, (32, 32)), [1, 2, 3, 3]);
        assert_eq!(pixels(8.0, 8.0, 1.0, 1.0, 1.0, 6, (1, 1)), [0, 0, 1, 1]);
        assert_eq!(pixels(8.0, 8.0, 1.0, 1.0, 1.0, 99, (1, 1)), [0, 0, 1, 1]);
        // What sticks out is cut off, but one pixel remains.
        assert_eq!(pixels(-4.0, 60.0, 16.0, 16.0, 1.0, 0, size), [0, 60, 13, 4]);
        assert_eq!(pixels(80.0, 0.0, 8.0, 0.0, 1.0, 0, size), [63, 0, 1, 1]);
        assert_eq!(pixels(-9.0, -9.0, 4.0, -4.0, 1.0, 0, size), [0, 0, 1, 1]);
        let (max, nan) = (f32::INFINITY, f32::NAN);
        assert_eq!(pixels(-max, nan, max, nan, 1.0, 0, size), [0, 0, 1, 1]);
        assert_eq!(pixels(0.0, max, max, max, 1.0, 0, size), [0, 63, 64, 1]);
    }
}

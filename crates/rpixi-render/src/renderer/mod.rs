//! The renderer that applications use.

mod record;
mod reopen;
mod screen;

use std::collections::HashSet;
use std::rc::Rc;
use std::time::Duration;

use rpixi_core::bounds::Bounds;
use rpixi_core::graphics::GraphicsDrawing;
use rpixi_core::interface::{
    CaptureOptions, CapturedImage, Counters, Filter, LocalFuture, PipeId, RenderError, RenderFrame,
    RenderGroupId, RenderOptions, RenderTarget, Renderer, RendererInfo, SamplerStyle, Texture,
    TextureDescriptor, TextureId, TextureLibrary, TextureRegion, TextureSource,
};
use rpixi_core::math::Matrix;
use rpixi_core::shapes::Rectangle;

pub use reopen::{NewDevice, Reopening};
use screen::ScreenSurface;

use crate::batch::Batcher;
use crate::buffer::Patches;
use crate::extract::{Readback, Released, check_format};
use crate::filter::{self, FilterTools, Surroundings};
use crate::gpu::{Gpu, GpuError, GpuOptions, Parts, Screen};
use crate::graphics;
use crate::registry::{Clock, Extensions, GpuResources, SystemClock};
use crate::render_group::{Caches, Plan};
use crate::shader::Shaders;
use crate::stats::RenderStats;
use crate::target::{Attachments, frame_pixels, sample_count};
use crate::texture::TextureStore;

/// What a renderer is created with.
pub struct RendererOptions<'a> {
    /// The window or canvas. Without one, only textures and images can be drawn.
    pub screen: Option<Screen<'a>>,
    /// Size of the screen in logical units.
    pub width: f32,
    /// Size of the screen in logical units.
    pub height: f32,
    /// Pixels per logical unit of the screen.
    pub resolution: f32,
    /// Draws the screen with multisampling. Textures and images say it for themselves.
    pub antialias: bool,
    /// Gives every target a depth buffer. Without it, only targets with something that needs one get it.
    pub depth: bool,
    /// Lets all vertices of batched elements, meshes and graphics snap to whole pixels.
    pub round_pixels: bool,
    /// Shows the screen after every call that draws into it. The next call then starts with an empty image.
    ///
    /// Turn it off to draw into the screen several times per frame, and call [`WgpuRenderer::present`] at the end
    /// of each one.
    pub auto_present: bool,
    /// Format of the screen. `None` takes the one with 8 bits per channel that the system prefers. Others can have more,
    /// but not every window has them, and WebGL2 has none.
    pub format: Option<wgpu::TextureFormat>,
    pub gpu: GpuOptions,
    /// Uses the device of another renderer instead of opening one, see [`Gpu::share`]. `gpu` then only matters for
    /// [`WgpuRenderer::reopen`], which opens a device of its own.
    pub share: Option<&'a Gpu>,
    /// Frees idle copies of resources that can be rebuilt. `None` disables automatic collection.
    pub max_idle_ms: Option<f64>,
    pub clock: Rc<dyn Clock>,
}

impl Default for RendererOptions<'_> {
    /// Like PixiJS, 800 by 600 units.
    fn default() -> Self {
        Self {
            screen: None,
            width: 800.0,
            height: 600.0,
            resolution: 1.0,
            antialias: false,
            depth: false,
            round_pixels: false,
            auto_present: true,
            format: None,
            gpu: GpuOptions::default(),
            share: None,
            max_idle_ms: Some(60_000.0),
            clock: Rc::new(SystemClock::default()),
        }
    }
}

/// How to make a texture of a part of the scene.
#[derive(Clone, Debug, PartialEq)]
pub struct GenerateTextureOptions {
    /// What to show, in the coordinates of the root. Applications usually pass the local bounds of the root.
    pub region: Rectangle,
    /// Pixels per logical unit. `None` takes that of the screen.
    pub resolution: Option<f32>,
    /// `None` takes the setting of the renderer.
    pub antialias: Option<bool>,
    /// Straight red, green, blue and alpha.
    pub clear: [f32; 4],
    pub style: SamplerStyle,
    pub generate_mipmaps: bool,
}

impl GenerateTextureOptions {
    pub fn new(region: Rectangle) -> Self {
        Self {
            region,
            resolution: None,
            antialias: None,
            clear: [0.0; 4],
            style: SamplerStyle::default(),
            generate_mipmaps: false,
        }
    }
}

/// How often to look for resources that are no longer used.
const IDLE_CHECK_MS: f64 = 30_000.0;

/// Settings preserved when the device is replaced.
struct Settings {
    antialias: bool,
    depth: bool,
    round_pixels: bool,
    auto_present: bool,
    format: Option<wgpu::TextureFormat>,
    max_idle_ms: Option<f64>,
    gc_frequency_ms: f64,
    gc_enabled: bool,
    gpu: GpuOptions,
}

type ResizeListener = Box<dyn FnMut(f32, f32, f32)>;

/// Draws scenes with wgpu.
pub struct WgpuRenderer {
    gpu: Gpu,
    info: RendererInfo,
    settings: Settings,
    screen: Option<ScreenSurface>,
    /// Of the screen, in pixels.
    size: (u32, u32),
    /// Of the screen.
    resolution: f32,
    resize_listeners: Vec<ResizeListener>,
    resources: GpuResources,
    extensions: Extensions,
    store: TextureStore,
    shaders: Shaders,
    filters: FilterTools,
    parts: Parts,
    batcher: Batcher,
    patches: Patches,
    caches: Caches,
    plan: Plan,
    stats: RenderStats,
    /// Of the calls before the last one, since somebody took them.
    earlier_stats: RenderStats,
    released: Released,
    last_idle_check_ms: f64,
    /// [`Gpu::failures`] when it was last looked at.
    known_failures: u32,
    /// Pipes that were asked for but do not exist, each of which is only logged once.
    unknown_pipes: HashSet<PipeId>,
    /// Whether filters get the padding that they ask for.
    pads_filters: bool,
    /// Whether something had to read a window that cannot be read.
    reads_window: bool,
    /// Whether it was logged that a target cannot be read.
    reported_target: bool,
}

/// Where a call draws.
enum Target {
    Texture((TextureId, u32, u32)),
    Screen,
}

/// 1 for resolutions that make no sense.
fn valid(resolution: f32) -> f32 {
    if resolution.is_finite() && resolution > 0.0 {
        resolution
    } else {
        1.0
    }
}

/// Whole pixels, 0 for sizes that make no sense.
fn to_pixels(length: f32, resolution: f32) -> u32 {
    // Casting limits the range and turns NaN into 0.
    (length * resolution).round() as u32
}

impl WgpuRenderer {
    /// Opens a device and prepares the screen.
    pub async fn new(options: RendererOptions<'_>) -> Result<Self, GpuError> {
        let (gpu, surface) = match options.share {
            Some(gpu) => gpu.share(options.screen.as_ref())?,
            None => Gpu::open(&options.gpu, options.screen.as_ref()).await?,
        };
        let resolution = valid(options.resolution);
        let size = (
            to_pixels(options.width, resolution),
            to_pixels(options.height, resolution),
        );
        // Only WebGL2 creates a surface that nobody asked for.
        let surface = surface.filter(|_| options.screen.is_some());
        let screen = surface.map(|surface| ScreenSurface::new(&gpu, surface, options.format, size));
        let mut resources = GpuResources::new(options.clock);
        let now = resources.time().now_ms();
        let mut store = TextureStore::default();
        store.scratch.set_screen(&mut resources, size, resolution);
        let mut extensions = Extensions::default();
        graphics::register(&mut extensions, options.round_pixels);
        crate::mesh::register(&mut extensions, options.round_pixels);
        filter::register(&mut extensions);
        crate::text::register(&mut extensions);
        crate::tiling::register(&mut extensions, &gpu);
        crate::particles::register(&mut extensions, options.round_pixels);
        extensions.stock_draws = true;
        Ok(Self {
            info: gpu.info(),
            gpu,
            settings: Settings {
                antialias: options.antialias,
                depth: options.depth,
                round_pixels: options.round_pixels,
                auto_present: options.auto_present,
                format: options.format,
                max_idle_ms: options.max_idle_ms.filter(|ms| ms.is_finite() && *ms >= 0.),
                gc_frequency_ms: IDLE_CHECK_MS,
                gc_enabled: true,
                gpu: options.gpu,
            },
            screen: screen.transpose()?,
            size,
            resolution,
            resize_listeners: Vec::new(),
            resources,
            extensions,
            store,
            shaders: Shaders::default(),
            filters: FilterTools::default(),
            parts: Parts::default(),
            batcher: Batcher::default(),
            patches: Patches::default(),
            caches: Caches::default(),
            plan: Plan::default(),
            stats: RenderStats::default(),
            earlier_stats: RenderStats::default(),
            released: Released::default(),
            last_idle_check_ms: now,
            known_failures: 0,
            unknown_pipes: HashSet::new(),
            pads_filters: true,
            reads_window: false,
            reported_target: false,
        })
    }

    /// The device, for creating resources to share with the renderer.
    pub const fn gpu(&self) -> &Gpu {
        &self.gpu
    }

    /// What the last call did.
    pub const fn stats(&self) -> &RenderStats {
        &self.stats
    }

    /// What all calls did since this was last asked, and starts counting again. For frames that take several calls,
    /// such as one for a texture and one for the screen. The [`Counters`] of a frame are included for each call that
    /// draws it.
    pub fn take_stats(&mut self) -> RenderStats {
        let RenderStats {
            live_textures,
            live_buffers,
            ..
        } = self.stats;
        let nothing = RenderStats {
            live_textures,
            live_buffers,
            ..RenderStats::default()
        };
        let mut all = std::mem::replace(&mut self.stats, nothing);
        all.include_earlier(&std::mem::take(&mut self.earlier_stats));
        all
    }

    /// Pipes, filters and materials. They can be added at any time.
    pub const fn extensions(&mut self) -> &mut Extensions {
        &mut self.extensions
    }

    /// The visible area in logical units.
    pub fn screen(&self) -> Rectangle {
        let (width, height) = self.size;
        Rectangle::new(
            0.0,
            0.0,
            width as f32 / self.resolution,
            height as f32 / self.resolution,
        )
    }

    /// Width and height of the screen in pixels.
    pub const fn size(&self) -> (u32, u32) {
        self.size
    }

    /// Pixels per logical unit of the screen. Pass it on as
    /// [`FrameInput::resolution`](rpixi_core::interface::FrameInput::resolution).
    pub const fn resolution(&self) -> f32 {
        self.resolution
    }

    /// Changes the size of the screen, given in logical units, and its resolution. The size is rounded to whole pixels.
    /// Nothing is shown while one side has none.
    ///
    /// Sets the size of a canvas in pixels, but not the one it has on the page.
    pub fn resize(&mut self, width: f32, height: f32, resolution: f32) {
        self.resolution = valid(resolution);
        self.size = (
            to_pixels(width, self.resolution),
            to_pixels(height, self.resolution),
        );
        let (width, height) = self.size;
        if let Some(screen) = &mut self.screen {
            screen.resize(&mut self.resources, width, height);
        }
        self.store
            .scratch
            .set_screen(&mut self.resources, self.size, self.resolution);
        let area = self.screen();
        for listener in &mut self.resize_listeners {
            listener(area.width, area.height, self.resolution);
        }
    }

    /// Calls `listener` after every [`WgpuRenderer::resize`], with the width and height of the visible area in logical
    /// units and the resolution. It stays until the renderer is dropped.
    pub fn on_resize(&mut self, listener: impl FnMut(f32, f32, f32) + 'static) {
        self.resize_listeners.push(Box::new(listener));
    }

    /// Format of the window or canvas. `None` if there is none, or if its size changed since something was drawn.
    pub fn screen_format(&self) -> Option<wgpu::TextureFormat> {
        self.screen.as_ref().and_then(ScreenSurface::format)
    }

    /// Shows what was drawn into the screen since the last call, and returns whether there was anything. Only needed if
    /// [`RendererOptions::auto_present`] is off. In a browser, it has to be called in the same task as drawing.
    pub fn present(&mut self) -> bool {
        let screen = self.screen.as_mut();
        let Some(screen) = screen.filter(|screen| screen.current().is_some()) else {
            return false;
        };
        screen.uncrop(&self.gpu);
        screen.present(&self.gpu);
        true
    }

    /// Copy depth to level zero of a single-sample depth and stencil texture.
    ///
    /// Origins and size are in pixels of the selected mip, independent of the draw
    /// frame and vertical projection. Both rectangles are clipped to their images.
    /// Pixels outside the copy and all stencil values in the destination survive.
    /// A multisampled source supplies sample zero, which WebGL2 cannot read.
    /// Use `auto_present: false` and call this before [`Self::present`] for the screen.
    pub fn copy_depth_texture(
        &mut self,
        library: &TextureLibrary,
        source: RenderTarget,
        destination: TextureId,
        src: [i32; 2],
        size: [u32; 2],
        dst: [i32; 2],
    ) -> Result<(), RenderError> {
        self.gpu.check()?;
        self.resources.time().advance();
        self.store.select(&mut self.resources, library);
        let (image, level) = match source {
            RenderTarget::Screen => {
                let screen = self.screen.as_ref().ok_or(RenderError::NoScreen)?;
                let image = screen.depth().ok_or_else(|| {
                    RenderError::Attachment(
                        "there is no pending screen depth before presentation".into(),
                    )
                })?;
                (image.clone(), 0)
            }
            RenderTarget::Texture {
                id,
                mip_level,
                layer,
                ..
            } => {
                let image = self.store.kept_depth(
                    &self.gpu,
                    &mut self.resources,
                    library,
                    &mut self.stats,
                    (id, mip_level, layer),
                )?;
                (image, 0)
            }
            RenderTarget::Attachments {
                id,
                mip_level,
                layer,
                ..
            } => {
                let (set, _) = library.render_attachments(id, mip_level, layer)?;
                if let Some(depth) = set.depth_stencil {
                    let one = library
                        .get(depth.id)
                        .is_some_and(|s| s.descriptor().mip_level_count == 1);
                    let level = if one { 0 } else { mip_level };
                    let slice = if set.colors.is_empty() { layer } else { 0 };
                    let view = self.store.depth_view(
                        &self.gpu,
                        &mut self.resources,
                        library,
                        &mut self.stats,
                        (depth.id, level, slice),
                    )?;
                    (view.texture().clone(), level)
                } else {
                    let image = self.store.kept_depth(
                        &self.gpu,
                        &mut self.resources,
                        library,
                        &mut self.stats,
                        (set.colors[0].id, mip_level, layer),
                    )?;
                    (image, 0)
                }
            }
            _ => return Err(RenderError::Attachment("unknown depth source".into())),
        };
        let dest = self.store.depth_view(
            &self.gpu,
            &mut self.resources,
            library,
            &mut self.stats,
            (destination, 0, 0),
        )?;
        let submitted = self.store.depth_copy.draw(
            &self.gpu,
            &mut self.resources,
            (&image, level),
            &dest,
            (src, size, dst),
        )?;
        if submitted {
            self.stats.buffer_uploads += 1;
            self.stats.uploaded_bytes += 16;
        }
        self.stats.passes += u32::from(submitted);
        self.stats.finish(&self.resources);
        self.gpu.check_errors()
    }

    /// Shows `texture`, which other code draws, wherever `library` has `id`.
    ///
    /// The id comes from [`TextureLibrary::create_target`], whose descriptor has the size of the texture and says how
    /// to sample it. The texture belongs to the device of [`WgpuRenderer::gpu`] and needs the usage
    /// `TEXTURE_BINDING`. Bind another one after the device was lost.
    pub fn bind_texture(
        &mut self,
        library: &TextureLibrary,
        id: TextureId,
        texture: wgpu::Texture,
    ) {
        self.store.select(&mut self.resources, library);
        self.store.bind_external(&mut self.resources, id, texture);
    }

    /// Ends what [`WgpuRenderer::bind_texture`] did and returns the texture.
    pub fn unbind_texture(
        &mut self,
        library: &TextureLibrary,
        id: TextureId,
    ) -> Option<wgpu::Texture> {
        self.store.select(&mut self.resources, library);
        self.store.unbind_external(&mut self.resources, id)
    }

    /// The copy of a texture on the GPU, for code that uses it without this renderer. It is replaced when the texture
    /// gets another size, and freed when it was not drawn for a while.
    pub fn texture(&mut self, library: &TextureLibrary, id: TextureId) -> Option<wgpu::Texture> {
        self.gpu.check().ok()?;
        self.resources.time().advance();
        self.store.select(&mut self.resources, library);
        self.store
            .prepare(&self.gpu, &mut self.resources, library, &mut self.stats, id)?;
        self.gpu.submit(self.store.take_commands());
        self.store.texture(id).cloned()
    }

    /// Draws a part of the scene into a new texture. Without a size in either direction, it still gets one pixel.
    pub fn generate_texture(
        &mut self,
        frame: &mut RenderFrame<'_>,
        options: &GenerateTextureOptions,
    ) -> Result<TextureId, RenderError> {
        let region = options.region;
        let resolution = options.resolution.map_or(self.resolution, valid);
        // PixiJS cuts off the fraction of the size in units and rounds what this means in pixels.
        let pixels =
            |length: f32| to_pixels(length.max(1.0 / resolution).trunc(), resolution).max(1);
        let (width, height) = (pixels(region.width), pixels(region.height));
        let max = self.gpu.max_texture_size();
        let error = RenderError::Size { width, height };
        if !(1..=max).contains(&width) || !(1..=max).contains(&height) {
            return Err(error);
        }
        let mip_level_count = if options.generate_mipmaps {
            width.max(height).ilog2() + 1
        } else {
            1
        };
        let descriptor = TextureDescriptor {
            resolution,
            style: options.style,
            mip_level_count,
            generate_mipmaps: options.generate_mipmaps,
            antialias: options.antialias.unwrap_or(self.settings.antialias),
            ..TextureDescriptor::new(width, height)
        };
        let id = frame
            .textures
            .create_target(descriptor)
            .map_err(|_| error)?;
        let options = RenderOptions {
            target: RenderTarget::texture(id),
            clear: Some(options.clear),
            transform: Some(Matrix::new(1.0, 0.0, 0.0, 1.0, -region.x, -region.y)),
        };
        let mut frame = RenderFrame {
            resolution,
            textures: &mut *frame.textures,
            ..*frame
        };
        let result = self.render(&mut frame, &options);
        if result.is_err() {
            frame.textures.destroy(id);
        }
        result.map(|()| id)
    }

    /// Applies filters to a texture and returns the result in a new one, like `generateFilteredTexture` of PixiJS. It
    /// belongs to the caller, and `library` can destroy it.
    ///
    /// The result is as large as the texture, so nothing is drawn beyond its edges, and padding has no effect. Its
    /// resolution is the lowest of those of the filters. `None` if there is nothing to do, because no filter is enabled
    /// or the texture is gone or empty.
    pub fn filter_texture(
        &mut self,
        library: &mut TextureLibrary,
        texture: &Texture,
        filters: &[Filter],
    ) -> Result<Option<TextureId>, RenderError> {
        let source = library.get(texture.source());
        let Some((layout, source)) = library.layout(texture).zip(source) else {
            return Ok(None);
        };
        let descriptor = source.descriptor();
        let area = filter::image::area_of(&layout);
        let mut bounds = Bounds::default();
        bounds.add_rect(&area, None);
        let around = Surroundings {
            viewport: area,
            resolution: descriptor.resolution,
            antialias: descriptor.antialias,
            max_size: self.gpu.max_texture_size(),
        };
        let usable = filter::usable(&self.extensions, filters);
        let usable = usable.map(|(_, filter, _)| (filter, 0.0));
        let area = filter::measure(usable, &bounds, &around);
        let Some((area, (groups, root))) =
            area.zip(filter::image::groups(texture, &layout, filters))
        else {
            return Ok(None);
        };
        let mut frame = RenderFrame {
            root,
            groups: &groups,
            textures: library,
            resolution: area.resolution,
            counters: Counters::default(),
        };
        let options = GenerateTextureOptions {
            resolution: Some(area.resolution),
            antialias: Some(area.antialias),
            ..GenerateTextureOptions::new(area.rect)
        };
        self.pads_filters = false;
        let result = self.generate_texture(&mut frame, &options);
        self.pads_filters = true;
        result.map(Some)
    }

    /// Reads a texture of the library back. The colors are divided by alpha, unless the texture has
    /// [`AlphaMode::Straight`](rpixi_core::interface::AlphaMode::Straight). `region` is a part of it, `None` means the
    /// whole first mipmap level.
    ///
    /// Only possible for 8-bit colors with alpha. The future behaves like that of [`Renderer::capture`].
    pub fn read_texture(
        &mut self,
        library: &TextureLibrary,
        id: TextureId,
        region: Option<TextureRegion>,
        timeout: Duration,
    ) -> LocalFuture<'static, Result<CapturedImage, RenderError>> {
        self.read_back(timeout, |renderer| {
            renderer.start_reading(library, id, region)
        })
    }

    /// Reads back what was drawn into the screen since it was last presented. Only possible while
    /// [`RendererOptions::auto_present`] is off, and with windows whose images can be copied: not with WebGL2 and some
    /// desktop drivers.
    ///
    /// Meant for checking what a window shows. [`Renderer::capture`] is better for everything else.
    pub fn read_screen(
        &mut self,
        timeout: Duration,
    ) -> LocalFuture<'static, Result<CapturedImage, RenderError>> {
        self.read_back(timeout, Self::start_reading_screen)
    }

    /// `start` submits the commands.
    fn read_back(
        &mut self,
        timeout: Duration,
        start: impl FnOnce(&mut Self) -> Result<Readback, RenderError>,
    ) -> LocalFuture<'static, Result<CapturedImage, RenderError>> {
        let scope = self
            .gpu
            .device()
            .push_error_scope(wgpu::ErrorFilter::Validation);
        self.released.free(&mut self.resources);
        let started = start(self);
        if started.is_err() {
            // Reading may have prepared mipmaps before rejecting the requested region or
            // format. Their inputs can be freed on the next call. Discard on device loss.
            let commands = self.store.take_commands();
            if commands.len() != 0 && self.gpu.check().is_ok() {
                self.gpu.submit(commands);
            }
        }
        self.stats.finish(&self.resources);
        let outcome = self.gpu.end_scope(scope);
        match started {
            Ok(readback) => {
                let clock = Rc::clone(self.resources.time().clock());
                Box::pin(readback.start(outcome, timeout, clock))
            }
            Err(error) => Box::pin(std::future::ready(Err(error))),
        }
    }

    fn start_reading_screen(&mut self) -> Result<Readback, RenderError> {
        self.gpu.check()?;
        let screen = self.screen.as_ref().ok_or(RenderError::NoScreen)?;
        let nothing = || RenderError::Gpu("nothing was drawn into the screen".to_owned());
        let texture = screen.current().ok_or_else(nothing)?;
        check_format(texture.format())?;
        if !texture.usage().contains(wgpu::TextureUsages::COPY_SRC) {
            let reason = "the images of this window cannot be read";
            return Err(RenderError::Gpu(reason.to_owned()));
        }
        let mut encoder = self
            .gpu
            .device()
            .create_command_encoder(&Default::default());
        let readback = Readback::new(
            &self.gpu,
            &mut self.resources,
            &self.released,
            &mut encoder,
            texture.as_image_copy(),
            (texture.width(), texture.height()),
            true,
        )?;
        self.gpu.submit([encoder.finish()]);
        self.gpu.check_errors()?;
        Ok(readback)
    }

    fn start_reading(
        &mut self,
        library: &TextureLibrary,
        id: TextureId,
        region: Option<TextureRegion>,
    ) -> Result<Readback, RenderError> {
        self.gpu.check()?;
        self.resources.time().advance();
        self.store.select(&mut self.resources, library);
        let unknown = || RenderError::Gpu(format!("{id:?} cannot be read"));
        let source = library.get(id).ok_or_else(unknown)?;
        let descriptor = source.descriptor();
        self.store
            .prepare(&self.gpu, &mut self.resources, library, &mut self.stats, id)
            .ok_or_else(unknown)?;
        let texture = self.store.texture(id).ok_or_else(unknown)?;
        check_format(texture.format())?;
        let region = region.unwrap_or(TextureRegion {
            width: texture.width(),
            height: texture.height(),
            ..TextureRegion::default()
        });
        let TextureRegion {
            mip_level,
            layer,
            x,
            y,
            width,
            height,
        } = region;
        let shrink = |size: u32| size.checked_shr(mip_level).unwrap_or(0).max(1);
        let ends = |start: u32, length: u32, size| {
            length > 0 && start.checked_add(length).is_some_and(|end| end <= size)
        };
        let is_inside = mip_level < texture.mip_level_count()
            && layer < descriptor.shape.layers(mip_level)
            && ends(x, width, shrink(texture.width()))
            && ends(y, height, shrink(texture.height()))
            && texture.usage().contains(wgpu::TextureUsages::COPY_SRC);
        if !is_inside {
            return Err(RenderError::Size { width, height });
        }
        let straight = descriptor.alpha_mode == rpixi_core::interface::AlphaMode::Straight;
        let mut encoder = self
            .gpu
            .device()
            .create_command_encoder(&Default::default());
        let readback = Readback::new(
            &self.gpu,
            &mut self.resources,
            &self.released,
            &mut encoder,
            wgpu::TexelCopyTextureInfo {
                texture,
                mip_level,
                origin: wgpu::Origin3d { x, y, z: layer },
                aspect: wgpu::TextureAspect::All,
            },
            (width, height),
            !straight,
        )?;
        let commands = self.store.take_commands();
        self.gpu.submit(commands.chain([encoder.finish()]));
        self.gpu.check_errors()?;
        Ok(readback)
    }

    /// Idle time before a resource can be collected, 60 seconds by default.
    /// `None` disables time-based collection.
    pub const fn max_idle_ms(&self) -> Option<f64> {
        self.settings.max_idle_ms
    }

    /// Changes the idle limit or disables collection. An invalid value is
    /// rejected without changing the schedule. A zero limit still protects
    /// resources used at the current timestamp.
    pub fn set_max_idle_ms(&mut self, limit: Option<f64>) -> bool {
        if limit.is_some_and(|ms| !ms.is_finite() || ms < 0.) {
            return false;
        }
        if self.settings.max_idle_ms.is_some() != limit.is_some() {
            self.resources.time().advance();
            self.last_idle_check_ms = self.resources.time().now_ms();
        }
        self.settings.max_idle_ms = limit;
        true
    }

    /// Whether the renderer schedules checks, including notifications
    /// to custom pipes. Enabled by default.
    pub const fn gc_enabled(&self) -> bool {
        self.settings.gc_enabled
    }

    /// Suspends or restarts scheduled checks. Like PixiJS GCSystem.enabled,
    /// leaves explicit collection available. Calling twice with the same
    /// value leaves the time of the next check alone.
    pub fn set_gc_enabled(&mut self, enabled: bool) {
        if self.settings.gc_enabled != enabled {
            self.settings.gc_enabled = enabled;
            if enabled {
                self.resources.time().advance();
                self.last_idle_check_ms = self.resources.time().now_ms();
            }
        }
    }

    /// Time between automatic checks, 30 seconds by default.
    pub const fn gc_frequency_ms(&self) -> f64 {
        self.settings.gc_frequency_ms
    }

    /// Restarts the schedule with this interval. Zero checks at the end
    /// of each call. Invalid intervals are rejected.
    pub fn set_gc_frequency_ms(&mut self, interval: f64) -> bool {
        if !interval.is_finite() || interval < 0. {
            return false;
        }
        self.resources.time().advance();
        self.last_idle_check_ms = self.resources.time().now_ms();
        self.settings.gc_frequency_ms = interval;
        true
    }

    /// Lets the GPU copy of one source survive idle time. Set `enabled`
    /// to true to allow collection again. The setting belongs to this
    /// renderer and library and survives a change of device. Explicit
    /// unloads still apply. Returns false for a deleted source.
    pub fn set_texture_auto_gc(
        &mut self,
        library: &TextureLibrary,
        id: TextureId,
        enabled: bool,
    ) -> bool {
        if !library.contains(id) {
            return false;
        }
        self.store.select(&mut self.resources, library);
        self.store.set_auto_gc(&mut self.resources, id, enabled);
        true
    }

    /// Collects idle resources now, using the same clock and limit as the
    /// scheduler. Has no effect without a device or if the idle limit is `None`.
    pub fn collect_garbage(&mut self) {
        if self.settings.max_idle_ms.is_none() || self.gpu.check().is_err() {
            return;
        }
        self.resources.time().advance();
        self.released.free(&mut self.resources);
        self.collect_at(self.resources.time().now_ms());
        self.stats.finish(&self.resources);
    }

    fn release_idle(&mut self) {
        if !self.settings.gc_enabled {
            return;
        }
        let now = self.resources.time().now_ms();
        if now - self.last_idle_check_ms < self.settings.gc_frequency_ms {
            return;
        }
        self.collect_at(now);
    }

    fn collect_at(&mut self, now: f64) {
        self.last_idle_check_ms = now;
        self.batcher.pipelines.bind_groups.release_idle();
        let max = self.settings.max_idle_ms;
        self.shaders.release_idle(&mut self.resources, max);
        self.extensions.release_idle(&mut self.resources, max);
        if let Some(max) = max {
            self.batcher.release_idle(&mut self.resources, max);
            self.store.release_idle(&mut self.resources, max);
        }
    }
}

impl Renderer for WgpuRenderer {
    fn info(&self) -> &RendererInfo {
        &self.info
    }

    fn lost(&self) -> Option<String> {
        self.gpu.lost_reason().filter(|_| !self.gpu.is_destroyed())
    }

    fn render(
        &mut self,
        frame: &mut RenderFrame<'_>,
        options: &RenderOptions,
    ) -> Result<(), RenderError> {
        self.begin(frame)?;
        let (place, attachments) = match options.target {
            RenderTarget::Screen => {
                let screen = self.screen.as_mut().ok_or(RenderError::NoScreen)?;
                let once = self.settings.auto_present;
                let attachments = screen.acquire(&self.gpu, self.settings.antialias, once)?;
                let Some(attachments) = attachments else {
                    return self.gpu.check_errors();
                };
                (Target::Screen, attachments)
            }
            RenderTarget::Attachments {
                id,
                mip_level,
                layer,
                frame: part,
                flip_y,
                clear_depth,
                clear_stencil,
            } => {
                let (set, source) = frame.textures.render_attachments(id, mip_level, layer)?;
                let mut attachments = self.store.take_set(
                    &self.gpu,
                    &mut self.resources,
                    frame.textures,
                    &mut self.stats,
                    (id, set),
                    (mip_level, layer),
                )?;
                let color = set
                    .colors
                    .first()
                    .copied()
                    .or_else(|| {
                        set.depth_stencil
                            .map(|depth| rpixi_core::interface::ColorAttachment::new(depth.id))
                    })
                    .ok_or_else(|| RenderError::Attachment("empty attachment set".into()))?;
                let place = (color.id, mip_level, layer);
                let size = source.level_size(mip_level);
                attachments.set_viewport(
                    part.map(|part| frame_pixels(&part, source.resolution, mip_level, size)),
                );
                attachments.set_place(mip_level, layer);
                attachments.configure(Some(id), color, flip_y, clear_depth, clear_stencil);
                (Target::Texture(place), attachments)
            }
            RenderTarget::Texture {
                id,
                mip_level,
                layer,
                frame: part,
            } => {
                let place = (id, mip_level, layer);
                let mut attachments = self.store.take_target(
                    &self.gpu,
                    &mut self.resources,
                    frame.textures,
                    &mut self.stats,
                    place,
                )?;
                let source = frame.textures.get(id).map(TextureSource::descriptor);
                let pixels = part.zip(source).map(|(part, source)| {
                    let size = source.level_size(mip_level);
                    frame_pixels(&part, source.resolution, mip_level, size)
                });
                attachments.set_viewport(pixels);
                attachments.set_place(mip_level, layer);
                (Target::Texture(place), attachments)
            }
            _ => return Err(RenderError::NoScreen),
        };
        let result = self.draw(
            frame,
            attachments,
            options.clear,
            options.transform,
            |_, _, _| Ok(()),
        );
        if let Some(attachments) = self.plan.take_target() {
            match place {
                Target::Texture(place) => {
                    self.store
                        .return_target(&mut self.resources, place, attachments);
                }
                Target::Screen => {
                    if let Some(screen) = &mut self.screen {
                        if self.settings.auto_present {
                            screen.present(&self.gpu);
                        } else {
                            screen.give_back(attachments);
                        }
                    }
                }
            }
        }
        self.end();
        result?;
        self.gpu.check_errors()
    }

    fn upload(&mut self, frame: &mut RenderFrame<'_>) -> Result<(), RenderError> {
        self.begin(frame)?;
        let result = self.upload_groups(frame);
        self.gpu.submit(self.store.take_commands());
        self.end();
        result?;
        self.gpu.check_errors()
    }

    fn capture(
        &mut self,
        frame: &mut RenderFrame<'_>,
        options: &CaptureOptions,
    ) -> LocalFuture<'static, Result<CapturedImage, RenderError>> {
        self.read_back(options.timeout, |renderer| {
            renderer.start_capture(frame, options)
        })
    }

    fn destroy(&mut self) {
        self.free();
        self.gpu.destroy();
    }
}

impl WgpuRenderer {
    /// Frees everything that belongs to the device.
    fn free(&mut self) {
        self.extensions.reset();
        self.screen = None;
        self.plan.clear();
        self.batcher.clear();
        self.patches = Patches::default();
        self.caches.clear();
        self.store.clear();
        self.shaders.clear();
        self.filters.clear();
        self.parts = Parts::default();
        self.resources.clear();
    }

    fn start_capture(
        &mut self,
        frame: &mut RenderFrame<'_>,
        options: &CaptureOptions,
    ) -> Result<Readback, RenderError> {
        self.begin(frame)?;
        let CaptureOptions { width, height, .. } = *options;
        let max = self.gpu.max_texture_size();
        if !(1..=max).contains(&width) || !(1..=max).contains(&height) {
            return Err(RenderError::Size { width, height });
        }
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let texture = self.resources.create_scratch(
            &self.gpu,
            &wgpu::TextureDescriptor {
                label: Some("capture"),
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                texture_binding_view_dimension: None,
                format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            },
        );
        let samples = sample_count(&self.gpu, format, options.antialias);
        let attachments = Attachments::new(texture.view.clone(), (width, height), samples, true);
        let mut readback = None;
        let result = self.draw(
            frame,
            attachments,
            Some(options.clear),
            options.transform,
            |gpu, resources, (encoder, released)| {
                let source = texture.view.texture().as_image_copy();
                let size = (width, height);
                let started = Readback::new(gpu, resources, released, encoder, source, size, true);
                readback = Some(started?);
                Ok(())
            },
        );
        drop(self.plan.take_target());
        self.resources.release_texture(texture.handle);
        self.end();
        result?;
        self.gpu.check_errors()?;
        readback.ok_or_else(|| RenderError::Gpu("nothing was drawn".to_owned()))
    }

    /// Begins a call.
    fn begin(&mut self, frame: &RenderFrame<'_>) -> Result<(), RenderError> {
        self.gpu.check()?;
        self.resources.time().advance();
        self.earlier_stats.include_earlier(&self.stats);
        self.stats = RenderStats::begin(frame.counters);
        self.released.free(&mut self.resources);
        let failures = self.gpu.failures();
        if std::mem::replace(&mut self.known_failures, failures) != failures {
            // The GPU rejects all commands that were submitted together.
            self.caches.forget(&mut self.resources);
        }
        self.store.select(&mut self.resources, frame.textures);
        Ok(())
    }

    /// Ends a call after its commands were submitted.
    fn end(&mut self) {
        self.store.scratch.end_frame();
        self.extensions.end(&mut self.resources);
        self.batcher.pipelines.bind_groups.end_call();
        self.shaders.end_call(&mut self.resources);
        self.release_idle();
        self.stats.finish(&self.resources);
    }

    /// Uploads all textures of a frame, and lets the pipes prepare its custom instructions.
    fn upload_groups(&mut self, frame: &mut RenderFrame<'_>) -> Result<(), RenderError> {
        let mut seen: HashSet<RenderGroupId> = HashSet::new();
        let mut waiting = vec![frame.root];
        let mut textures = HashSet::new();
        while let Some(id) = waiting.pop() {
            let Some(group) = frame.groups.get(id).filter(|_| seen.insert(id)) else {
                continue;
            };
            let set = &group.instructions;
            let elements = (0..set.element_count() as u32).filter_map(|index| set.element(index));
            // The graphics pipe can draw with a fallback for missing
            // textures. An explicit upload must say whether it succeeded.
            let drawings = set
                .customs()
                .iter()
                .filter(|custom| custom.pipe == GraphicsDrawing::PIPE)
                .filter_map(|custom| custom.payload.get::<GraphicsDrawing>())
                .flat_map(|drawing| drawing.textures().iter().flatten().copied());
            for texture in elements
                .filter_map(|element| element.texture)
                .chain(drawings)
            {
                if !textures.insert(texture) {
                    continue;
                }
                let prepared = self.store.prepare(
                    &self.gpu,
                    &mut self.resources,
                    frame.textures,
                    &mut self.stats,
                    texture,
                );
                if prepared.is_none() && frame.textures.contains(texture) {
                    self.gpu.check()?;
                    return Err(RenderError::Gpu(format!(
                        "cannot upload texture {texture:?}"
                    )));
                }
            }
            for instruction in set.instructions() {
                if let rpixi_core::interface::Instruction::Group(child) = instruction {
                    waiting.push(*child);
                }
            }
        }
        self.prepare_unseen(frame, &seen)
    }
}

impl Drop for WgpuRenderer {
    fn drop(&mut self) {
        self.destroy();
    }
}

//! What is drawn into: color, samples, depth and stencil, and when they have to be kept.

use crate::gpu::Gpu;
use crate::registry::{GpuResources, ScratchTexture};
use crate::texture::{Blitter, ScratchPool};

/// Depth and stencil in one texture, which all backends support together with multisampling.
pub const DEPTH_STENCIL: wgpu::TextureFormat = wgpu::TextureFormat::Depth24PlusStencil8;

/// Like PixiJS, which has no other number of samples either.
const SAMPLES: u32 = 4;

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
    /// Premultiplied. `None` keeps what is there.
    pub clear: Option<wgpu::Color>,
    /// Whether the pass needs depth and stencil.
    pub depth_stencil: bool,
    /// Whether somebody reads the image after this pass.
    pub resolve: bool,
    /// Whether no other pass of the same call follows.
    pub last: bool,
}

/// A color target with everything that belongs to it.
///
/// A multisampled target can only be continued with its samples. If all that is left is the resolved image, edges
/// drawn later are blended with colors that are blended already. So samples, depth and stencil are kept after every
/// pass, unless it is certain that nobody draws into the target again.
#[derive(Debug)]
pub(crate) struct Attachments {
    color: wgpu::TextureView,
    width: u32,
    height: u32,
    samples: u32,
    /// Whether nothing is drawn after the last pass of a call without clearing.
    once: bool,
    multisampled: Option<ScratchTexture>,
    depth_stencil: Option<ScratchTexture>,
    /// Whether something was drawn. Otherwise the content counts as transparent.
    drawn: bool,
    samples_kept: bool,
    depth_stencil_kept: bool,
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
            width,
            height,
            samples,
            once,
            multisampled: None,
            depth_stencil: None,
            drawn: false,
            samples_kept: false,
            depth_stencil_kept: false,
        }
    }

    pub const fn color(&self) -> &wgpu::TextureView {
        &self.color
    }

    pub const fn size(&self) -> (u32, u32) {
        (self.width, self.height)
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

    pub fn depth_stencil(&self) -> Option<&wgpu::TextureView> {
        self.depth_stencil.as_ref().map(|texture| &texture.view)
    }

    /// Continues with another empty image of the same size and format, such as the next one of a window.
    pub fn replace_color(&mut self, color: wgpu::TextureView) {
        self.color = color;
        self.forget_content();
    }

    /// Counts as if something had been drawn already.
    pub const fn assume_content(&mut self) {
        self.drawn = true;
    }

    /// Counts as if nothing had been drawn yet.
    pub const fn forget_content(&mut self) {
        self.drawn = false;
        self.samples_kept = false;
        self.depth_stencil_kept = false;
    }

    /// Creates what a pass needs and is still missing.
    fn complete(
        &mut self,
        gpu: &Gpu,
        resources: &mut GpuResources,
        pool: &mut ScratchPool,
        options: &PassOptions,
    ) {
        let (width, height) = (self.width, self.height);
        let format = self.color.texture().format();
        let mut create = |format| {
            if self.once {
                return pool.exact(gpu, resources, width, height, format, self.samples);
            }
            let descriptor = wgpu::TextureDescriptor {
                label: Some("attachment"),
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: self.samples,
                dimension: wgpu::TextureDimension::D2,
                texture_binding_view_dimension: None,
                format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            };
            resources.create_scratch(gpu, &descriptor)
        };
        if self.samples > 1 && self.multisampled.is_none() {
            self.multisampled = Some(create(format));
            self.samples_kept = false;
        }
        if options.depth_stencil && self.depth_stencil.is_none() {
            self.depth_stencil = Some(create(DEPTH_STENCIL));
            self.depth_stencil_kept = false;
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
        self.complete(gpu, resources, pool, options);
        let transparent = wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT);
        let load = match options.clear {
            Some(color) => wgpu::LoadOp::Clear(color),
            None if !self.drawn => transparent,
            None => {
                // Somebody else drew the image, or it was drawn when the target had no samples.
                if let Some(samples) = &self.multisampled
                    && !self.samples_kept
                {
                    blitter.copy(gpu, encoder, &self.color, &samples.view);
                }
                wgpu::LoadOp::Load
            }
        };
        let keep = !(self.once && options.last);
        let store = |keep| {
            if keep {
                wgpu::StoreOp::Store
            } else {
                wgpu::StoreOp::Discard
            }
        };
        let color = match &self.multisampled {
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
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load,
                    store: wgpu::StoreOp::Store,
                },
            },
        };
        let known = options.clear.is_none() && self.depth_stencil_kept;
        let depth_stencil = self
            .depth_stencil
            .as_ref()
            .filter(|_| options.depth_stencil)
            .map(|texture| wgpu::RenderPassDepthStencilAttachment {
                view: &texture.view,
                depth_ops: Some(wgpu::Operations {
                    load: if known {
                        wgpu::LoadOp::Load
                    } else {
                        wgpu::LoadOp::Clear(1.0)
                    },
                    store: store(keep),
                }),
                stencil_ops: Some(wgpu::Operations {
                    load: if known {
                        wgpu::LoadOp::Load
                    } else {
                        wgpu::LoadOp::Clear(0)
                    },
                    store: store(keep),
                }),
            });
        // A pass without depth and stencil leaves them as they are, except that clearing concerns them too.
        self.depth_stencil_kept = if depth_stencil.is_some() { keep } else { known };
        self.samples_kept = self.multisampled.is_some() && keep;
        self.drawn = true;
        encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("rpixi"),
            color_attachments: &[Some(color)],
            depth_stencil_attachment: depth_stencil,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        })
    }

    pub fn release(self, resources: &mut GpuResources) {
        // The pool owns the others.
        if !self.once {
            for texture in [self.multisampled, self.depth_stencil]
                .into_iter()
                .flatten()
            {
                resources.release_texture(texture.handle);
            }
        }
    }
}

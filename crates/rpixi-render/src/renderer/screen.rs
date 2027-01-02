//! The window or canvas.

use rpixi_core::interface::RenderError;

use crate::gpu::{Gpu, GpuError};
use crate::registry::GpuResources;
use crate::target::Attachments;

pub(super) struct ScreenSurface {
    surface: wgpu::Surface<'static>,
    /// What the application asked for.
    format: Option<wgpu::TextureFormat>,
    /// `None` if the size changed since.
    configuration: Option<wgpu::SurfaceConfiguration>,
    width: u32,
    height: u32,
    /// The image that is drawn next, until it is presented.
    current: Option<wgpu::SurfaceTexture>,
    /// Samples, depth and stencil that are kept between calls.
    attachments: Option<Attachments>,
}

impl ScreenSurface {
    /// Checks that the surface works, unless it has no size yet.
    pub fn new(
        gpu: &Gpu,
        surface: wgpu::Surface<'static>,
        format: Option<wgpu::TextureFormat>,
        (width, height): (u32, u32),
    ) -> Result<Self, GpuError> {
        let mut screen = Self {
            surface,
            format,
            configuration: None,
            width,
            height,
            current: None,
            attachments: None,
        };
        if width > 0 && height > 0 {
            screen.configure(gpu)?;
        }
        Ok(screen)
    }

    fn configure(&mut self, gpu: &Gpu) -> Result<(), GpuError> {
        // wgpu panics if an image is still in use.
        self.current = None;
        let configuration =
            gpu.configure_surface(&self.surface, self.format, self.width, self.height)?;
        self.configuration = Some(configuration);
        Ok(())
    }

    pub const fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    /// Takes effect when something is drawn next.
    pub fn resize(&mut self, resources: &mut GpuResources, width: u32, height: u32) {
        if (width, height) != self.size() {
            (self.width, self.height) = (width, height);
            self.configuration = None;
            if let Some(attachments) = self.attachments.take() {
                attachments.release(resources);
            }
        }
    }

    /// Lends the image to draw into. `None` if the window is hidden or has no size. `once` says that it is presented
    /// after this call.
    pub fn acquire(
        &mut self,
        gpu: &Gpu,
        antialias: bool,
        once: bool,
    ) -> Result<Option<Attachments>, RenderError> {
        if self.width == 0 || self.height == 0 {
            return Ok(None);
        }
        if self.current.is_some()
            && let Some(attachments) = self.attachments.take()
        {
            return Ok(Some(attachments));
        }
        let Some(texture) = self.next_texture(gpu)? else {
            return Ok(None);
        };
        let view = texture.texture.create_view(&Default::default());
        let samples = crate::target::sample_count(gpu, texture.texture.format(), antialias);
        self.current = Some(texture);
        let kept = self
            .attachments
            .take()
            .filter(|attachments| !once && attachments.samples() == samples);
        Ok(Some(match kept {
            Some(mut attachments) => {
                attachments.replace_color(view);
                attachments
            }
            None => {
                let mut attachments = Attachments::new(view, self.size(), samples, once);
                attachments.set_window();
                attachments
            }
        }))
    }

    fn next_texture(&mut self, gpu: &Gpu) -> Result<Option<wgpu::SurfaceTexture>, RenderError> {
        self.current = None;
        // The second attempt is for a window that changed in the meantime.
        for _ in 0..2 {
            if self.configuration.is_none() {
                self.configure(gpu).map_err(|error| match error {
                    GpuError::Lost(reason) => RenderError::Lost(reason),
                    GpuError::SurfaceSize { width, height, .. } => {
                        RenderError::Size { width, height }
                    }
                    error => RenderError::Gpu(error.to_string()),
                })?;
            }
            match self.surface.get_current_texture() {
                wgpu::CurrentSurfaceTexture::Success(texture) => return Ok(Some(texture)),
                wgpu::CurrentSurfaceTexture::Suboptimal(texture) => {
                    // Good enough for now.
                    self.configuration = None;
                    return Ok(Some(texture));
                }
                wgpu::CurrentSurfaceTexture::Timeout | wgpu::CurrentSurfaceTexture::Occluded => {
                    return Ok(None);
                }
                wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                    self.configuration = None;
                }
                wgpu::CurrentSurfaceTexture::Validation => break,
            }
        }
        gpu.check_errors()?;
        // A device that other code destroyed has none either, and wgpu drops the error that says so.
        let error = RenderError::Gpu("the window has no image to draw into".to_owned());
        Err(gpu.explain(error))
    }

    /// `None` while the size is not known to the surface.
    pub fn format(&self) -> Option<wgpu::TextureFormat> {
        self.configuration
            .as_ref()
            .map(|configuration| configuration.format)
    }

    /// The image that was not presented yet.
    pub fn current(&self) -> Option<&wgpu::Texture> {
        self.current.as_ref().map(|texture| &texture.texture)
    }

    /// The pending frame owns its depth until presentation.
    pub fn depth(&self) -> Option<&wgpu::Texture> {
        self.current.as_ref()?;
        self.attachments.as_ref()?.kept_depth()
    }

    /// Takes back what [`ScreenSurface::acquire`] lent.
    pub fn give_back(&mut self, attachments: Attachments) {
        self.attachments = Some(attachments);
    }

    /// Has to be called before [`ScreenSurface::present`] if the last pass drew something else. When presenting on
    /// WebGL2 or WGL, wgpu 31.0.1 blits the image with the scissor of that pass. An empty pass resets it. Revisit
    /// after an upgrade to a version of wgpu with <https://github.com/gfx-rs/wgpu/pull/11551>.
    pub fn uncrop(&self, gpu: &Gpu) {
        let Some(image) = self.current.as_ref().filter(|_| gpu.is_gl()) else {
            return;
        };
        let view = image.texture.create_view(&Default::default());
        let mut encoder = gpu.device().create_command_encoder(&Default::default());
        encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("uncrop"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        gpu.queue().submit([encoder.finish()]);
    }

    /// Shows what was drawn since the last call.
    pub fn present(&mut self, gpu: &Gpu) {
        if let Some(texture) = self.current.take() {
            gpu.queue().present(texture);
        }
    }
}

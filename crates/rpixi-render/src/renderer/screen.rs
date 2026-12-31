//! The window or canvas.

use rpixi_core::interface::RenderError;

use crate::gpu::{Gpu, GpuError};
use crate::registry::GpuResources;
use crate::target::Attachments;
use crate::texture::ScratchPool;

pub(super) struct ScreenSurface {
    surface: wgpu::Surface<'static>,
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
        (width, height): (u32, u32),
    ) -> Result<Self, GpuError> {
        let mut screen = Self {
            surface,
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
        let configuration = gpu.configure_surface(&self.surface, self.width, self.height)?;
        self.configuration = Some(configuration);
        Ok(())
    }

    pub const fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    /// Takes effect when something is drawn next.
    pub fn resize(
        &mut self,
        resources: &mut GpuResources,
        pool: &mut ScratchPool,
        width: u32,
        height: u32,
    ) {
        if (width, height) != self.size() {
            (self.width, self.height) = (width, height);
            self.configuration = None;
            if let Some(attachments) = self.attachments.take() {
                attachments.release(resources);
            }
            // Attachments of the old size are not needed again.
            pool.release_idle(resources, 0.0);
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
            None => Attachments::new(view, self.size(), samples, once),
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
        Err(RenderError::Gpu(
            "the window has no image to draw into".to_owned(),
        ))
    }

    /// The image that was not presented yet.
    pub fn current(&self) -> Option<&wgpu::Texture> {
        self.current.as_ref().map(|texture| &texture.texture)
    }

    /// Takes back what [`ScreenSurface::acquire`] lent.
    pub fn give_back(&mut self, attachments: Attachments) {
        self.attachments = Some(attachments);
    }

    /// Shows what was drawn since the last call.
    pub fn present(&mut self, gpu: &Gpu) {
        if let Some(texture) = self.current.take() {
            gpu.queue().present(texture);
        }
    }
}

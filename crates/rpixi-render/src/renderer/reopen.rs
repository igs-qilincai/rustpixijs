//! Starting over with a new device.

use rpixi_core::interface::Renderer;

use super::screen::ScreenSurface;
use super::{Gpu, GpuError, GpuOptions, Screen, WgpuRenderer};

/// Opens a device for a renderer without borrowing it, see [`WgpuRenderer::start_reopening`].
#[must_use = "the renderer draws nothing until it gets the new device"]
pub struct Reopening {
    options: GpuOptions,
    skipped: Vec<String>,
}

/// A device that [`Reopening::open`] has opened. Dropping it gives everything back.
pub struct NewDevice {
    gpu: Gpu,
    surface: Option<wgpu::Surface<'static>>,
}

impl Reopening {
    /// Opens the device for the window or canvas that the renderer had before, or without one.
    ///
    /// With WebGL2, this waits until the browser has restored the context of the canvas, which may never happen. Drop
    /// the future to end that.
    pub async fn open(self, screen: Option<Screen<'_>>) -> Result<NewDevice, GpuError> {
        #[cfg(all(target_arch = "wasm32", feature = "webgl"))]
        if let Some(screen) = &screen
            && self.options.backends == wgpu::Backends::GL
        {
            crate::gpu::restored(screen).await;
        }
        let opened = Gpu::open_after(&self.options, screen.as_ref(), self.skipped).await?;
        Ok(NewDevice::new(opened, screen.is_some()))
    }
}

impl NewDevice {
    fn new((gpu, surface): (Gpu, Option<wgpu::Surface<'static>>), has_screen: bool) -> Self {
        // Only WebGL2 creates a surface that nobody asked for.
        let surface = surface.filter(|_| has_screen);
        Self { gpu, surface }
    }
}

impl WgpuRenderer {
    /// Starts over with a new device after the old one was lost or destroyed. Size, settings and extensions stay.
    /// Everything is uploaded again when it is next drawn. The content of textures that only existed on the GPU is gone.
    ///
    /// With WebGL2, the canvas can be used again after its event `webglcontextrestored`, before that this fails. If it
    /// fails, the renderer stays unusable and this can be called again.
    pub async fn reopen(&mut self, screen: Option<Screen<'_>>) -> Result<(), GpuError> {
        self.destroy();
        let opened = Gpu::open(&self.settings.gpu, screen.as_ref()).await?;
        self.finish_reopening(NewDevice::new(opened, screen.is_some()))
    }

    /// The first half of [`WgpuRenderer::reopen`], for applications that go on while the device is opened.
    ///
    /// Frees everything, also the connection to the window, which can only have one. Until
    /// [`WgpuRenderer::finish_reopening`], drawing fails because the device is still lost, or destroyed if it was not.
    pub fn start_reopening(&mut self) -> Reopening {
        self.free();
        if self.gpu.lost_reason().is_none() {
            self.gpu.destroy();
        }
        let mut options = self.settings.gpu;
        if cfg!(target_arch = "wasm32") {
            // A canvas only ever has contexts of one type.
            options.backends = self.gpu.backends();
        }
        Reopening {
            options,
            skipped: self.gpu.skipped_backends().to_vec(),
        }
    }

    /// The second half of [`WgpuRenderer::reopen`]. If it fails, everything stays as it was.
    pub fn finish_reopening(&mut self, device: NewDevice) -> Result<(), GpuError> {
        let NewDevice { gpu, surface } = device;
        let screen = surface
            .map(|surface| ScreenSurface::new(&gpu, surface, self.settings.format, self.size));
        let screen = screen.transpose()?;
        // Textures of other code may have been bound in the meantime, which belong to an old device.
        self.free();
        self.screen = screen;
        self.info = gpu.info();
        self.gpu = gpu;
        Ok(())
    }
}

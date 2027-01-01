use std::any::Any;
use std::task::Waker;
use std::time::Duration;

use rpixi_core::interface::{
    CapturedImage, LocalFuture, RenderError, RenderFrame, Renderer, TextureId, TextureLibrary,
    TextureRegion,
};
use rpixi_core::shapes::Rectangle;
use rpixi_render::gpu::GpuError;
use rpixi_render::{GenerateTextureOptions, NewDevice, WgpuRenderer};

use super::device::{Opened, ScreenSource};

/// What an application needs of its renderer. Tests use the one in [`testing`](super::testing).
pub trait AppRenderer: Renderer + Any {
    /// The visible area in logical units.
    fn screen(&self) -> Rectangle;

    /// Width and height of the screen in pixels.
    fn size(&self) -> (u32, u32);

    /// Pixels per logical unit of the screen.
    fn resolution(&self) -> f32;

    /// Changes the size of the screen, given in logical units, and its resolution.
    fn resize(&mut self, width: f32, height: f32, resolution: f32);

    /// Shows what was drawn into the screen since the last call. Returns whether there was anything. Drawing must not
    /// show it by itself.
    fn present(&mut self) -> bool;

    /// Draws a part of the scene into a new texture.
    fn generate_texture(
        &mut self,
        frame: &mut RenderFrame<'_>,
        options: &GenerateTextureOptions,
    ) -> Result<TextureId, RenderError>;

    /// Reads a texture back, or a part of it. Later changes do not matter.
    fn read_texture(
        &mut self,
        library: &TextureLibrary,
        id: TextureId,
        region: Option<TextureRegion>,
        timeout: Duration,
    ) -> LocalFuture<'static, Result<CapturedImage, RenderError>>;

    /// Wakes `waker` once when the device is lost, which can be at once. Without this, the application only notices it
    /// when it does something else.
    fn watch(&self, waker: &Waker);

    /// Gives the old device back and opens a new one, for the same window or canvas if there is one. Everything that
    /// needs a device fails in the meantime.
    fn open_device(&mut self, screen: Option<ScreenSource>) -> LocalFuture<'static, Opened>;

    /// Goes on with what [`AppRenderer::open_device`] has returned.
    fn use_device(&mut self, device: Box<dyn Any>) -> Result<(), GpuError>;
}

impl AppRenderer for WgpuRenderer {
    fn screen(&self) -> Rectangle {
        self.screen()
    }

    fn size(&self) -> (u32, u32) {
        self.size()
    }

    fn resolution(&self) -> f32 {
        self.resolution()
    }

    fn resize(&mut self, width: f32, height: f32, resolution: f32) {
        self.resize(width, height, resolution);
    }

    fn present(&mut self) -> bool {
        self.present()
    }

    fn generate_texture(
        &mut self,
        frame: &mut RenderFrame<'_>,
        options: &GenerateTextureOptions,
    ) -> Result<TextureId, RenderError> {
        self.generate_texture(frame, options)
    }

    fn read_texture(
        &mut self,
        library: &TextureLibrary,
        id: TextureId,
        region: Option<TextureRegion>,
        timeout: Duration,
    ) -> LocalFuture<'static, Result<CapturedImage, RenderError>> {
        self.read_texture(library, id, region, timeout)
    }

    fn watch(&self, waker: &Waker) {
        self.gpu().watch(waker);
    }

    fn open_device(&mut self, screen: Option<ScreenSource>) -> LocalFuture<'static, Opened> {
        let reopening = self.start_reopening();
        Box::pin(async move {
            let screen = screen.as_ref().map(ScreenSource::screen);
            let device: Box<dyn Any> = Box::new(reopening.open(screen).await?);
            Ok(device)
        })
    }

    fn use_device(&mut self, device: Box<dyn Any>) -> Result<(), GpuError> {
        let Ok(device) = device.downcast::<NewDevice>() else {
            return Err(GpuError::Lost("this is no new device".to_owned()));
        };
        self.finish_reopening(*device)
    }
}

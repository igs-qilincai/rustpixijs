//! For testing applications without a GPU.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use rpixi_core::interface::testing::RecordingRenderer;
use rpixi_core::interface::{
    CaptureOptions, CapturedImage, LocalFuture, RenderError, RenderFrame, RenderOptions,
    RenderTarget, Renderer, RendererInfo, TextureDescriptor, TextureId, TextureLibrary,
    TextureRegion,
};
use rpixi_core::math::Matrix;
use rpixi_core::shapes::Rectangle;
use rpixi_render::GenerateTextureOptions;

use super::AppRenderer;

/// Draws nothing and writes down what it is told, see [`RecordingRenderer`]. Its screen has 800 by 600 pixels.
pub struct TestRenderer {
    pub inner: RecordingRenderer,
    size: (u32, u32),
    resolution: f32,
    has_drawn: bool,
    frames: Rc<Cell<u32>>,
}

impl Default for TestRenderer {
    fn default() -> Self {
        Self {
            inner: RecordingRenderer::new(),
            size: (800, 600),
            resolution: 1.0,
            has_drawn: false,
            frames: Rc::default(),
        }
    }
}

impl TestRenderer {
    pub fn new() -> Self {
        Self::default()
    }

    /// Counts how often the screen has shown something new.
    pub fn frames(&self) -> Rc<Cell<u32>> {
        Rc::clone(&self.frames)
    }
}

impl Renderer for TestRenderer {
    fn info(&self) -> &RendererInfo {
        self.inner.info()
    }

    fn lost(&self) -> Option<String> {
        self.inner.lost()
    }

    fn render(
        &mut self,
        frame: &mut RenderFrame<'_>,
        options: &RenderOptions,
    ) -> Result<(), RenderError> {
        self.inner.render(frame, options)?;
        self.has_drawn |= options.target == RenderTarget::Screen;
        Ok(())
    }

    fn upload(&mut self, frame: &mut RenderFrame<'_>) -> Result<(), RenderError> {
        self.inner.upload(frame)
    }

    fn capture(
        &mut self,
        frame: &mut RenderFrame<'_>,
        options: &CaptureOptions,
    ) -> LocalFuture<'static, Result<CapturedImage, RenderError>> {
        self.inner.capture(frame, options)
    }

    fn destroy(&mut self) {
        self.inner.destroy();
    }
}

impl AppRenderer for TestRenderer {
    fn screen(&self) -> Rectangle {
        let (width, height) = self.size;
        let length = |pixels: u32| pixels as f32 / self.resolution;
        Rectangle::new(0.0, 0.0, length(width), length(height))
    }

    fn size(&self) -> (u32, u32) {
        self.size
    }

    fn resolution(&self) -> f32 {
        self.resolution
    }

    fn resize(&mut self, width: f32, height: f32, resolution: f32) {
        self.resolution = resolution;
        self.size = (
            (width * resolution).round() as u32,
            (height * resolution).round() as u32,
        );
    }

    fn present(&mut self) -> bool {
        let has_drawn = std::mem::take(&mut self.has_drawn);
        self.frames.set(self.frames.get() + u32::from(has_drawn));
        has_drawn
    }

    fn generate_texture(
        &mut self,
        frame: &mut RenderFrame<'_>,
        options: &GenerateTextureOptions,
    ) -> Result<TextureId, RenderError> {
        let region = options.region;
        let resolution = options.resolution.unwrap_or(self.resolution);
        let pixels = |length: f32| ((length * resolution).round() as u32).max(1);
        let (width, height) = (pixels(region.width), pixels(region.height));
        let descriptor = TextureDescriptor {
            resolution,
            style: options.style,
            ..TextureDescriptor::new(width, height)
        };
        let id = frame.textures.create_target(descriptor);
        let id = id.map_err(|_| RenderError::Size { width, height })?;
        let options = RenderOptions {
            target: RenderTarget::texture(id),
            clear: Some(options.clear),
            transform: Some(Matrix::new(1.0, 0.0, 0.0, 1.0, -region.x, -region.y)),
        };
        self.inner.render(frame, &options).map(|()| id)
    }

    /// Everything is transparent.
    fn read_texture(
        &mut self,
        library: &TextureLibrary,
        id: TextureId,
        region: Option<TextureRegion>,
        _: Duration,
    ) -> LocalFuture<'static, Result<CapturedImage, RenderError>> {
        let size = library.get(id).map(|source| {
            let descriptor = source.descriptor();
            region.map_or((descriptor.width, descriptor.height), |region| {
                (region.width, region.height)
            })
        });
        let image = size.map(|(width, height)| CapturedImage {
            width,
            height,
            pixels: vec![0; 4 * width as usize * height as usize],
        });
        let image = image.ok_or_else(|| RenderError::Gpu(format!("{id:?} cannot be read")));
        Box::pin(std::future::ready(image))
    }
}

//! For testing applications without a GPU.

use std::any::Any;
use std::cell::{Cell, RefCell};
use std::future::poll_fn;
use std::rc::Rc;
use std::task::{Poll, Waker};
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
use rpixi_render::gpu::GpuError;

use super::{AppRenderer, Opened, ScreenSource};

/// What happens when a [`TestRenderer`] needs a new device.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Opening {
    #[default]
    Works,
    Fails,
    /// Goes on when this changes.
    Waits,
}

/// Takes the device away from a [`TestRenderer`] that belongs to an application, and decides about the next one.
#[derive(Default)]
pub struct TestDevices {
    opening: Cell<Opening>,
    openings: Cell<u32>,
    lost: RefCell<Option<String>>,
    /// Of whoever wants to hear of a loss.
    watchers: RefCell<Vec<Waker>>,
    /// Of whoever waits for a new device.
    waiting: RefCell<Vec<Waker>>,
}

impl TestDevices {
    /// Everything that needs the device fails from now on.
    pub fn lose(&self, reason: &str) {
        *self.lost.borrow_mut() = Some(reason.to_owned());
        wake(&self.watchers);
    }

    /// What happens with new devices from now on, including one that is waited for.
    pub fn set_opening(&self, opening: Opening) {
        self.opening.set(opening);
        wake(&self.waiting);
    }

    /// How often a new device was asked for.
    pub fn openings(&self) -> u32 {
        self.openings.get()
    }
}

fn wake(wakers: &RefCell<Vec<Waker>>) {
    for waker in wakers.take() {
        waker.wake();
    }
}

/// Draws nothing and writes down what it is told, see [`RecordingRenderer`]. Its screen has 800 by 600 pixels.
pub struct TestRenderer {
    pub inner: RecordingRenderer,
    size: (u32, u32),
    resolution: f32,
    has_drawn: bool,
    frames: Rc<Cell<u32>>,
    devices: Rc<TestDevices>,
}

impl Default for TestRenderer {
    fn default() -> Self {
        Self {
            inner: RecordingRenderer::new(),
            size: (800, 600),
            resolution: 1.0,
            has_drawn: false,
            frames: Rc::default(),
            devices: Rc::default(),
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

    pub fn devices(&self) -> Rc<TestDevices> {
        Rc::clone(&self.devices)
    }

    /// Passes a loss on. Has to be called before everything that needs the device.
    fn update(&mut self) {
        if let Some(reason) = &*self.devices.lost.borrow() {
            self.inner.lose(reason);
        }
    }
}

impl Renderer for TestRenderer {
    fn info(&self) -> &RendererInfo {
        self.inner.info()
    }

    fn lost(&self) -> Option<String> {
        let lost = self.devices.lost.borrow().clone();
        lost.or_else(|| self.inner.lost())
    }

    fn render(
        &mut self,
        frame: &mut RenderFrame<'_>,
        options: &RenderOptions,
    ) -> Result<(), RenderError> {
        self.update();
        self.inner.render(frame, options)?;
        self.has_drawn |= options.target == RenderTarget::Screen;
        Ok(())
    }

    fn upload(&mut self, frame: &mut RenderFrame<'_>) -> Result<(), RenderError> {
        self.update();
        self.inner.upload(frame)
    }

    fn capture(
        &mut self,
        frame: &mut RenderFrame<'_>,
        options: &CaptureOptions,
    ) -> LocalFuture<'static, Result<CapturedImage, RenderError>> {
        self.update();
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
        self.update();
        let result = self.inner.render(frame, &options);
        if result.is_err() {
            frame.textures.destroy(id);
        }
        result.map(|()| id)
    }

    /// Everything is transparent.
    fn read_texture(
        &mut self,
        library: &TextureLibrary,
        id: TextureId,
        region: Option<TextureRegion>,
        _: Duration,
    ) -> LocalFuture<'static, Result<CapturedImage, RenderError>> {
        if let Some(reason) = self.lost() {
            return Box::pin(std::future::ready(Err(RenderError::Lost(reason))));
        }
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

    fn watch(&self, waker: &Waker) {
        self.devices.watchers.borrow_mut().push(waker.clone());
        if self.lost().is_some() {
            wake(&self.devices.watchers);
        }
    }

    fn open_device(&mut self, _: Option<ScreenSource>) -> LocalFuture<'static, Opened> {
        self.has_drawn = false;
        let devices = Rc::clone(&self.devices);
        devices.openings.set(devices.openings.get() + 1);
        Box::pin(poll_fn(move |cx| match devices.opening.get() {
            Opening::Works => {
                let device: Box<dyn Any> = Box::new(());
                Poll::Ready(Ok(device))
            }
            Opening::Fails => {
                let reason = "the test wants it".to_owned();
                Poll::Ready(Err(GpuError::NoBackend(vec![reason])))
            }
            Opening::Waits => {
                devices.waiting.borrow_mut().push(cx.waker().clone());
                Poll::Pending
            }
        }))
    }

    /// Nothing is left of what was written down before.
    fn use_device(&mut self, _: Box<dyn Any>) -> Result<(), GpuError> {
        self.inner = RecordingRenderer::new();
        self.devices.lost.take();
        Ok(())
    }
}

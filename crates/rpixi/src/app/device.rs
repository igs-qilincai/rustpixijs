//! Goes on with a new device after the GPU, its driver or the browser has taken the old one away.

use std::any::Any;
use std::future::ready;
use std::rc::Rc;
use std::task::Waker;

use rpixi_core::interface::LocalFuture;
use rpixi_render::gpu::{CreateSurface, GpuError, Screen};

use super::listeners::Listeners;
use super::tasks::Finish;
use super::{Context, Services};

/// What has happened to the device that an application draws with.
///
/// The scene is not touched by any of it. The application itself goes on: callbacks of the ticker, input and tasks.
#[derive(Debug)]
#[non_exhaustive]
pub enum DeviceEvent {
    /// Nothing can be drawn until there is a new one, and captures fail. The application tries to open one right after
    /// this. With WebGL2, it waits until the browser gives the context back. This is why it was lost.
    Lost(String),
    /// There is no new one. [`Services::recover`] tries again, for example when the user asks for it.
    Failed(GpuError),
    /// There is a new one. Textures that were drawn on the GPU, such as with [`Context::render`] or
    /// [`Context::generate_texture`], are empty now and have to be drawn again. All others come back by themselves.
    Restored,
}

/// Identifies a listener for [`DeviceEvent`]. Never used twice in an application.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct DeviceListenerId(u64);

/// A window or canvas that can get a new surface at any time.
#[derive(Clone)]
#[non_exhaustive]
pub enum ScreenSource {
    #[cfg(target_arch = "wasm32")]
    Canvas(Screen<'static>),
    Surface(Rc<CreateSurface<'static>>),
}

impl ScreenSource {
    pub fn screen(&self) -> Screen<'_> {
        match self {
            #[cfg(target_arch = "wasm32")]
            Self::Canvas(canvas) => canvas.clone(),
            Self::Surface(create) => Screen::Surface(&**create),
        }
    }
}

#[derive(Default)]
enum Source {
    /// Only images and textures are drawn.
    #[default]
    None,
    Known(ScreenSource),
    /// There is a window, and only who has opened the application knows it.
    Unknown,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum State {
    #[default]
    Works,
    Opening,
    Failed,
}

/// A new device and how to use it, see [`AppRenderer::open_device`](super::AppRenderer::open_device).
pub type Opened = Result<Box<dyn Any>, GpuError>;

type Callback = dyn FnMut(&mut Context<'_>, &DeviceEvent);

#[derive(Default)]
pub(super) struct Device {
    state: State,
    source: Source,
    listeners: Listeners<Callback>,
    /// Whether the screen has lost its content and nothing else has been shown since then.
    is_redraw_due: bool,
}

impl Device {
    pub fn new(screen: Option<&Screen<'_>>) -> Self {
        let source = match screen {
            None => Source::None,
            Some(Screen::Surface(_)) => Source::Unknown,
            #[cfg(target_arch = "wasm32")]
            Some(Screen::Canvas(canvas)) => canvas.clone().into(),
            #[cfg(target_arch = "wasm32")]
            Some(Screen::OffscreenCanvas(canvas)) => canvas.clone().into(),
            _ => Source::Unknown,
        };
        Self {
            source,
            ..Self::default()
        }
    }

    /// Whether the stage has to be drawn even if the ticker stands still.
    pub const fn is_redraw_due(&self) -> bool {
        self.is_redraw_due
    }

    pub const fn end_redraw(&mut self) -> bool {
        std::mem::replace(&mut self.is_redraw_due, false)
    }
}

#[cfg(target_arch = "wasm32")]
impl<T: Into<Screen<'static>>> From<T> for Source {
    fn from(canvas: T) -> Self {
        Self::Known(ScreenSource::Canvas(canvas.into()))
    }
}

impl Services {
    /// Calls `callback` when the device gets lost and when there is a new one. Without a listener, the application only
    /// logs it.
    pub fn on_device(
        &mut self,
        callback: impl FnMut(&mut Context<'_>, &DeviceEvent) + 'static,
    ) -> DeviceListenerId {
        DeviceListenerId(self.device.listeners.add(Box::new(callback)))
    }

    /// Returns whether there was such a listener.
    pub fn off_device(&mut self, id: DeviceListenerId) -> bool {
        self.device.listeners.remove(id.0)
    }

    /// Tries again to open a device after [`DeviceEvent::Failed`]. Returns false in all other situations, in which there
    /// is nothing to do.
    pub fn recover(&mut self) -> bool {
        let has_failed = self.device.state == State::Failed;
        if has_failed {
            self.open_device();
        }
        has_failed
    }

    /// How to create the surface of the window again after the device was lost. Only needed by whoever opens an [`App`]
    /// with a [`Screen::Surface`]: `run` does it for its window, and a canvas needs nothing.
    ///
    /// [`App`]: super::App
    pub fn set_surface_source(&mut self, create: Rc<CreateSurface<'static>>) {
        self.device.source = Source::Known(ScreenSource::Surface(create));
    }

    /// Lets the loss of the device wake the application.
    pub(super) fn watch_device(&self) {
        let waker = Waker::from(self.tasks.work().clone());
        self.renderer.watch(&waker);
    }

    fn open_device(&mut self) {
        self.device.state = State::Opening;
        let source = match &self.device.source {
            Source::None => Ok(None),
            Source::Known(source) => Ok(Some(source.clone())),
            Source::Unknown => {
                let reason = "the window needs `Services::set_surface_source` for a new surface";
                Err(GpuError::SurfaceConfiguration(reason.to_owned()))
            }
        };
        let opening: LocalFuture<'static, Opened> = match source {
            Ok(source) => self.renderer.open_device(source),
            Err(error) => Box::pin(ready(Err(error))),
        };
        self.tasks.spawn_in_background(Box::pin(async move {
            let opened = opening.await;
            let finish: Finish = Box::new(move |cx| cx.use_device(opened));
            finish
        }));
    }
}

impl Context<'_> {
    /// Looks whether the device was lost, and begins to open a new one then.
    pub(super) fn check_device(&mut self) {
        if self.app.device.state != State::Works {
            return;
        }
        let Some(reason) = self.app.renderer.lost() else {
            return;
        };
        log::warn!("the device is lost: {reason}");
        self.app.device.state = State::Opening;
        self.tell(&DeviceEvent::Lost(reason));
        if !self.app.has_ended {
            self.app.open_device();
        }
    }

    fn use_device(&mut self, opened: Opened) {
        let result = opened.and_then(|device| self.app.renderer.use_device(device));
        let event = match result {
            Ok(()) => {
                let info = self.app.renderer.info();
                log::info!("there is a new device: {info:?}");
                // It can be another GPU.
                self.app
                    .assets
                    .set_texture_compressions(&info.texture_compressions);
                #[cfg(all(target_arch = "wasm32", feature = "video"))]
                self.app
                    .assets
                    .set_direct_video(info.backend == rpixi_core::interface::Backend::WebGpu);
                self.app.device.state = State::Works;
                self.app.device.is_redraw_due = self.app.drawn.is_some();
                // It can be lost already.
                self.app.watch_device();
                DeviceEvent::Restored
            }
            Err(error) => {
                log::error!("there is no new device: {error}");
                self.app.device.state = State::Failed;
                DeviceEvent::Failed(error)
            }
        };
        self.tell(&event);
    }

    fn tell(&mut self, event: &DeviceEvent) {
        self.call_listeners(
            |app| &mut app.device.listeners,
            |callback, cx| callback(cx, event),
        );
    }
}

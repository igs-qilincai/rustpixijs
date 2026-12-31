//! Runs an application in a window.

use std::sync::{Arc, Mutex, PoisonError};
use std::task::{Wake, Waker};
use std::time::{Duration, Instant};

use rpixi_core::interface::RenderError;
use rpixi_render::gpu::{GpuError, Screen};
use rpixi_render::{RendererOptions, wgpu};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{StartCause, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::window::{Window, WindowId};

use super::{App, AppOptions, Context};

/// What a window is opened with.
pub struct WindowOptions<'a> {
    pub title: String,
    /// The width and height of the renderer are those of the window. Its screen and resolution are not used: they come
    /// from the window as well.
    pub app: AppOptions<'a>,
}

impl Default for WindowOptions<'_> {
    fn default() -> Self {
        Self {
            title: "rpixi".to_owned(),
            app: AppOptions::default(),
        }
    }
}

/// Why an application ended by itself.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum RunError {
    #[error(transparent)]
    EventLoop(#[from] winit::error::EventLoopError),
    #[error(transparent)]
    Window(#[from] winit::error::OsError),
    #[error(transparent)]
    Gpu(#[from] GpuError),
    #[error(transparent)]
    Render(#[from] RenderError),
}

/// Opens a window and runs an application in it until it is closed. `start` can fill the stage and add callbacks.
///
/// Has to be called on the main thread, and only once in a program.
pub fn run(
    options: WindowOptions<'_>,
    start: impl FnOnce(&mut Context<'_>),
) -> Result<(), RunError> {
    let event_loop = EventLoop::new()?;
    let waker = Waker::from(Arc::new(LoopWaker(Mutex::new(event_loop.create_proxy()))));
    let mut runner = Runner {
        start: Some((options, start)),
        running: None,
        waker,
        result: Ok(()),
    };
    event_loop.run_app(&mut runner)?;
    runner.result
}

/// Ends the sleep of the event loop. Not all of its handles can be shared between threads.
struct LoopWaker(Mutex<EventLoopProxy<()>>);

impl Wake for LoopWaker {
    fn wake(self: Arc<Self>) {
        let proxy = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        // Fails if the event loop has ended.
        _ = proxy.send_event(());
    }
}

struct Runner<'a, F> {
    start: Option<(WindowOptions<'a>, F)>,
    running: Option<Running>,
    waker: Waker,
    result: Result<(), RunError>,
}

struct Running {
    window: Arc<Window>,
    app: App,
    is_hidden: bool,
}

/// How long to wait for the next frame if the window had no image to draw into. Otherwise this would run as fast as it
/// can, because nothing waits for the display.
const RETRY: Duration = Duration::from_millis(16);

impl Running {
    fn open(
        event_loop: &ActiveEventLoop,
        options: WindowOptions<'_>,
        start: impl FnOnce(&mut Context<'_>),
    ) -> Result<Self, RunError> {
        let renderer = options.app.renderer;
        let attributes = Window::default_attributes()
            .with_title(options.title)
            .with_inner_size(LogicalSize::new(renderer.width, renderer.height));
        let window = Arc::new(event_loop.create_window(attributes)?);
        let create_surface = |instance: &wgpu::Instance| instance.create_surface(window.clone());
        let (width, height, resolution) = measure(&window);
        let mut app = pollster::block_on(App::open(AppOptions {
            renderer: RendererOptions {
                screen: Some(Screen::Surface(&create_surface)),
                width,
                height,
                resolution,
                ..renderer
            },
            ..options.app
        }))?;
        app.with(start);
        Ok(Self {
            window,
            app,
            is_hidden: false,
        })
    }

    /// Calls for the next frame if there should be one.
    fn go_on(&self) {
        if !self.is_hidden && self.app.services.ticker.is_started() {
            self.window.request_redraw();
        }
    }

    fn resize(&mut self) -> Result<(), RenderError> {
        let (width, height, resolution) = measure(&self.window);
        self.app.with(|cx| {
            cx.resize(width, height, resolution);
            if cx.app.ticker.is_started() {
                Ok(())
            } else {
                cx.render_stage()
            }
        })
    }

    fn draw(&mut self, event_loop: &ActiveEventLoop) -> Result<(), RenderError> {
        let frame = self.app.frame()?;
        for error in &frame.report.errors {
            log::warn!("{error}");
        }
        let wait = Duration::try_from_secs_f64(self.app.services.ticker.wait_ms() / 1000.0);
        let wait = wait.unwrap_or(RETRY);
        if !wait.is_zero() {
            event_loop.set_control_flow(ControlFlow::WaitUntil(Instant::now() + wait));
        } else if frame.is_presented {
            self.go_on();
        } else {
            event_loop.set_control_flow(ControlFlow::WaitUntil(Instant::now() + RETRY));
        }
        Ok(())
    }
}

/// The size in logical units, and the pixels per unit.
fn measure(window: &Window) -> (f32, f32, f32) {
    let scale = window.scale_factor();
    let size = window.inner_size().to_logical(scale);
    (size.width, size.height, scale as f32)
}

impl<F: FnOnce(&mut Context<'_>)> Runner<'_, F> {
    /// Lets the application do something, and ends the program if it wants that or something is broken.
    fn advance(
        &mut self,
        event_loop: &ActiveEventLoop,
        action: impl FnOnce(&mut Running) -> Result<(), RenderError>,
    ) {
        let Some(running) = &mut self.running else {
            return;
        };
        let result = action(running);
        if result.is_err() || running.app.has_ended() {
            self.result = result.map_err(RunError::from);
            self.running = None;
            event_loop.exit();
        } else {
            running.app.wake_by(&self.waker);
        }
    }
}

impl<F: FnOnce(&mut Context<'_>)> ApplicationHandler for Runner<'_, F> {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        let Some((options, start)) = self.start.take() else {
            return;
        };
        match Running::open(event_loop, options, start) {
            Ok(running) => {
                running.go_on();
                self.running = Some(running);
                self.advance(event_loop, |_| Ok(()));
            }
            Err(error) => {
                self.result = Err(error);
                event_loop.exit();
            }
        }
    }

    fn new_events(&mut self, event_loop: &ActiveEventLoop, cause: StartCause) {
        if matches!(cause, StartCause::ResumeTimeReached { .. }) {
            event_loop.set_control_flow(ControlFlow::Wait);
            if let Some(running) = &self.running {
                running.go_on();
            }
        }
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, (): ()) {
        self.advance(event_loop, |running| {
            running.app.run_tasks();
            running.go_on();
            Ok(())
        });
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        self.advance(event_loop, |running| {
            match event {
                WindowEvent::CloseRequested => running.app.with(|cx| cx.app.exit()),
                WindowEvent::RedrawRequested => running.draw(event_loop)?,
                WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                    running.resize()?;
                }
                WindowEvent::Occluded(is_hidden) => {
                    running.is_hidden = is_hidden;
                    running.go_on();
                }
                _ => {}
            }
            Ok(())
        });
    }
}

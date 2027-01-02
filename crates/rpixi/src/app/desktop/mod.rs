//! Runs an application in a window.

mod cursor;
mod input;

use std::cell::RefCell;
use std::mem::ManuallyDrop;
use std::rc::Rc;
use std::sync::{Arc, Mutex, PoisonError};
use std::task::{Wake, Waker};
use std::time::{Duration, Instant};

use rpixi_core::interface::RenderError;
use rpixi_render::gpu::{GpuError, Screen};
use rpixi_render::{RendererOptions, wgpu};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::error::EventLoopError;
use winit::event::{StartCause, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::window::{Window, WindowId};

use super::accessibility::Bridge;
use super::{App, AppOptions, Context, ResizeTo, Services};
use cursor::WindowCursor;
pub use input::WindowInput;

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
    EventLoop(#[from] EventLoopError),
    #[error(transparent)]
    Window(#[from] winit::error::OsError),
    #[error(transparent)]
    Gpu(#[from] GpuError),
    #[error(transparent)]
    Render(#[from] RenderError),
}

/// Opens a window and runs an application in it until it is closed. `start` can fill the stage and add callbacks.
///
/// Has to be called on the main thread. Afterwards, it can be called again for another application.
pub fn run(
    options: WindowOptions<'_>,
    start: impl FnOnce(&mut Context<'_>),
) -> Result<(), RunError> {
    let event_loop = match EVENT_LOOP.take() {
        Some(event_loop) => event_loop,
        None => ManuallyDrop::new(EventLoop::new()?),
    };
    let waker = Waker::from(Arc::new(LoopWaker(Mutex::new(event_loop.create_proxy()))));
    let mut runner = Runner {
        start: Some((options, start)),
        running: None,
        waker,
        result: Ok(()),
    };
    run_loop(event_loop, &mut runner)?;
    runner.result
}

thread_local! {
    /// Winit has only one for the whole program. Never dropped, because its connection to the system may need
    /// other thread locals for that, which can be gone already.
    static EVENT_LOOP: RefCell<Option<ManuallyDrop<EventLoop<()>>>> = const { RefCell::new(None) };
}

#[cfg(not(target_os = "ios"))]
fn run_loop(
    mut event_loop: ManuallyDrop<EventLoop<()>>,
    runner: &mut impl ApplicationHandler,
) -> Result<(), EventLoopError> {
    use winit::platform::run_on_demand::EventLoopExtRunOnDemand;

    let result = event_loop.run_app_on_demand(runner);
    EVENT_LOOP.set(Some(event_loop));
    result
}

/// The system never gives the control back.
#[cfg(target_os = "ios")]
fn run_loop(
    event_loop: ManuallyDrop<EventLoop<()>>,
    runner: &mut impl ApplicationHandler,
) -> Result<(), EventLoopError> {
    ManuallyDrop::into_inner(event_loop).run_app(runner)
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
    accessibility: Option<Bridge>,
    window: Arc<Window>,
    app: App,
    input: WindowInput,
    cursor: WindowCursor,
    /// Completely behind other windows, or on a display that is off.
    is_occluded: bool,
    is_minimized: bool,
    /// How often in a row there was no image to draw into.
    missed: u32,
}

impl Services {
    /// The window, for example to change its title. `None` for an application without one. The window closes with the
    /// last reference to it.
    pub const fn window(&self) -> Option<&Arc<Window>> {
        self.window.as_ref()
    }
}

/// How long to wait for the next frame if the window had no image to draw into, and twice as long after every further
/// time. Otherwise this would run as fast as it can, because nothing waits for the display.
const RETRY: Duration = Duration::from_millis(16);

/// How often to look whether a window is still minimized. Not every system tells.
const MINIMIZED: Duration = Duration::from_millis(100);

impl Running {
    fn open(
        event_loop: &ActiveEventLoop,
        options: WindowOptions<'_>,
        start: impl FnOnce(&mut Context<'_>),
    ) -> Result<Self, RunError> {
        let with_accessibility = options.app.accessibility.is_some();
        let renderer = options.app.renderer;
        let attributes = Window::default_attributes()
            .with_visible(!with_accessibility)
            .with_title(options.title)
            .with_inner_size(LogicalSize::new(renderer.width, renderer.height));
        let window = Arc::new(event_loop.create_window(attributes)?);
        let create_surface = {
            let window = Arc::clone(&window);
            move |instance: &wgpu::Instance| instance.create_surface(window.clone())
        };
        let (width, height, resolution) = measure(&window).unwrap_or((1.0, 1.0, 1.0));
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
        app.services.set_surface_source(Rc::new(create_surface));
        app.services.window = Some(Arc::clone(&window));
        app.services.resize_to = Some(ResizeTo::Window);
        // AccessKit must attach before the window is first shown.
        let accessibility = with_accessibility.then(|| Bridge::new(event_loop, &window));
        app.with(start);
        if with_accessibility {
            window.set_visible(true);
        }
        let input = WindowInput::new(window.inner_size(), window.scale_factor());
        Ok(Self {
            accessibility,
            window,
            app,
            input,
            cursor: WindowCursor::default(),
            is_occluded: false,
            is_minimized: false,
            missed: 0,
        })
    }

    /// Nobody can see the window. Until that changes, there are no frames and the ticker stands still, like in a page that
    /// is in the background. Tasks go on.
    const fn is_hidden(&self) -> bool {
        self.is_occluded || self.is_minimized
    }

    /// Calls for the next frame if there should be one.
    fn go_on(&self) {
        if !self.is_hidden() && self.app.services.wants_frame() {
            self.window.request_redraw();
        }
    }

    /// Whether movements can wait for the next frame.
    fn is_frame_near(&self) -> bool {
        let ticker = &self.app.services.ticker;
        !self.is_hidden() && ticker.is_started() && ticker.wait_ms() <= 0.0
    }

    /// Takes note of whether the window is minimized, and looks again later if it is.
    fn look(&mut self, event_loop: &ActiveEventLoop) {
        self.is_minimized = self.window.is_minimized() == Some(true);
        if self.is_minimized {
            event_loop.set_control_flow(ControlFlow::WaitUntil(Instant::now() + MINIMIZED));
        }
    }

    fn send_input(&mut self) {
        let input = &mut self.input;
        if !input.is_empty() {
            self.app.with(|cx| input.send(cx));
        }
    }

    fn update_cursor(&mut self, event_loop: &ActiveEventLoop) {
        if let Some(style) = self.app.services.events.take_cursor_style() {
            self.cursor.set(&mut self.app.context(), &style);
        }
        self.cursor.update(event_loop, &self.window);
    }

    fn resize(&mut self) {
        let size = self.window.inner_size();
        let scale = self.window.scale_factor() as f32;
        // That is how Windows says that it is minimized.
        let was_minimized =
            std::mem::replace(&mut self.is_minimized, measure(&self.window).is_none());
        // MacOS also reports the size that a window was opened with, and an application that was not started has nothing
        // to draw yet.
        let is_known = self.app.services.has_size((size.width, size.height), scale);
        if was_minimized || !is_known {
            self.app.with(|cx| cx.fit());
        }
    }

    fn draw(&mut self, event_loop: &ActiveEventLoop) -> Result<(), RenderError> {
        // MacOS goes on asking for frames.
        #[cfg(target_os = "macos")]
        self.look(event_loop);
        if self.is_hidden() {
            return Ok(());
        }
        self.send_input();
        if let Some(bridge) = &self.accessibility {
            bridge.receive(&mut self.app.services.accessibility);
        }
        let frame = self.app.frame()?;
        if let Some(bridge) = &mut self.accessibility {
            bridge.update(&self.app.services.accessibility, self.window.scale_factor());
        }
        for error in &frame.report.errors {
            log::warn!("{error}");
        }
        let wait = Duration::try_from_secs_f64(self.app.services.ticker.wait_ms() / 1000.0);
        let wait = wait.unwrap_or(RETRY);
        if !wait.is_zero() {
            event_loop.set_control_flow(ControlFlow::WaitUntil(Instant::now() + wait));
        } else if frame.is_presented {
            self.missed = 0;
            self.go_on();
        } else {
            let wait = RETRY * 2_u32.pow(self.missed.min(4));
            // Without a device, nothing will come, and callbacks should not run more seldom because of that.
            let is_lost = self.app.services.renderer.lost().is_some();
            self.missed += u32::from(!is_lost);
            event_loop.set_control_flow(ControlFlow::WaitUntil(Instant::now() + wait));
        }
        Ok(())
    }
}

/// The size in logical units, and the pixels per unit. `None` if there is no space at all.
pub(super) fn measure(window: &Window) -> Option<(f32, f32, f32)> {
    let scale = window.scale_factor();
    let size = window.inner_size();
    if size.width == 0 || size.height == 0 {
        return None;
    }
    let size = size.to_logical(scale);
    Some((size.width, size.height, scale as f32))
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
        running.update_cursor(event_loop);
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
            if let Some(running) = &mut self.running {
                running.look(event_loop);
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

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        let running = self.running.as_ref();
        if running.is_some_and(|running| !running.input.is_empty() && !running.is_frame_near()) {
            self.advance(event_loop, |running| {
                running.send_input();
                running.go_on();
                Ok(())
            });
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        self.advance(event_loop, |running| {
            if let Some(bridge) = &mut running.accessibility {
                bridge.event(
                    &running.window,
                    &event,
                    running.app.services.accessibility.is_active(),
                );
            }
            running.input.handle(&event);
            if running.input.is_urgent() {
                running.send_input();
                running.go_on();
            }
            match event {
                WindowEvent::CloseRequested => running.app.with(|cx| cx.app.exit()),
                WindowEvent::RedrawRequested => running.draw(event_loop)?,
                WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                    running.resize();
                    // The chain of frames ends while the window is minimized.
                    running.go_on();
                }
                WindowEvent::Occluded(is_occluded) => {
                    running.is_occluded = is_occluded;
                    running.go_on();
                }
                _ => {}
            }
            Ok(())
        });
    }
}

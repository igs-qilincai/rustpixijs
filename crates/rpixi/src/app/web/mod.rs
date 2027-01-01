//! Runs an application on a canvas.

mod input;
mod page;

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::rc::{Rc, Weak};
use std::task::{Context as TaskContext, Poll};

use rpixi_render::RendererOptions;
use rpixi_render::gpu::{GpuError, Screen};
use wasm_bindgen::JsCast;
use wasm_bindgen::closure::Closure;
use web_sys::{Event, HtmlCanvasElement};

use super::{App, AppOptions, Context, ResizeTo};
pub(super) use page::Page;

type FrameCallback = Closure<dyn FnMut(f64)>;
/// Can be called while it runs, when a handler sends an event.
type EventCallback = Closure<dyn Fn(Event)>;

#[derive(Default)]
struct Runner {
    /// `None` once the application has ended.
    app: RefCell<Option<App>>,
    callback: RefCell<Option<FrameCallback>>,
    listener: RefCell<Option<EventCallback>>,
    /// Events that came while the application was doing something, such as those that it has sent itself.
    waiting: RefCell<VecDeque<Event>>,
    /// The frame that the browser was asked for.
    requested: Cell<Option<i32>>,
    /// Whether to end after the callback that runs.
    is_ending: Cell<bool>,
    removes_canvas: Cell<bool>,
}

/// An application on a canvas, which draws whenever the browser does. Clones refer to the same one.
///
/// It goes on after this was dropped. Only [`WebApp::destroy`] and
/// [`Services::exit`](super::Services::exit) end it.
#[derive(Clone)]
pub struct WebApp(Rc<Runner>);

impl WebApp {
    /// The canvas gets the size in pixels that follows from the options. How large it is on the page is for the page to
    /// say, unless [`AppOptions::auto_density`] is set. `start` can fill the stage and add callbacks.
    ///
    /// Takes an `HtmlCanvasElement` or an `OffscreenCanvas` of the page, which replaces the screen in the options.
    pub async fn open(
        canvas: impl Into<Screen<'static>>,
        mut options: AppOptions<'_>,
        start: impl FnOnce(&mut Context<'_>),
    ) -> Result<Self, GpuError> {
        let screen = canvas.into();
        let canvas = match &screen {
            Screen::Canvas(canvas) => Some(canvas.clone()),
            _ => None,
        };
        let (auto_density, resize_to) = (options.auto_density, options.resize_to.take());
        if let Some((width, height)) = resize_to.as_ref().and_then(ResizeTo::measure) {
            options.renderer.width = width;
            options.renderer.height = height;
        }
        let app = App::open(AppOptions {
            renderer: RendererOptions {
                screen: Some(screen),
                ..options.renderer
            },
            ..options
        })
        .await?;
        Ok(Self::run(app, canvas, auto_density, resize_to, start))
    }

    /// Runs an application that exists already, for example one with another renderer. `canvas` only gives it input.
    pub fn with_app(
        app: App,
        canvas: HtmlCanvasElement,
        start: impl FnOnce(&mut Context<'_>),
    ) -> Self {
        Self::run(app, Some(canvas), false, None, start)
    }

    fn run(
        mut app: App,
        canvas: Option<HtmlCanvasElement>,
        auto_density: bool,
        resize_to: Option<ResizeTo>,
        start: impl FnOnce(&mut Context<'_>),
    ) -> Self {
        let runner = Rc::new(Runner::default());
        let this = Rc::clone(&runner);
        let callback = Closure::new(move |now_ms| this.draw(now_ms));
        *runner.callback.borrow_mut() = Some(callback);
        let this = Rc::downgrade(&runner);
        let listener = Closure::new(move |event| {
            if let Some(this) = Weak::upgrade(&this) {
                this.receive(event);
            }
        });
        let sink = listener.as_ref().unchecked_ref::<js_sys::Function>();
        let page = Page::new(canvas, auto_density, resize_to, sink.clone());
        let screen = app.services.screen();
        page.set_size(screen.width, screen.height);
        app.services.page = page;
        *runner.listener.borrow_mut() = Some(listener);
        *runner.app.borrow_mut() = Some(app);
        let this = Self(runner);
        this.with(start);
        this.clone().run_tasks();
        this
    }

    /// Lends the context. `None` if the application has ended, or is just calling something that called this.
    pub fn with<R>(&self, callback: impl FnOnce(&mut Context<'_>) -> R) -> Option<R> {
        let result = self.0.with(|app| app.with(callback));
        self.0.go_on();
        result
    }

    /// Lets the browser wake the application when a task can go on.
    fn run_tasks(self) {
        wasm_bindgen_futures::spawn_local(std::future::poll_fn(move |cx: &mut TaskContext<'_>| {
            let result = self.0.with(|app| {
                app.run_tasks();
                app.wake_by(cx.waker());
            });
            self.0.go_on();
            if result.is_some() {
                Poll::Pending
            } else {
                Poll::Ready(())
            }
        }));
    }

    /// Waits until nothing is left of what [`Context::spawn`] has started.
    pub async fn settled(&self) {
        std::future::poll_fn(|cx| {
            self.0
                .with(|app| app.poll_settled(cx))
                .unwrap_or(Poll::Ready(()))
        })
        .await;
    }

    /// Ends the application and frees everything, or does so after the present frame if a callback of the application
    /// calls this. The canvas stays as it is.
    pub fn destroy(&self) {
        self.0.is_ending.set(true);
        self.with(|_| ());
    }

    /// Like [`WebApp::destroy`], and takes the canvas off the page. In PixiJS this is `destroy(true)`.
    pub fn destroy_with_canvas(&self) {
        self.0.removes_canvas.set(true);
        self.destroy();
    }
}

impl Runner {
    /// Ends the application after `action` if it wants that.
    fn with<R>(&self, action: impl FnOnce(&mut App) -> R) -> Option<R> {
        let mut slot = self.app.try_borrow_mut().ok()?;
        let app = slot.as_mut()?;
        let result = action(app);
        // Each of them can cause others, which wait for the next time.
        let count = self.waiting.borrow().len();
        for _ in 0..count {
            let event = self.waiting.borrow_mut().pop_front();
            if let Some(event) = event {
                Self::handle(app, &event);
            }
        }
        if let Some(style) = app.services.events.take_cursor_style() {
            app.services.page.show_cursor(&style);
        }
        if app.has_ended() || self.is_ending.get() {
            let mut app = slot.take();
            // Dropping it runs code of the application.
            drop(slot);
            if let Some(app) = &mut app {
                let page = std::mem::take(&mut app.services.page);
                page.close(self.removes_canvas.get());
            }
            drop(app);
            self.stop();
        }
        Some(result)
    }

    fn stop(&self) {
        if let (Some(id), Some(window)) = (self.requested.take(), web_sys::window()) {
            _ = window.cancel_animation_frame(id);
        }
        self.waiting.take();
        // One of them may be what is running.
        let callbacks = (self.callback.take(), self.listener.take());
        wasm_bindgen_futures::spawn_local(async move { drop(callbacks) });
    }

    /// Asks for the next frame if there should be one.
    fn go_on(&self) {
        let is_wanted = match self.app.try_borrow() {
            Ok(app) => app.as_ref().is_some_and(|app| {
                app.services.ticker.is_started() || app.services.page.is_resize_queued
            }),
            // Whoever uses it calls this afterwards.
            Err(_) => false,
        };
        if !is_wanted || self.requested.get().is_some() {
            return;
        }
        let callback = self.callback.borrow();
        if let (Some(callback), Some(window)) = (&*callback, web_sys::window()) {
            let id = window.request_animation_frame(callback.as_ref().unchecked_ref());
            self.requested.set(id.ok());
        }
    }

    fn draw(&self, now_ms: f64) {
        self.requested.set(None);
        let result = self.with(|app| {
            if app.services.page.is_resize_queued {
                app.with(|cx| cx.fit());
            }
            app.frame_at(now_ms)
        });
        match result {
            Some(Ok(frame)) => {
                for error in &frame.report.errors {
                    log::warn!("{error}");
                }
            }
            Some(Err(error)) => {
                log::error!("the application has ended: {error}");
                self.with(|app| app.with(|cx| cx.app.exit()));
            }
            None => {}
        }
        self.go_on();
    }

    fn receive(&self, event: Event) {
        if self.with(|app| Self::handle(app, &event)).is_none() && self.app.try_borrow().is_err() {
            self.waiting.borrow_mut().push_back(event);
        }
        self.go_on();
    }

    fn handle(app: &mut App, event: &Event) {
        if app.has_ended() {
            return;
        }
        if event.type_() == "resize" {
            app.services.queue_resize();
            return;
        }
        let target = app.services.page.input.as_ref();
        if let Some(target) = target.map(|input| input.target.clone()) {
            app.with(|cx| input::deliver(cx, &target, event));
        }
    }
}

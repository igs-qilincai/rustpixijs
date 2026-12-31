//! Runs an application on a canvas.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::task::{Context as TaskContext, Poll};

use rpixi_render::RendererOptions;
use rpixi_render::gpu::{GpuError, Screen};
use wasm_bindgen::JsCast;
use wasm_bindgen::closure::Closure;

use super::{App, AppOptions, Context};

type FrameCallback = Closure<dyn FnMut(f64)>;

struct Runner {
    /// `None` once the application has ended.
    app: RefCell<Option<App>>,
    callback: RefCell<Option<FrameCallback>>,
    /// The frame that the browser was asked for.
    requested: Cell<Option<i32>>,
    /// Whether to end after the callback that runs.
    is_ending: Cell<bool>,
}

/// An application on a canvas, which draws whenever the browser does. Clones refer to the same one.
///
/// It goes on after this was dropped. Only [`WebApp::destroy`] and
/// [`Services::exit`](super::Services::exit) end it.
#[derive(Clone)]
pub struct WebApp(Rc<Runner>);

impl WebApp {
    /// The canvas gets the size in pixels that follows from the options. How large it is on the page is for the page to
    /// say. `start` can fill the stage and add callbacks.
    ///
    /// Takes an `HtmlCanvasElement` or an `OffscreenCanvas` of the page, which replaces the screen in the options.
    pub async fn open(
        canvas: impl Into<Screen<'static>>,
        options: AppOptions<'_>,
        start: impl FnOnce(&mut Context<'_>),
    ) -> Result<Self, GpuError> {
        let mut app = App::open(AppOptions {
            renderer: RendererOptions {
                screen: Some(canvas.into()),
                ..options.renderer
            },
            ..options
        })
        .await?;
        app.with(start);
        let runner = Rc::new(Runner {
            app: RefCell::new(Some(app)),
            callback: RefCell::default(),
            requested: Cell::new(None),
            is_ending: Cell::new(false),
        });
        let this = Rc::clone(&runner);
        let callback = Closure::new(move |now_ms| this.draw(now_ms));
        *runner.callback.borrow_mut() = Some(callback);
        let this = Self(runner);
        this.0.go_on();
        this.clone().run_tasks();
        Ok(this)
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
}

impl Runner {
    /// Ends the application after `action` if it wants that.
    fn with<R>(&self, action: impl FnOnce(&mut App) -> R) -> Option<R> {
        let mut slot = self.app.try_borrow_mut().ok()?;
        let app = slot.as_mut()?;
        let result = action(app);
        if app.has_ended() || self.is_ending.get() {
            let app = slot.take();
            // Dropping it runs code of the application.
            drop(slot);
            drop(app);
            self.stop();
        }
        Some(result)
    }

    fn stop(&self) {
        if let (Some(id), Some(window)) = (self.requested.take(), web_sys::window()) {
            _ = window.cancel_animation_frame(id);
        }
        // It may be what is running.
        if let Some(callback) = self.callback.take() {
            wasm_bindgen_futures::spawn_local(async move { drop(callback) });
        }
    }

    /// Asks for the next frame if there should be one.
    fn go_on(&self) {
        let is_wanted = match self.app.try_borrow() {
            Ok(app) => app
                .as_ref()
                .is_some_and(|app| app.services.ticker.is_started()),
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
        let result = self.with(|app| app.frame_at(now_ms));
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
}

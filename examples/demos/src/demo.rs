//! What a demo is, and what it can use besides rpixi.

use std::cell::{Cell, RefCell};
use std::error::Error;
use std::rc::Rc;

use rpixi::app::{Context, Tick, TickerId, UpdatePriority};
use rpixi::assets::AssetError;
use rpixi::events::{EventType, FederatedEvent, ListenerId, SceneEvents};
use rpixi_core::interface::{LocalFuture, NodeId, SceneError};
use rpixi_core::math::Point;
use rpixi_core::shapes::Rectangle;

use crate::player::input::Mouse;
use crate::player::random::Random;
use crate::player::timers::{TimerId, Timers};

/// Errors go to the log, where the harness finds them. The demo has failed then.
pub type DemoResult = Result<(), Box<dyn Error>>;

/// What the original does once it has its application.
pub type Start = fn(&mut Context<'_>, &DemoApp) -> DemoResult;

/// What the original passes to `Application.init`.
#[derive(Clone, Copy, Debug)]
pub struct Setup {
    /// Written as in the original.
    pub background: &'static str,
    pub background_alpha: f32,
    pub antialias: bool,
    /// Width and height. `None` stands for `resizeTo: window`.
    pub size: Option<[f32; 2]>,
}

impl Setup {
    pub const DEFAULT: Self = Self {
        background: "black",
        background_alpha: 1.0,
        antialias: false,
        size: None,
    };
}

/// One demo of the website. Its id links it to an entry of `tests/demos.toml`.
#[derive(Clone, Copy, Debug)]
pub struct Demo {
    pub id: &'static str,
    pub(crate) setup: Setup,
    pub(crate) start: Option<Start>,
    canvas: Canvas,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Canvas {
    Regular,
    Split,
    Offscreen,
}

impl Demo {
    pub const fn new(id: &'static str, start: Start) -> Self {
        Self {
            id,
            setup: Setup::DEFAULT,
            start: Some(start),
            canvas: Canvas::Regular,
        }
    }

    pub const fn with_setup(mut self, setup: Setup) -> Self {
        self.setup = setup;
        self
    }

    /// Draw in the left pane, with a two-pixel divider before the preview.
    pub const fn with_split_view(mut self) -> Self {
        self.canvas = Canvas::Split;
        self
    }

    /// Transfer the page's canvas to an OffscreenCanvas on the main thread.
    pub const fn with_offscreen_canvas(mut self) -> Self {
        self.canvas = Canvas::Offscreen;
        self
    }

    pub const fn uses_offscreen_canvas(&self) -> bool {
        matches!(self.canvas, Canvas::Offscreen)
    }

    /// The size of the actual drawing area, including when the harness enlarges the page.
    pub fn canvas_size(&self, page: [f32; 2]) -> [f32; 2] {
        if self.canvas == Canvas::Split {
            [((page[0] - 2.) / 2.).round().max(1.), page[1]]
        } else {
            self.setup.size.unwrap_or(page)
        }
    }

    pub const fn unported(id: &'static str) -> Self {
        Self {
            id,
            setup: Setup::DEFAULT,
            start: None,
            canvas: Canvas::Regular,
        }
    }

    /// The viewer and the reports show the others as not ported.
    pub const fn is_ported(&self) -> bool {
        self.start.is_some()
    }
}

/// Logs what went wrong in a callback.
pub(crate) fn report(result: DemoResult) {
    if let Err(error) = result {
        log::error!("{error}");
    }
}

pub(crate) type MouseListener = Box<dyn FnMut(&mut Context<'_>, Point) -> DemoResult>;
pub(crate) type ControlListener = Box<dyn FnMut(&mut Context<'_>, &str) -> DemoResult>;
pub(crate) type VideoSeek = Rc<dyn Fn(f64) -> LocalFuture<'static, Result<(), AssetError>>>;

/// What all copies of a demo share.
#[derive(Default)]
pub(crate) struct Shared {
    #[cfg(not(target_arch = "wasm32"))]
    pub page_overlay: Cell<Option<NodeId>>,
    pub random: Random,
    pub timers: RefCell<Timers>,
    pub pointer: Cell<Mouse>,
    pub mouse: RefCell<Vec<MouseListener>>,
    pub controls: RefCell<Vec<(String, ControlListener)>>,
    pub video_seeks: RefCell<Vec<VideoSeek>>,
}

/// Runs something that belongs to one copy of a demo. For it, the stage of the application is that of the copy.
pub(crate) fn on_stage<R>(
    stage: NodeId,
    cx: &mut Context<'_>,
    run: impl FnOnce(&mut Context<'_>) -> R,
) -> R {
    let outside = cx.app.stage();
    cx.app.set_stage(stage);
    let result = run(cx);
    cx.app.set_stage(outside);
    result
}

/// A demo that runs: its stage, and what a browser gives to the original. Clones refer to the same one.
///
/// Everything else comes from rpixi itself. The screen of the application and its background belong to all copies of the
/// demo together, so a demo must not use them after the start. Its stage is right in all callbacks that are added here,
/// but not in those that are added to the ticker or with `Context::spawn`: they do not know which copy they belong to.
/// Nothing that is added to the stage they see is ever drawn, and that is an error.
#[derive(Clone)]
pub struct DemoApp {
    pub(crate) stage: NodeId,
    pub(crate) screen: Rectangle,
    pub(crate) now_ms: Rc<dyn Fn() -> f64>,
    pub(crate) shared: Rc<Shared>,
}

impl DemoApp {
    /// An address below the local reference directory, as in `tests/demos.toml`.
    pub fn reference(file: &str) -> String {
        let base = if cfg!(target_arch = "wasm32") {
            "/reference/"
        } else {
            "https://reference.invalid/"
        };
        format!("{base}{file}")
    }

    /// The page that holds this demo and its HTML controls.
    #[cfg(target_arch = "wasm32")]
    pub fn document(&self) -> Result<web_sys::Document, Box<dyn Error>> {
        web_sys::window()
            .and_then(|window| window.document())
            .ok_or_else(|| "the demo has no document".into())
    }

    /// The element that positions the drawing, including when drawing offscreen.
    #[cfg(target_arch = "wasm32")]
    pub fn canvas(&self) -> Result<web_sys::HtmlCanvasElement, Box<dyn Error>> {
        use wasm_bindgen::JsCast;

        self.document()?
            .get_element_by_id("demo-canvas")
            .and_then(|element| element.dyn_into().ok())
            .ok_or_else(|| "the demo has no canvas".into())
    }

    /// `app.stage`.
    pub const fn stage(&self) -> NodeId {
        self.stage
    }

    /// A desktop sprite or container that takes the place of HTML above the canvas.
    /// Leave it on stage. The desktop comparison also captures the canvas without it.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn set_page_overlay(&self, node: NodeId) {
        self.shared.page_overlay.set(Some(node));
    }

    /// `app.screen`.
    pub const fn screen(&self) -> Rectangle {
        self.screen
    }

    /// `Math.random()`, with the numbers that the original gets. They have to be asked for in the same order.
    pub fn random(&self) -> f64 {
        self.shared.random.next()
    }

    /// Goes on when `future` is done, like `await`. Loading something is the usual case.
    pub fn wait_for<T: 'static, E: Into<Box<dyn Error>> + 'static>(
        &self,
        cx: &mut Context<'_>,
        future: impl Future<Output = Result<T, E>> + 'static,
        then: impl FnOnce(&mut Context<'_>, T) -> DemoResult + 'static,
    ) {
        let stage = self.stage;
        cx.spawn(future, move |cx, result| {
            report(match result {
                Ok(value) => on_stage(stage, cx, |cx| then(cx, value)),
                Err(error) => Err(error.into()),
            });
        });
    }

    /// `app.ticker.add`, for callbacks that can fail.
    pub fn on_tick(
        &self,
        cx: &mut Context<'_>,
        callback: impl FnMut(&mut Context<'_>, &Tick) -> DemoResult + 'static,
    ) -> TickerId {
        self.on_tick_with(cx, UpdatePriority::NORMAL, callback)
    }

    /// The same with a priority.
    pub fn on_tick_with(
        &self,
        cx: &mut Context<'_>,
        priority: UpdatePriority,
        mut callback: impl FnMut(&mut Context<'_>, &Tick) -> DemoResult + 'static,
    ) -> TickerId {
        let stage = self.stage;
        cx.app.ticker.add_with(priority, move |cx, tick| {
            report(on_stage(stage, cx, |cx| callback(cx, tick)));
        })
    }

    /// `node.on`, for listeners that can fail. `cx.scene.off` removes them.
    pub fn on_event(
        &self,
        cx: &mut Context<'_>,
        node: NodeId,
        kind: EventType,
        mut listener: impl FnMut(&mut Context<'_>, &mut FederatedEvent) -> DemoResult + 'static,
    ) -> Result<ListenerId, SceneError> {
        let stage = self.stage;
        cx.scene.on(node, kind, move |cx, event| {
            report(on_stage(stage, cx, |cx| listener(cx, event)));
        })
    }

    /// `setTimeout`.
    pub fn set_timeout(
        &self,
        delay_ms: f64,
        callback: impl FnOnce(&mut Context<'_>) -> DemoResult + 'static,
    ) -> TimerId {
        let mut callback = Some(callback);
        let due = (self.now_ms)() + delay_ms.max(0.0);
        self.add_timer(due, None, move |cx| {
            callback.take().map_or(Ok(()), |callback| callback(cx))
        })
    }

    /// `setInterval`.
    pub fn set_interval(
        &self,
        interval_ms: f64,
        callback: impl FnMut(&mut Context<'_>) -> DemoResult + 'static,
    ) -> TimerId {
        let interval = interval_ms.max(1.0);
        self.add_timer((self.now_ms)() + interval, Some(interval), callback)
    }

    fn add_timer(
        &self,
        due_ms: f64,
        interval_ms: Option<f64>,
        mut callback: impl FnMut(&mut Context<'_>) -> DemoResult + 'static,
    ) -> TimerId {
        let stage = self.stage;
        let callback = Box::new(move |cx: &mut Context<'_>| on_stage(stage, cx, &mut callback));
        let mut timers = self.shared.timers.borrow_mut();
        timers.add(due_ms, interval_ms, callback)
    }

    /// `clearTimeout` and `clearInterval`.
    pub fn clear_timer(&self, id: TimerId) {
        self.shared.timers.borrow_mut().remove(id);
    }

    /// The event `mousemove` of `app.canvas`, with `clientX` and `clientY`. All copies share the canvas, so each of
    /// them gets it. This has nothing to do with the events of nodes.
    pub fn on_mouse_move(
        &self,
        mut listener: impl FnMut(&mut Context<'_>, Point) -> DemoResult + 'static,
    ) {
        let stage = self.stage;
        let mut listeners = self.shared.mouse.borrow_mut();
        listeners.push(Box::new(move |cx, place| {
            on_stage(stage, cx, |cx| listener(cx, place))
        }));
    }

    /// What an HTML control does on a click or a change. `target` is the selector in
    /// `tests/demos.toml`, and a click has an empty value. Both manual and scripted input
    /// run here at the start of a step, once per event.
    pub fn on_control(
        &self,
        target: &str,
        mut listener: impl FnMut(&mut Context<'_>, &str) -> DemoResult + 'static,
    ) {
        let stage = self.stage;
        let listener: ControlListener =
            Box::new(move |cx, value| on_stage(stage, cx, |cx| listener(cx, value)));
        let mut controls = self.shared.controls.borrow_mut();
        controls.push((target.to_owned(), listener));
    }

    /// Seek to the step's time in seconds, after all input has settled.
    /// Only wait for a frame here. Update its texture in [`Self::on_tick`].
    pub fn on_video_seek<F>(&self, seek: impl Fn(f64) -> F + 'static)
    where
        F: Future<Output = Result<(), AssetError>> + 'static,
    {
        self.shared
            .video_seeks
            .borrow_mut()
            .push(Rc::new(move |seconds| Box::pin(seek(seconds))));
    }
}

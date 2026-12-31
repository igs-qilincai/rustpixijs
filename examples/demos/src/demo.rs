//! What a demo is, and what it can use besides rpixi.

use std::cell::RefCell;
use std::error::Error;
use std::rc::Rc;

use rpixi::app::{Context, Tick, TickerId};
use rpixi_core::interface::NodeId;
use rpixi_core::math::Point;
use rpixi_core::shapes::Rectangle;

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
}

impl Demo {
    pub const fn new(id: &'static str, start: Start) -> Self {
        Self {
            id,
            setup: Setup::DEFAULT,
            start: Some(start),
        }
    }

    pub const fn with_setup(mut self, setup: Setup) -> Self {
        self.setup = setup;
        self
    }

    pub const fn unported(id: &'static str) -> Self {
        Self {
            id,
            setup: Setup::DEFAULT,
            start: None,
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

/// What all copies of a demo share.
#[derive(Default)]
pub(crate) struct Shared {
    pub random: Random,
    pub timers: RefCell<Timers>,
    pub mouse: RefCell<Vec<MouseListener>>,
    pub controls: RefCell<Vec<(String, ControlListener)>>,
}

/// A demo that runs: its stage, and what a browser gives to the original. Clones refer to the same one.
///
/// Everything else comes from rpixi itself. Only three things there belong to all copies of the demo together, so that
/// a demo must not use them: the stage and the screen of the application, and its background after the start.
#[derive(Clone)]
pub struct DemoApp {
    pub(crate) stage: NodeId,
    pub(crate) screen: Rectangle,
    pub(crate) now_ms: Rc<dyn Fn() -> f64>,
    pub(crate) shared: Rc<Shared>,
}

impl DemoApp {
    /// `app.stage`.
    pub const fn stage(&self) -> NodeId {
        self.stage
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
        cx.spawn(future, |cx, result| {
            report(match result {
                Ok(value) => then(cx, value),
                Err(error) => Err(error.into()),
            });
        });
    }

    /// `app.ticker.add`, for callbacks that can fail.
    pub fn on_tick(
        &self,
        cx: &mut Context<'_>,
        mut callback: impl FnMut(&mut Context<'_>, &Tick) -> DemoResult + 'static,
    ) -> TickerId {
        let ticker = &mut cx.app.ticker;
        ticker.add(move |cx, tick| report(callback(cx, tick)))
    }

    /// `setTimeout`.
    pub fn set_timeout(
        &self,
        delay_ms: f64,
        callback: impl FnOnce(&mut Context<'_>) -> DemoResult + 'static,
    ) -> TimerId {
        let mut callback = Some(callback);
        self.shared.timers.borrow_mut().add(
            (self.now_ms)() + delay_ms.max(0.0),
            None,
            Box::new(move |cx| callback.take().map_or(Ok(()), |callback| callback(cx))),
        )
    }

    /// `setInterval`.
    pub fn set_interval(
        &self,
        interval_ms: f64,
        callback: impl FnMut(&mut Context<'_>) -> DemoResult + 'static,
    ) -> TimerId {
        let interval = interval_ms.max(1.0);
        let due = (self.now_ms)() + interval;
        let mut timers = self.shared.timers.borrow_mut();
        timers.add(due, Some(interval), Box::new(callback))
    }

    /// `clearTimeout` and `clearInterval`.
    pub fn clear_timer(&self, id: TimerId) {
        self.shared.timers.borrow_mut().remove(id);
    }

    /// The event `mousemove` of `app.canvas`, with `clientX` and `clientY`. All copies share the canvas, so each of
    /// them gets it. This has nothing to do with the events of nodes.
    pub fn on_mouse_move(
        &self,
        listener: impl FnMut(&mut Context<'_>, Point) -> DemoResult + 'static,
    ) {
        self.shared.mouse.borrow_mut().push(Box::new(listener));
    }

    /// What an HTML control does when the input script clicks it or sets its value. `target` is the one in
    /// `tests/demos.toml`, and a click has an empty value.
    pub fn on_control(
        &self,
        target: &str,
        listener: impl FnMut(&mut Context<'_>, &str) -> DemoResult + 'static,
    ) {
        let mut controls = self.shared.controls.borrow_mut();
        controls.push((target.to_owned(), Box::new(listener)));
    }
}

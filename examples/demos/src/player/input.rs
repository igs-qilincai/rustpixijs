//! The input script of a demo. The counterpart for PixiJS is `tests/demos/page/input.js`.

use rpixi::app::Context;
use rpixi_core::math::Point;
use serde::Deserialize;

use crate::demo::{DemoResult, Shared};

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum InputKind {
    Move,
    Down,
    Up,
    /// Down and up.
    Tap,
    /// Sets the value of an HTML control.
    Set,
    /// Clicks an HTML control.
    Click,
}

/// An entry of `input` in `tests/demos.toml`.
#[derive(Clone, Debug, Deserialize)]
pub struct InputEvent {
    pub step: u32,
    /// The last step of a movement.
    pub until: Option<u32>,
    pub kind: InputKind,
    pub x: Option<f64>,
    pub y: Option<f64>,
    /// Where a movement ends.
    pub to: Option<[f64; 2]>,
    pub target: Option<String>,
    pub value: Option<String>,
}

impl InputEvent {
    pub fn is_due(&self, step: u32) -> bool {
        (self.step..=self.until.unwrap_or(self.step)).contains(&step)
    }

    fn place(&self, step: u32) -> Option<[f64; 2]> {
        let (x, y) = (self.x?, self.y?);
        let [to_x, to_y] = self.to.unwrap_or([x, y]);
        let progress = self.until.map_or(0.0, |until| {
            f64::from(step - self.step) / f64::from(until - self.step)
        });
        Some([x + (to_x - x) * progress, y + (to_y - y) * progress])
    }
}

/// Passes the event on to whoever listens. `scale` makes it hit the first of several copies.
///
/// The events of nodes come to this place as well, once rpixi has them: with `Move`, `Down`, `Up` and `Tap` at the same
/// position, but not rounded. The stage of the application is that of the first copy here, the only one that gets them.
pub(super) fn apply(
    event: &InputEvent,
    step: u32,
    scale: f64,
    cx: &mut Context<'_>,
    shared: &Shared,
) -> DemoResult {
    match event.kind {
        InputKind::Set | InputKind::Click => {
            let target = event.target.as_deref().unwrap_or_default();
            let mut controls = shared.controls.take();
            let mut listeners = controls.iter_mut().filter(|(name, _)| name == target);
            let result = match listeners.next() {
                Some((_, listener)) => listener(cx, event.value.as_deref().unwrap_or_default()),
                None => Err(format!("the demo has no control {target}").into()),
            };
            put_back(&shared.controls, controls);
            result
        }
        InputKind::Move => {
            let [x, y] = event.place(step).ok_or("a movement has no place")?;
            // In contrast to pointer events, those of the mouse only have whole pixels.
            let place = Point::new((x * scale).floor() as f32, (y * scale).floor() as f32);
            let mut listeners = shared.mouse.take();
            let result = listeners
                .iter_mut()
                .try_for_each(|listener| listener(cx, place));
            put_back(&shared.mouse, listeners);
            result
        }
        InputKind::Down | InputKind::Up | InputKind::Tap => {
            Err("rpixi has no pointer events yet".into())
        }
    }
}

/// Keeps what was added in the meantime.
fn put_back<T>(list: &std::cell::RefCell<Vec<T>>, mut before: Vec<T>) {
    let mut list = list.borrow_mut();
    before.append(&mut list);
    *list = before;
}

//! The input script of a demo. The counterpart for PixiJS is `tests/demos/page/input.js`.

use rpixi::app::Context;
use rpixi::events::{EventType, FederatedEvent};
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

/// The mouse. Like a real one, it only enters the canvas with its first movement.
#[derive(Clone, Copy, Default)]
pub(crate) struct Mouse {
    place: Option<Point>,
    buttons: u16,
}

/// Passes the event on to whoever listens. `scale` makes it hit the first of several copies.
pub(super) fn apply(
    event: &InputEvent,
    step: u32,
    scale: f64,
    cx: &mut Context<'_>,
    shared: &Shared,
) -> DemoResult {
    if matches!(event.kind, InputKind::Set | InputKind::Click) {
        let target = event.target.as_deref().unwrap_or_default();
        let value = event.value.as_deref().unwrap_or_default();
        #[cfg(target_arch = "wasm32")]
        dispatch_control(target, value, event.kind == InputKind::Click)
            .map_err(|error| format!("cannot use control {target}: {error:?}"))?;
        return use_control(target, value, cx, shared);
    }
    match event.place(step) {
        Some(place) => move_to(place.map(|length| length * scale), cx, shared)?,
        None if event.kind == InputKind::Move => return Err("a movement has no place".into()),
        None => {}
    }
    if matches!(event.kind, InputKind::Down | InputKind::Tap) {
        press(1, cx, shared);
    }
    if matches!(event.kind, InputKind::Up | InputKind::Tap) {
        press(0, cx, shared);
    }
    Ok(())
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
extern "C" {
    #[wasm_bindgen(catch, js_namespace = demo, js_name = dispatchControl)]
    fn dispatch_control(
        target: &str,
        value: &str,
        click: bool,
    ) -> Result<(), wasm_bindgen::JsValue>;
}

pub(super) fn use_control(
    target: &str,
    value: &str,
    cx: &mut Context<'_>,
    shared: &Shared,
) -> DemoResult {
    let mut controls = shared.controls.take();
    let mut listeners = controls.iter_mut().filter(|(name, _)| name == target);
    let result = match listeners.next() {
        Some((_, listener)) => listener(cx, value),
        None => Err(format!("the demo has no control {target}").into()),
    };
    put_back(&shared.controls, controls);
    result
}

fn move_to([x, y]: [f64; 2], cx: &mut Context<'_>, shared: &Shared) -> DemoResult {
    let mut mouse = shared.pointer.get();
    let place = Point::new(x as f32, y as f32);
    let before = mouse.place.replace(place);
    shared.pointer.set(mouse);
    if before.is_none() {
        send(EventType::PointerOver, -1, cx, shared);
    }
    send(EventType::PointerMove, -1, cx, shared);

    // In contrast to pointer events, those of the mouse only have whole pixels.
    let place = Point::new(x.floor() as f32, y.floor() as f32);
    let mut listeners = shared.mouse.take();
    let result = listeners
        .iter_mut()
        .try_for_each(|listener| listener(cx, place));
    put_back(&shared.mouse, listeners);
    result
}

/// Presses or releases the left button.
fn press(buttons: u16, cx: &mut Context<'_>, shared: &Shared) {
    let mouse = shared.pointer.get();
    shared.pointer.set(Mouse { buttons, ..mouse });
    let kind = match buttons {
        0 => EventType::PointerUp,
        _ => EventType::PointerDown,
    };
    send(kind, 0, cx, shared);
}

/// The nodes get it that were drawn last.
fn send(kind: EventType, button: i16, cx: &mut Context<'_>, shared: &Shared) {
    let mouse = shared.pointer.get();
    let place = mouse.place.unwrap_or_default();
    let mut event = FederatedEvent::new(kind);
    event.time_ms = cx.app.now_ms();
    event.global = place;
    event.client = place;
    event.page = place;
    event.screen = place;
    event.button = button;
    event.buttons = mouse.buttons;
    event.pointer.id = 1;
    event.pointer.is_primary = true;
    cx.send_event(&event);
}

/// Keeps what was added in the meantime.
fn put_back<T>(list: &std::cell::RefCell<Vec<T>>, mut before: Vec<T>) {
    let mut list = list.borrow_mut();
    before.append(&mut list);
    *list = before;
}

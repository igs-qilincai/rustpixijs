use rpixi_core::math::Point;
use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::event::{
    DeviceId, ElementState, Force, MouseButton, MouseScrollDelta, Touch, TouchPhase, WindowEvent,
};

use crate::app::Context;
use crate::events::{
    EventType, FederatedEvent, Modifiers, PointerData, PointerKind, WheelData, WheelMode,
};

/// Turns the events of a window into those that a browser would report for a canvas that fills its page.
///
/// [`run`](super::run) does this by itself. It is for programs that have an event loop of their own.
///
/// Movements can wait for the next frame, as in browsers: those that follow each other become one.
#[derive(Debug, Default)]
pub struct WindowInput {
    /// In pixels.
    size: Point,
    scale: f64,
    mouse: Mouse,
    modifiers: Modifiers,
    fingers: Vec<Finger>,
    last_pointer: i32,
    waiting: Vec<FederatedEvent>,
}

#[derive(Debug, Default)]
struct Mouse {
    /// Unknown before it has moved for the first time.
    place: Option<Point>,
    is_over: bool,
    /// As in [`FederatedEvent::buttons`].
    buttons: u16,
}

#[derive(Debug)]
struct Finger {
    device: DeviceId,
    id: u64,
    pointer: PointerData,
    place: Point,
}

/// The id that browsers give the mouse.
const MOUSE: i32 = 1;

/// Pixels that Chrome scrolls for each step of a mouse wheel.
const LINE: f32 = if cfg!(target_os = "macos") {
    40.0
} else {
    100.0
};

impl WindowInput {
    /// The size is that of the inside of the window.
    pub fn new(size: PhysicalSize<u32>, scale_factor: f64) -> Self {
        Self {
            size: Point::new(size.width as f32, size.height as f32),
            scale: check(scale_factor),
            last_pointer: MOUSE,
            ..Self::default()
        }
    }

    /// Takes note of everything that has to do with pointers, and ignores the rest.
    pub fn handle(&mut self, event: &WindowEvent) {
        match event {
            WindowEvent::Resized(size) => {
                self.size = Point::new(size.width as f32, size.height as f32);
            }
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                self.scale = check(*scale_factor);
            }
            WindowEvent::ModifiersChanged(modifiers) => {
                let state = modifiers.state();
                self.modifiers = Modifiers {
                    alt: state.alt_key(),
                    ctrl: state.control_key(),
                    meta: state.super_key(),
                    shift: state.shift_key(),
                };
            }
            WindowEvent::CursorMoved { position, .. } => self.move_mouse(*position),
            WindowEvent::CursorLeft { .. } => self.leave(),
            WindowEvent::MouseInput { state, button, .. } => {
                self.click(*button, *state == ElementState::Pressed);
            }
            WindowEvent::MouseWheel { delta, .. } => self.scroll(*delta),
            WindowEvent::Touch(touch) => self.touch(touch),
            _ => {}
        }
    }

    /// Whether something other than movements waits for [`WindowInput::send`]. Movements can wait for the next frame.
    pub fn is_urgent(&self) -> bool {
        let mut waiting = self.waiting.iter();
        waiting.any(|event| event.kind != EventType::PointerMove)
    }

    pub const fn is_empty(&self) -> bool {
        self.waiting.is_empty()
    }

    /// Passes on everything that has happened since the last call.
    pub fn send(&mut self, cx: &mut Context<'_>) {
        let size = Point::new(
            (f64::from(self.size.x) / self.scale) as f32,
            (f64::from(self.size.y) / self.scale) as f32,
        );
        for mut event in self.waiting.drain(..) {
            let screen = cx.app.screen();
            event.global = Point::new(
                event.client.x * screen.width / size.x,
                event.client.y * screen.height / size.y,
            );
            event.screen = event.global;
            event.page = event.client;
            cx.send_event(&event);
        }
    }

    fn to_logical(&self, place: PhysicalPosition<f64>) -> Point {
        let place = place.to_logical(self.scale);
        Point::new(place.x, place.y)
    }

    fn is_inside(&self, place: Point) -> bool {
        let (x, y) = (
            f64::from(place.x) * self.scale,
            f64::from(place.y) * self.scale,
        );
        (0.0..self.size.x.into()).contains(&x) && (0.0..self.size.y.into()).contains(&y)
    }

    fn push(&mut self, event: FederatedEvent) {
        if event.kind == EventType::PointerMove && event.button == -1 {
            let is_move = |event: &&mut FederatedEvent| event.kind == EventType::PointerMove;
            let mut moves = self.waiting.iter_mut().rev().take_while(is_move);
            let last = moves.find(|last| last.pointer.id == event.pointer.id);
            if let Some(last) = last.filter(|last| last.button == -1) {
                let movement = last.movement;
                *last = event;
                last.movement.x += movement.x;
                last.movement.y += movement.y;
                return;
            }
        }
        self.waiting.push(event);
    }

    fn mouse_event(&self, kind: EventType, place: Point, button: i16) -> FederatedEvent {
        let mut event = FederatedEvent::new(kind);
        event.client = place;
        event.button = button;
        event.buttons = self.mouse.buttons;
        event.modifiers = self.modifiers;
        event.pointer = PointerData {
            id: MOUSE,
            kind: PointerKind::Mouse,
            is_primary: true,
            width: 1.0,
            height: 1.0,
            pressure: if self.mouse.buttons == 0 { 0.0 } else { 0.5 },
            ..PointerData::default()
        };
        event
    }

    fn move_mouse(&mut self, position: PhysicalPosition<f64>) {
        let place = self.to_logical(position);
        let last = self.mouse.place.replace(place);
        let is_inside = self.is_inside(place);
        if !is_inside {
            self.leave();
        } else if !self.mouse.is_over {
            self.mouse.is_over = true;
            self.push(self.mouse_event(EventType::PointerOver, place, -1));
        } else if last == Some(place) {
            // Some systems report the place again before every click.
            return;
        }
        // A pressed button holds on to the mouse.
        if is_inside || self.mouse.buttons != 0 {
            let mut event = self.mouse_event(EventType::PointerMove, place, -1);
            let last = last.unwrap_or(place);
            event.movement = Point::new(place.x - last.x, place.y - last.y);
            self.push(event);
        }
    }

    fn leave(&mut self) {
        if std::mem::take(&mut self.mouse.is_over) {
            let place = self.mouse.place.unwrap_or_default();
            self.push(self.mouse_event(EventType::PointerOut, place, -1));
        }
    }

    fn click(&mut self, button: MouseButton, is_pressed: bool) {
        let (button, bit) = match button {
            MouseButton::Left => (0, 1),
            MouseButton::Middle => (1, 4),
            MouseButton::Right => (2, 2),
            MouseButton::Back => (3, 8),
            MouseButton::Forward => (4, 16),
            MouseButton::Other(_) => return,
        };
        let others = self.mouse.buttons & !bit;
        self.mouse.buttons = if is_pressed { others | bit } else { others };
        let Some(place) = self.mouse.place else {
            return;
        };
        let kind = match is_pressed {
            // For further buttons, browsers only report a change of the pointer.
            _ if others != 0 => EventType::PointerMove,
            true => EventType::PointerDown,
            false if self.is_inside(place) => EventType::PointerUp,
            false => EventType::PointerUpOutside,
        };
        self.push(self.mouse_event(kind, place, button));
        let opens_menu = match button {
            2 => is_pressed != cfg!(target_os = "windows"),
            0 => is_pressed && self.modifiers.ctrl && cfg!(target_os = "macos"),
            _ => false,
        };
        if opens_menu && self.is_inside(place) {
            self.push(self.mouse_event(EventType::ContextMenu, place, button));
        }
    }

    fn scroll(&mut self, delta: MouseScrollDelta) {
        let Some(place) = self.mouse.place else {
            return;
        };
        // Winit says where the content goes, and the DOM what comes into view.
        let (x, y) = match delta {
            MouseScrollDelta::LineDelta(x, y) => (x * LINE, y * LINE),
            MouseScrollDelta::PixelDelta(delta) => {
                let delta = self.to_logical(delta);
                (delta.x, delta.y)
            }
        };
        let mut event = self.mouse_event(EventType::Wheel, place, 0);
        event.wheel = Some(WheelData {
            mode: WheelMode::Pixel,
            delta_x: 0.0 - x,
            delta_y: 0.0 - y,
            delta_z: 0.0,
        });
        self.push(event);
    }

    fn touch(&mut self, touch: &Touch) {
        let place = self.to_logical(touch.location);
        let index = self
            .fingers
            .iter()
            .position(|finger| finger.id == touch.id && finger.device == touch.device_id);
        let index = match (index, touch.phase) {
            (Some(index), _) => index,
            (None, TouchPhase::Started) => {
                // Browsers never use an id again.
                self.last_pointer = self.last_pointer.wrapping_add(1).max(MOUSE + 1);
                self.fingers.push(Finger {
                    device: touch.device_id,
                    id: touch.id,
                    pointer: PointerData {
                        id: self.last_pointer,
                        kind: PointerKind::Touch,
                        is_primary: self.fingers.is_empty(),
                        width: 1.0,
                        height: 1.0,
                        ..PointerData::default()
                    },
                    place,
                });
                self.fingers.len() - 1
            }
            (None, _) => return,
        };
        let finger = &mut self.fingers[index];
        let last = std::mem::replace(&mut finger.place, place);
        finger.pointer.pressure = touch.force.map_or(0.5, pressure);
        let mut event = FederatedEvent::new(EventType::PointerMove);
        event.client = place;
        event.modifiers = self.modifiers;
        event.pointer = finger.pointer;
        let mut send = |kind, button, buttons| {
            let mut event = event.clone();
            event.kind = kind;
            event.button = button;
            event.buttons = buttons;
            if kind == EventType::PointerMove {
                event.movement = Point::new(place.x - last.x, place.y - last.y);
            }
            if buttons == 0 {
                event.pointer.pressure = 0.0;
            }
            self.push(event);
        };
        match touch.phase {
            TouchPhase::Started => {
                send(EventType::PointerOver, 0, 1);
                send(EventType::PointerDown, 0, 1);
            }
            TouchPhase::Moved => send(EventType::PointerMove, -1, 1),
            // A finger belongs to the window where it was put down, wherever it goes.
            TouchPhase::Ended => {
                send(EventType::PointerUp, 0, 0);
                send(EventType::PointerOut, 0, 0);
            }
            TouchPhase::Cancelled => send(EventType::PointerOut, -1, 0),
        }
        if matches!(touch.phase, TouchPhase::Ended | TouchPhase::Cancelled) {
            self.fingers.remove(index);
        }
    }
}

/// Winit panics for factors that make no sense.
const fn check(scale_factor: f64) -> f64 {
    if scale_factor.is_normal() && scale_factor > 0.0 {
        scale_factor
    } else {
        1.0
    }
}

fn pressure(force: Force) -> f32 {
    force.normalized().clamp(0.0, 1.0) as f32
}

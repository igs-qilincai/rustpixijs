//! The same input gives the same events as in PixiJS 8.24.0. `record-events.mjs` lets PixiJS write them down.

use std::collections::HashMap;
use std::fmt::Write as _;

use rpixi::events::{EventPhase, EventType, ListenerOptions, SceneEvents};
use rpixi_core::graphics::GraphicsContext;
use rpixi_core::interface::{EventMode, HitArea, NodeId, NodeKind};
use rpixi_core::shapes::Rectangle;
use serde::Deserialize;

use super::desk::Desk;
use crate::support::Log;
use platform::Hand;

#[derive(Deserialize)]
struct Fixture {
    size: [f32; 2],
    nodes: Vec<Node>,
    kinds: Vec<String>,
    steps: Vec<Step>,
}

#[derive(Deserialize)]
struct Node {
    name: String,
    parent: Option<String>,
    #[serde(default)]
    at: [f32; 2],
    rect: Option<[f32; 4]>,
    area: Option<[f32; 4]>,
    mode: Option<String>,
    cursor: Option<String>,
    children: Option<bool>,
    #[serde(default)]
    global: bool,
}

#[derive(Deserialize)]
struct Step {
    input: String,
    log: Vec<String>,
    cursor: String,
}

const KINDS: [EventType; 33] = {
    use EventType::*;
    [
        Click,
        ContextMenu,
        MouseDown,
        MouseEnter,
        MouseLeave,
        MouseMove,
        MouseOut,
        MouseOver,
        MouseUp,
        MouseUpOutside,
        PointerCancel,
        PointerDown,
        PointerEnter,
        PointerLeave,
        PointerMove,
        PointerOut,
        PointerOver,
        PointerTap,
        PointerUp,
        PointerUpOutside,
        RightClick,
        RightDown,
        RightUp,
        RightUpOutside,
        Tap,
        TouchCancel,
        TouchEnd,
        TouchEndOutside,
        TouchMove,
        TouchStart,
        Wheel,
        GlobalMouseMove,
        GlobalPointerMove,
    ]
};

fn kind_of(name: &str) -> EventType {
    let mut kinds = KINDS.into_iter().chain([EventType::GlobalTouchMove]);
    kinds.find(|kind| kind.name() == name).expect(name)
}

/// What an event says, and the calls with exactly that.
type Entry = (String, String);

fn build(desk: &mut Desk, fixture: &Fixture, log: &Log<Entry>) {
    let [width, height] = fixture.size;
    desk.with(|cx| {
        let mut nodes = HashMap::<&str, NodeId>::new();
        for node in &fixture.nodes {
            let shape = GraphicsContext::new();
            if let Some([x, y, width, height]) = node.rect {
                shape.rect(x, y, width, height).fill(0xffffff);
            }
            let id = cx.scene.create(NodeKind::Graphics(shape.into()));
            cx.scene.set_position(id, (node.at[0], node.at[1])).unwrap();
            if let Some([x, y, width, height]) = node.area {
                let area = HitArea::Rectangle(Rectangle::new(x, y, width, height));
                cx.scene.set_hit_area(id, Some(area)).unwrap();
            }
            if let Some(mode) = &node.mode {
                let mode = match mode.as_str() {
                    "none" => EventMode::None,
                    "auto" => EventMode::Auto,
                    "static" => EventMode::Static,
                    mode => panic!("{mode}"),
                };
                cx.scene.set_event_mode(id, mode).unwrap();
            }
            if let Some(cursor) = &node.cursor {
                cx.scene.set_cursor(id, cursor.as_str()).unwrap();
            }
            let children = node.children.unwrap_or(true);
            cx.scene.set_interactive_children(id, children).unwrap();
            if let Some(parent) = &node.parent {
                cx.scene.add_child(nodes[parent.as_str()], id).unwrap();
            }
            nodes.insert(&node.name, id);
        }
        let names: HashMap<_, _> = nodes
            .iter()
            .map(|(name, id)| (*id, (*name).to_owned()))
            .collect();
        for node in &fixture.nodes {
            for kind in &fixture.kinds {
                if kind.starts_with("global") && !node.global {
                    continue;
                }
                for capture in [false, true] {
                    let options = ListenerOptions {
                        capture,
                        once: false,
                    };
                    let (kind_name, name) = (kind.clone(), node.name.clone());
                    let (names, log) = (names.clone(), log.clone());
                    cx.scene
                        .on_with(
                            nodes[node.name.as_str()],
                            kind_of(kind),
                            options,
                            move |_, event| {
                                let target = event.target.map_or("-", |id| &names[&id]);
                                let round = |value: f32| (value * 10.0).round() / 10.0 + 0.0;
                                let (x, y) = (round(event.global.x), round(event.global.y));
                                let (button, buttons) = (event.button, event.buttons);
                                let detail = event.detail;
                                let phase = match event.phase {
                                    EventPhase::None => 0,
                                    EventPhase::Capturing => 1,
                                    EventPhase::AtTarget => 2,
                                    EventPhase::Bubbling => 3,
                                };
                                let mark = if capture { "!" } else { "" };
                                log.add((
                                    format!(
                                        "{kind_name} {target} {x},{y} {button} {buttons} {detail}"
                                    ),
                                    format!("{name}{mark}{phase}"),
                                ));
                            },
                        )
                        .unwrap();
                }
            }
        }
        cx.resize(width, height, 1.0);
        let root = nodes[fixture.nodes[0].name.as_str()];
        cx.render(root, &cx.app.screen_options()).unwrap();
    });
}

/// In the form of the file.
fn lines(entries: Vec<Entry>) -> Vec<String> {
    let mut lines = Vec::<String>::new();
    let mut last = None;
    for (event, call) in entries {
        if last.as_ref() != Some(&event) {
            lines.push(format!("{event}:"));
        }
        write!(lines.last_mut().unwrap(), " {call}").unwrap();
        last = Some(event);
    }
    lines
}

/// `scale` is how large the scene is on the page, or how many pixels a unit has on the desktop.
async fn compare(scale: f32) {
    let fixture: Fixture =
        serde_json::from_str(include_str!("../../fixtures/events.json")).unwrap();
    let log = Log::default();
    let mut desk = Desk::new();
    let mut hand = Hand::new(&mut desk, fixture.size, scale).await;
    build(&mut desk, &fixture, &log);
    for (i, step) in fixture.steps.iter().enumerate() {
        let (name, rest) = step.input.split_once(' ').unwrap_or((&step.input, ""));
        let arguments: Vec<_> = rest.split_whitespace().collect();
        let pause = if name == "wait" {
            rest.parse().unwrap()
        } else {
            10.0
        };
        desk.clock.advance(pause);
        if name != "wait" {
            hand.play(&mut desk, name, &arguments).await;
        }
        let expected = step.log.iter().filter(|line| hand.can_know(line));
        let expected: Vec<_> = expected.cloned().collect();
        assert_eq!(lines(log.take()), expected, "step {i}: {}", step.input);
        assert_eq!(desk.cursor(), step.cursor, "step {i}: {}", step.input);
    }
}

fn button_bit(name: &str) -> u8 {
    match name {
        "left" => 1,
        "right" => 2,
        "middle" => 4,
        name => panic!("{name}"),
    }
}

fn number(text: &str) -> f32 {
    text.parse().unwrap()
}

// Windows opens a menu when the button is released, which Chrome on other systems does not show.
#[cfg(all(not(target_arch = "wasm32"), not(target_os = "windows")))]
#[test]
fn windows_give_the_events_of_pixijs() {
    for scale in [1.0, 2.0, 1.25] {
        pollster::block_on(compare(scale));
    }
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen_test::wasm_bindgen_test]
async fn pages_give_the_events_of_pixijs() {
    for scale in [1.0, 2.0] {
        compare(scale).await;
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod platform {
    use rpixi::app::WindowInput;
    use winit::dpi::{PhysicalPosition, PhysicalSize};
    use winit::event::{
        DeviceId, ElementState, MouseButton, MouseScrollDelta, TouchPhase, WindowEvent,
    };
    use winit::keyboard::ModifiersState;

    use super::*;

    pub struct Hand {
        size: [f32; 2],
        scale: f32,
        buttons: u8,
        fingers: Vec<(u64, f32, f32)>,
        is_away: bool,
    }

    impl Hand {
        pub async fn new(desk: &mut Desk, size: [f32; 2], scale: f32) -> Self {
            let pixels = size.map(|length| (length * scale) as u32);
            desk.input = WindowInput::new(PhysicalSize::new(pixels[0], pixels[1]), scale.into());
            Self {
                size,
                scale,
                buttons: 0,
                fingers: Vec::new(),
                is_away: false,
            }
        }

        /// There is no page around the window that could tell of movements.
        pub fn can_know(&self, line: &str) -> bool {
            !(self.is_away && line.starts_with("global"))
        }

        pub async fn play(&mut self, desk: &mut Desk, name: &str, arguments: &[&str]) {
            let scale = self.scale;
            match (name, arguments) {
                ("move", [x, y]) => {
                    let (x, y) = (number(x), number(y));
                    let [width, height] = self.size;
                    let is_inside = (0.0..width).contains(&x) && (0.0..height).contains(&y);
                    self.is_away = !is_inside && self.buttons == 0;
                    if self.is_away {
                        // The place is not known, but PixiJS tells it.
                        desk.input.handle(&WindowEvent::CursorMoved {
                            device_id: DeviceId::dummy(),
                            position: PhysicalPosition::new((x * scale).into(), (y * scale).into()),
                        });
                        desk.leave();
                    } else {
                        desk.move_to(x * scale, y * scale);
                    }
                }
                ("down" | "up", [button]) => {
                    let bit = button_bit(button);
                    let state = if name == "down" {
                        self.buttons |= bit;
                        ElementState::Pressed
                    } else {
                        self.buttons &= !bit;
                        ElementState::Released
                    };
                    let button = match bit {
                        1 => MouseButton::Left,
                        2 => MouseButton::Right,
                        _ => MouseButton::Middle,
                    };
                    desk.button(button, state);
                }
                ("wheel", [x, y]) => {
                    let delta = [x, y].map(|length| f64::from(-number(length) * scale));
                    desk.send(&WindowEvent::MouseWheel {
                        device_id: DeviceId::dummy(),
                        delta: MouseScrollDelta::PixelDelta(delta.into()),
                        phase: TouchPhase::Moved,
                    });
                }
                ("keys", keys) => {
                    let mut state = ModifiersState::empty();
                    state.set(ModifiersState::SHIFT, keys.contains(&"shift"));
                    state.set(ModifiersState::ALT, keys.contains(&"alt"));
                    desk.send(&WindowEvent::ModifiersChanged(state.into()));
                }
                ("touch" | "drag", [id, x, y]) => {
                    let id: u64 = id.parse().unwrap();
                    let (x, y) = (number(x) * scale, number(y) * scale);
                    self.fingers.retain(|finger| finger.0 != id);
                    self.fingers.push((id, x, y));
                    let phase = if name == "touch" {
                        TouchPhase::Started
                    } else {
                        TouchPhase::Moved
                    };
                    desk.touch(id, phase, x, y);
                }
                ("lift", [id]) => {
                    let id: u64 = id.parse().unwrap();
                    let index = self.fingers.iter().position(|finger| finger.0 == id);
                    let (_, x, y) = self.fingers.remove(index.unwrap());
                    desk.touch(id, TouchPhase::Ended, x, y);
                }
                ("cancel", []) => {
                    for (id, x, y) in self.fingers.drain(..) {
                        desk.touch(id, TouchPhase::Cancelled, x, y);
                    }
                }
                other => panic!("{other:?}"),
            }
        }
    }
}

#[cfg(target_arch = "wasm32")]
mod platform {
    use serde_json::json;

    use super::*;
    use crate::events::web::{drive, place, set_viewport};

    /// Sends real input through the DevTools protocol, which takes the way of that of a mouse or screen.
    pub struct Hand {
        scale: f32,
        place: (f32, f32),
        buttons: u8,
        keys: u8,
        fingers: Vec<(u32, f32, f32)>,
    }

    const LEFT: f32 = 40.0;
    const TOP: f32 = 30.0;

    impl Hand {
        pub async fn new(desk: &mut Desk, [width, height]: [f32; 2], scale: f32) -> Self {
            set_viewport(1000, 800, 1.0).await;
            // Away from where the last test has left it.
            drive(&json!({"kind": "mouseMove", "x": 999, "y": 799, "button": "none"})).await;
            place(&desk.canvas, [LEFT, TOP, width * scale, height * scale]);
            Self {
                scale,
                place: (0.0, 0.0),
                buttons: 0,
                keys: 0,
                fingers: Vec::new(),
            }
        }

        pub const fn can_know(&self, _: &str) -> bool {
            true
        }

        pub async fn play(&mut self, _: &mut Desk, name: &str, arguments: &[&str]) {
            let scale = self.scale;
            let to_page = |x: &str, y: &str| (LEFT + number(x) * scale, TOP + number(y) * scale);
            let held = |buttons: u8| match buttons {
                0 => "none",
                buttons if buttons & 1 != 0 => "left",
                buttons if buttons & 2 != 0 => "right",
                _ => "middle",
            };
            let points = |fingers: &[(u32, f32, f32)]| {
                let points = fingers.iter();
                let points = points.map(|(id, x, y)| json!({"id": id, "x": x, "y": y}));
                points.collect::<Vec<_>>()
            };
            let command = match (name, arguments) {
                ("move", [x, y]) => {
                    self.place = to_page(x, y);
                    json!({"kind": "mouseMove", "button": held(self.buttons)})
                }
                ("down", [button]) => {
                    self.buttons |= button_bit(button);
                    json!({"kind": "mouseDown", "button": button, "clickCount": 1})
                }
                ("up", [button]) => {
                    self.buttons &= !button_bit(button);
                    json!({"kind": "mouseUp", "button": button, "clickCount": 1})
                }
                ("wheel", [x, y]) => {
                    json!({"kind": "wheel", "deltaX": number(x), "deltaY": number(y)})
                }
                ("keys", keys) => {
                    self.keys = keys
                        .iter()
                        .map(|key| if *key == "alt" { 1 } else { 8 })
                        .sum();
                    return;
                }
                ("touch" | "drag", [id, x, y]) => {
                    let id: u32 = id.parse().unwrap();
                    let (x, y) = to_page(x, y);
                    self.fingers.retain(|finger| finger.0 != id);
                    self.fingers.push((id, x, y));
                    let kind = if name == "touch" {
                        "touchStart"
                    } else {
                        "touchMove"
                    };
                    drive(&json!({"kind": kind, "points": points(&self.fingers)})).await;
                    return;
                }
                ("lift", [id]) => {
                    let id: u32 = id.parse().unwrap();
                    let index = self.fingers.iter().position(|finger| finger.0 == id);
                    let finger = self.fingers.remove(index.unwrap());
                    drive(&json!({"kind": "touchEnd", "points": points(&[finger])})).await;
                    return;
                }
                ("cancel", []) => {
                    self.fingers.clear();
                    drive(&json!({"kind": "touchCancel"})).await;
                    return;
                }
                other => panic!("{other:?}"),
            };
            let mut command = command;
            command["x"] = self.place.0.into();
            command["y"] = self.place.1.into();
            command["buttons"] = self.buttons.into();
            command["modifiers"] = self.keys.into();
            drive(&command).await;
        }
    }
}

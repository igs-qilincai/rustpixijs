//! Ported from PixiJS v8.24.0 src/events/EventSystem.ts (MIT, see THIRD_PARTY_NOTICES.md). Every browser that has WebGL2
//! or WebGPU has pointer events, so there is no way around them as in PixiJS.

use js_sys::Function;
use rpixi_core::math::Point;
use wasm_bindgen::prelude::*;
use web_sys::{AddEventListenerOptions, Event, EventTarget, HtmlElement, PointerEvent, WheelEvent};

use crate::app::Context;
use crate::events::{
    EventType, FederatedEvent, Modifiers, PointerData, PointerKind, WheelData, WheelMode,
};

#[wasm_bindgen]
extern "C" {
    /// Positions are not whole numbers, which `web_sys` makes of them.
    #[wasm_bindgen(extends = web_sys::MouseEvent, js_name = MouseEvent)]
    type ExactMouseEvent;
    #[wasm_bindgen(method, getter, js_name = clientX)]
    fn client_x(this: &ExactMouseEvent) -> f64;
    #[wasm_bindgen(method, getter, js_name = clientY)]
    fn client_y(this: &ExactMouseEvent) -> f64;
    #[wasm_bindgen(method, getter, js_name = pageX)]
    fn page_x(this: &ExactMouseEvent) -> f64;
    #[wasm_bindgen(method, getter, js_name = pageY)]
    fn page_y(this: &ExactMouseEvent) -> f64;
    #[wasm_bindgen(method, getter, js_name = movementX)]
    fn movement_x(this: &ExactMouseEvent) -> f64;
    #[wasm_bindgen(method, getter, js_name = movementY)]
    fn movement_y(this: &ExactMouseEvent) -> f64;

    #[wasm_bindgen(extends = PointerEvent, js_name = PointerEvent)]
    type ExactPointerEvent;
    #[wasm_bindgen(method, getter)]
    fn width(this: &ExactPointerEvent) -> f64;
    #[wasm_bindgen(method, getter)]
    fn height(this: &ExactPointerEvent) -> f64;
    /// Missing in browsers that do not know it yet.
    #[wasm_bindgen(method, getter, js_name = persistentDeviceId)]
    fn persistent_device_id(this: &ExactPointerEvent) -> Option<f64>;
}

/// What the events come from.
#[derive(Clone)]
pub(super) enum Target {
    Element(HtmlElement),
    /// It gets no events itself, but the page tells of movements, like in PixiJS.
    Offscreen,
}

impl Target {
    /// Left, top, width and height in the window. `size` is that of the canvas in pixels, for those that are not on the
    /// page.
    fn area(&self, size: (u32, u32)) -> [f64; 4] {
        match self {
            Self::Element(element) if element.is_connected() => {
                let area = element.get_bounding_client_rect();
                [area.left(), area.top(), area.width(), area.height()]
            }
            _ => [0.0, 0.0, size.0.into(), size.1.into()],
        }
    }
}

/// Calls `sink` for everything that happens on the page, until it is dropped.
pub(super) struct Listeners {
    pub target: Target,
    sink: Function,
    targets: Vec<(EventTarget, &'static str)>,
}

impl Listeners {
    pub fn new(target: Target, sink: Function) -> Self {
        let mut this = Self {
            target,
            sink,
            targets: Vec::new(),
        };
        let window = web_sys::window();
        let document = window.as_ref().and_then(web_sys::Window::document);
        // In the order of PixiJS. A `pointerout` comes for every lifted finger, so it listens to `pointerleave`.
        this.listen(document, "pointermove");
        let element = match &this.target {
            Target::Element(element) => Some(element.clone()),
            Target::Offscreen => None,
        };
        if let Some(element) = &element {
            _ = element.style().set_property("touch-action", "none");
        }
        for kind in ["pointerdown", "pointerleave", "pointerover"] {
            this.listen(element.clone(), kind);
        }
        this.listen(window, "pointerup");
        for kind in ["wheel", "contextmenu"] {
            this.listen(element.clone(), kind);
        }
        this
    }

    fn listen(&mut self, target: Option<impl Into<EventTarget>>, kind: &'static str) {
        let Some(target) = target.map(Into::into) else {
            return;
        };
        let options = AddEventListenerOptions::new();
        options.set_capture(true);
        if kind == "wheel" {
            options.set_passive(true);
        }
        let result = target.add_event_listener_with_callback_and_add_event_listener_options(
            kind, &self.sink, &options,
        );
        if result.is_ok() {
            self.targets.push((target, kind));
        }
    }
}

impl Drop for Listeners {
    fn drop(&mut self) {
        for (target, kind) in &self.targets {
            _ = target.remove_event_listener_with_callback_and_bool(kind, &self.sink, true);
        }
        if let Target::Element(element) = &self.target {
            _ = element.style().remove_property("touch-action");
        }
    }
}

/// Passes an event of the page on to the nodes.
pub(super) fn deliver(cx: &mut Context<'_>, target: &Target, event: &Event) {
    let kind = match event.type_().as_str() {
        "pointerdown" => EventType::PointerDown,
        "pointermove" => EventType::PointerMove,
        // Also for an element in a shadow tree.
        "pointerup" => match target {
            Target::Element(element) if event.composed_path().get(0).dyn_ref() == Some(element) => {
                EventType::PointerUp
            }
            _ => EventType::PointerUpOutside,
        },
        "pointerover" => EventType::PointerOver,
        "pointerleave" => EventType::PointerOut,
        "wheel" => EventType::Wheel,
        "contextmenu" => EventType::ContextMenu,
        _ => return,
    };
    if !cx.app.events.features.allow(kind) {
        return;
    }
    let Some(mouse) = event.dyn_ref::<ExactMouseEvent>() else {
        return;
    };
    let mut input = FederatedEvent::new(kind);
    input.client = point(mouse.client_x(), mouse.client_y());
    input.page = point(mouse.page_x(), mouse.page_y());
    input.movement = point(mouse.movement_x(), mouse.movement_y());
    input.button = mouse.button();
    input.buttons = mouse.buttons();
    input.modifiers = Modifiers {
        alt: mouse.alt_key(),
        ctrl: mouse.ctrl_key(),
        meta: mouse.meta_key(),
        shift: mouse.shift_key(),
    };
    input.pointer = pointer(event);
    input.wheel = event.dyn_ref::<WheelEvent>().map(wheel);

    let [left, top, width, height] = target.area(cx.app.renderer().size());
    let screen = cx.app.screen();
    input.global = point(
        (mouse.client_x() - left) * f64::from(screen.width) / width,
        (mouse.client_y() - top) * f64::from(screen.height) / height,
    );
    input.screen = input.global;
    if cx.send_event(&input) && event.cancelable() {
        event.prevent_default();
    }
}

const fn point(x: f64, y: f64) -> Point {
    Point::new(x as f32, y as f32)
}

fn pointer(event: &Event) -> PointerData {
    let Some(event) = event.dyn_ref::<ExactPointerEvent>() else {
        // Such as the `contextmenu` of some browsers.
        return PointerData {
            id: 1,
            is_primary: true,
            width: 1.0,
            height: 1.0,
            pressure: 0.5,
            ..PointerData::default()
        };
    };
    PointerData {
        id: event.pointer_id(),
        kind: match event.pointer_type().as_str() {
            "touch" => PointerKind::Touch,
            "pen" => PointerKind::Pen,
            _ => PointerKind::Mouse,
        },
        is_primary: event.is_primary(),
        width: event.width() as f32,
        height: event.height() as f32,
        pressure: event.pressure(),
        tangential_pressure: event.tangential_pressure(),
        tilt_x: event.tilt_x() as f32,
        tilt_y: event.tilt_y() as f32,
        twist: event.twist() as f32,
        persistent_device_id: event.persistent_device_id().unwrap_or_default() as i32,
    }
}

/// Firefox only tells of pixels if the mode is read last.
fn wheel(event: &WheelEvent) -> WheelData {
    let (delta_x, delta_y, delta_z) = (event.delta_x(), event.delta_y(), event.delta_z());
    WheelData {
        delta_x: delta_x as f32,
        delta_y: delta_y as f32,
        delta_z: delta_z as f32,
        mode: match event.delta_mode() {
            WheelEvent::DOM_DELTA_LINE => WheelMode::Line,
            WheelEvent::DOM_DELTA_PAGE => WheelMode::Page,
            _ => WheelMode::Pixel,
        },
    }
}

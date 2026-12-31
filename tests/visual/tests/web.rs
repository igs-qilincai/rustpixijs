//! Shows that Rust tests run in Chrome, that they receive real input, and that failures are noticed.
//! Run with `node tests/visual/run.mjs test -p rpixi-visual --test web`.

#![cfg(target_arch = "wasm32")]

use std::cell::RefCell;
use std::rc::Rc;

use rpixi_visual::engine::Backend;
use rpixi_visual::manifest::Milestone;
use rpixi_visual::runner::{Suite, Variant, capture};
use rpixi_visual::scene::Assets;
use rpixi_visual::web::fetch;
use rpixi_visual::web::input::{Button, Input, Mouse, TouchPoint, send};
use wasm_bindgen::prelude::*;
use wasm_bindgen_test::wasm_bindgen_test;
use web_sys::{HtmlElement, PointerEvent, WheelEvent};

#[derive(Debug, Clone, PartialEq)]
struct Seen {
    kind: String,
    pointer: String,
    trusted: bool,
    position: (i32, i32),
    button: i16,
    buttons: u16,
    shift: bool,
}

/// A 200x100 box at (50, 50) that records the pointer events it receives.
struct Target {
    element: HtmlElement,
    seen: Rc<RefCell<Vec<Seen>>>,
    _listener: Closure<dyn FnMut(PointerEvent)>,
}

impl Target {
    fn new() -> Self {
        let document = web_sys::window().unwrap().document().unwrap();
        let element: HtmlElement = document.create_element("div").unwrap().unchecked_into();
        let style = "position:fixed;left:50px;top:50px;width:200px;height:100px;touch-action:none";
        element.style().set_css_text(style);
        document
            .document_element()
            .unwrap()
            .append_child(&element)
            .unwrap();

        let seen = Rc::new(RefCell::new(Vec::new()));
        let log = Rc::clone(&seen);
        let listener = Closure::new(move |event: PointerEvent| {
            log.borrow_mut().push(Seen {
                kind: event.type_(),
                pointer: event.pointer_type(),
                trusted: event.is_trusted(),
                position: (event.offset_x(), event.offset_y()),
                button: event.button(),
                buttons: event.buttons(),
                shift: event.shift_key(),
            });
        });
        for kind in ["pointerdown", "pointermove", "pointerup"] {
            element
                .add_event_listener_with_callback(kind, listener.as_ref().unchecked_ref())
                .unwrap();
        }
        Self {
            element,
            seen,
            _listener: listener,
        }
    }

    fn kinds(&self) -> Vec<String> {
        self.seen
            .borrow()
            .iter()
            .map(|event| event.kind.clone())
            .collect()
    }
}

impl Drop for Target {
    fn drop(&mut self) {
        self.element.remove();
    }
}

#[wasm_bindgen_test]
async fn mouse_input_is_real() {
    let target = Target::new();
    let at = Mouse::at(60.0, 75.0);
    send(Input::MouseMove(at)).await.unwrap();
    let mut press = at.button(Button::Right, 2, 1);
    press.modifiers = 8;
    send(Input::MouseDown(press)).await.unwrap();
    send(Input::MouseUp(at.button(Button::Right, 0, 1)))
        .await
        .unwrap();
    // Outside the element: nothing must arrive.
    send(Input::MouseMove(Mouse::at(20.0, 20.0))).await.unwrap();

    let event = |kind: &str, button, buttons, shift| Seen {
        kind: kind.to_owned(),
        pointer: "mouse".to_owned(),
        trusted: true,
        position: (10, 25),
        button,
        buttons,
        shift,
    };
    assert_eq!(
        *target.seen.borrow(),
        [
            event("pointermove", -1, 0, false),
            event("pointerdown", 2, 2, true),
            event("pointerup", 2, 0, false),
        ]
    );
}

#[wasm_bindgen_test]
async fn touch_input_is_real() {
    let target = Target::new();
    let point = |x| vec![TouchPoint { id: 1, x, y: 100.0 }];
    send(Input::TouchStart {
        points: point(100.0),
    })
    .await
    .unwrap();
    send(Input::TouchMove {
        points: point(140.0),
    })
    .await
    .unwrap();
    send(Input::TouchEnd { points: Vec::new() }).await.unwrap();

    assert_eq!(target.kinds(), ["pointerdown", "pointermove", "pointerup"]);
    let seen = target.seen.borrow();
    assert!(
        seen.iter()
            .all(|event| event.trusted && event.pointer == "touch")
    );
    assert_eq!(seen[1].position, (90, 50));
}

#[wasm_bindgen_test]
async fn wheel_input_is_real() {
    let target = Target::new();
    let delta = Rc::new(RefCell::new(0.0));
    let log = Rc::clone(&delta);
    let listener = Closure::<dyn FnMut(WheelEvent)>::new(move |event: WheelEvent| {
        *log.borrow_mut() += event.delta_y();
    });
    target
        .element
        .add_event_listener_with_callback("wheel", listener.as_ref().unchecked_ref())
        .unwrap();
    let wheel = Input::Wheel {
        x: 100.0,
        y: 100.0,
        delta_x: 0.0,
        delta_y: 30.0,
    };
    send(wheel).await.unwrap();
    assert_eq!(*delta.borrow(), 30.0);
}

#[wasm_bindgen_test]
async fn viewport_can_be_resized() {
    let viewport = |width, height, scale| Input::Viewport {
        width,
        height,
        scale,
    };
    let window = web_sys::window().unwrap();
    send(viewport(640, 480, 2.0)).await.unwrap();
    assert_eq!(window.device_pixel_ratio(), 2.0);
    assert_eq!(window.inner_width().unwrap(), 640.0);
    send(viewport(800, 600, 1.0)).await.unwrap();
    assert_eq!(window.device_pixel_ratio(), 1.0);
}

#[wasm_bindgen_test]
async fn files_are_fetched_from_the_package_directory() {
    let text = fetch("/selftest/scenes.toml").await.unwrap();
    assert!(text.starts_with(b"# Scenes of the test double"));
    assert_eq!(fetch("/no-such-file").await, Err("status 404".to_owned()));
}

/// Every scene opens an engine of its own. Chrome keeps 16 WebGL2 contexts per page and gives up the
/// oldest ones.
#[wasm_bindgen_test]
async fn engines_can_be_opened_again_and_again() {
    for backend in [Backend::WebGpu, Backend::WebGl2] {
        let mut first = None;
        for round in 0..40 {
            let assets = Assets::from_server();
            let suite = Suite::Milestone(Milestone::M0);
            let capture = capture(suite, "m0-pixel-centers", Variant::Scene, backend, assets);
            let (info, frame) = capture.await.unwrap().unwrap();
            assert_eq!(info.backend, backend);
            assert!(
                *first.get_or_insert_with(|| frame.clone()) == frame,
                "{backend}, {round}"
            );
        }
    }
}

// The two tests below are run by `run.mjs selftest`, which expects the run to fail.

#[wasm_bindgen_test]
#[ignore = "fails on purpose"]
fn broken_test_is_noticed() {
    assert_eq!(1 + 1, 3);
}

#[wasm_bindgen_test]
#[ignore = "fails on purpose"]
async fn broken_async_test_is_noticed() {
    _ = fetch("/selftest/scenes.toml").await;
    panic!("fails on purpose");
}

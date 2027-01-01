//! Real input of the browser, sent by the driver through the DevTools protocol.

use rpixi::app::{App, Context, WebApp};
use rpixi::events::{EventType, FederatedEvent, SceneEvents, WheelMode};
use rpixi_core::interface::EventMode;
use rpixi_core::math::Point;
use rpixi_render::wgpu::Backends;
use serde_json::{Value, json};
use wasm_bindgen::prelude::*;
use wasm_bindgen_test::wasm_bindgen_test;
use web_sys::{HtmlCanvasElement, HtmlElement, ShadowRootMode};

use super::desk::Desk;
use super::{Count, rect, set_modes};
use crate::canvas::{next_frame, shown};
use crate::drawing::options;
use crate::support::Log;

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(catch, js_namespace = rpixiDriver, js_name = send)]
    async fn send_command(json: &str) -> Result<JsValue, JsValue>;
}

/// Returns after the page has got the input, which can be as late as its next frame.
pub async fn drive(command: &Value) {
    let result = send_command(&command.to_string()).await;
    result.expect("run this with `node tests/visual/run.mjs test`");
    next_frame().await;
}

pub async fn set_viewport(width: u32, height: u32, scale: f32) {
    let size = json!({"kind": "viewport", "width": width, "height": height, "scale": scale});
    drive(&size).await;
}

pub fn place(element: &HtmlElement, [left, top, width, height]: [f32; 4]) {
    let style = element.style();
    for (name, length) in [
        ("left", left),
        ("top", top),
        ("width", width),
        ("height", height),
    ] {
        style.set_property(name, &format!("{length}px")).unwrap();
    }
}

async fn mouse(kind: &str, [x, y]: [f32; 2]) {
    let (button, buttons) = match kind {
        "mouseMove" => ("none", 0),
        "mouseDown" => ("left", 1),
        _ => ("left", 0),
    };
    let command = json!({
        "kind": kind, "x": x, "y": y, "button": button, "buttons": buttons, "clickCount": 1,
    });
    drive(&command).await;
}

async fn click(place: [f32; 2]) {
    for kind in ["mouseMove", "mouseDown", "mouseUp"] {
        mouse(kind, place).await;
    }
}

fn element(name: &str) -> HtmlElement {
    let document = web_sys::window().unwrap().document().unwrap();
    document.create_element(name).unwrap().unchecked_into()
}

pub fn body() -> HtmlElement {
    let document = web_sys::window().unwrap().document().unwrap();
    document.body().unwrap()
}

fn log_events(desk: &mut Desk, kind: EventType) -> Log<FederatedEvent> {
    let (_, square) = desk.add_square();
    let log = Log::default();
    let events = log.clone();
    desk.with(|cx| {
        cx.scene
            .on(square, kind, move |_, event| events.add(event.clone()))
            .unwrap();
    });
    log
}

/// The canvas has another size on the page than the screen, other pixels than either, and the page is scrolled.
#[wasm_bindgen_test]
async fn places_on_a_scrolled_page_are_those_in_the_scene() {
    for device_scale in [1.0, 2.0] {
        set_viewport(1000, 800, device_scale).await;
        let mut desk = Desk::new();
        let log = log_events(&mut desk, EventType::PointerDown);
        let space = element("div");
        let style = "position:absolute;left:0;top:0;width:5000px;height:5000px";
        space.style().set_css_text(style);
        body().append_child(&space).unwrap();
        desk.canvas
            .style()
            .set_property("position", "absolute")
            .unwrap();
        place(&desk.canvas, [1500.0, 1200.0, 400.0, 150.0]);
        space.after_with_node_1(&desk.canvas).unwrap();
        let window = web_sys::window().unwrap();
        // The wheel of another test may still scroll the page a little.
        for _ in 0..30 {
            window.scroll_to_with_x_and_y(1400.0, 1100.0);
            next_frame().await;
        }
        for resolution in [1.0, 2.0] {
            desk.with(|cx| cx.resize(800.0, 600.0, resolution));
            click([110.0, 105.0]).await;
            let events = log.take();
            assert_eq!(events.len(), 1);
            let event = &events[0];
            assert_eq!(event.client, Point::new(110.0, 105.0));
            assert_eq!(event.page, Point::new(1510.0, 1205.0));
            assert_eq!(event.global, Point::new(20.0, 20.0));
        }
        window.scroll_to_with_x_and_y(0.0, 0.0);
        space.remove();
        desk.canvas.remove();
    }
    set_viewport(1000, 800, 1.0).await;
}

#[wasm_bindgen_test]
async fn the_wheel_says_how_far_it_turns() {
    set_viewport(1000, 800, 1.0).await;
    let mut desk = Desk::new();
    let log = log_events(&mut desk, EventType::Wheel);
    mouse("mouseMove", [20.0, 20.0]).await;
    drive(&json!({"kind": "wheel", "x": 20, "y": 20, "deltaX": -3.5, "deltaY": 120})).await;
    let wheel = log.take()[0].wheel.unwrap();
    assert_eq!((wheel.delta_x, wheel.delta_y), (-3.5, 120.0));
    assert_eq!(wheel.mode, WheelMode::Pixel);
}

/// Without frames, somebody has to draw after a new size, but input counts at the right places before that.
#[wasm_bindgen_test]
async fn places_are_right_before_the_next_picture() {
    set_viewport(1000, 800, 1.0).await;
    for backends in [Backends::GL, Backends::BROWSER_WEBGPU] {
        for (auto_density, css) in [(false, ""), (false, "width:100px;height:100px"), (true, "")] {
            let canvas: HtmlCanvasElement = element("canvas").unchecked_into();
            let style = format!("position:fixed;left:10px;top:10px;{css}");
            canvas.style().set_css_text(&style);
            body().append_child(&canvas).unwrap();
            let mut options = options(backends);
            (options.renderer.width, options.renderer.height) = (100.0, 100.0);
            options.auto_density = auto_density;
            options.auto_start = false;
            let log = Log::default();
            let places = log.clone();
            let app = WebApp::open(canvas.clone(), options, move |cx| {
                let stage = cx.app.stage();
                let node = rect(cx, stage, [0.0, 0.0, 400.0, 400.0]);
                set_modes(cx, EventMode::Static, [node]);
                let listener = move |_: &mut Context<'_>, event: &mut FederatedEvent| {
                    places.add(event.global);
                };
                cx.scene.on(node, EventType::PointerTap, listener).unwrap();
                cx.render_stage().unwrap();
            });
            let app = app.await.unwrap();
            let sizes = [
                (200.0, 200.0, 1.0),
                (100.0, 100.0, 2.0),
                (100.0, 100.0, 1.0),
            ];
            for (width, height, resolution) in sizes {
                app.with(|cx| cx.resize(width, height, resolution)).unwrap();
                let pixels = (width * resolution) as u32;
                assert_eq!((canvas.width(), canvas.height()), (pixels, pixels));
                click([40.0, 30.0]).await;
                app.with(|cx| cx.render_stage().unwrap()).unwrap();
                assert_eq!((canvas.width(), canvas.height()), (pixels, pixels));
                assert!(shown(&canvas).iter().all(|row| !row.contains('.')));
                click([40.0, 30.0]).await;
                let scale = match (auto_density, css) {
                    (true, _) => 1.0,
                    (false, "") => 1.0 / resolution,
                    _ => width / 100.0,
                };
                let place = Point::new(30.0 * scale, 20.0 * scale);
                let case = format!("{backends:?} {auto_density} {css} {width} {resolution}");
                assert_eq!(log.take(), [place, place], "{case}");
            }
            app.destroy();
            canvas.remove();
        }
    }
}

/// What covers the canvas can pass its input on.
#[wasm_bindgen_test]
async fn another_element_can_take_the_input() {
    set_viewport(1000, 800, 1.0).await;
    let mut desk = Desk::new();
    let (_, square) = desk.add_square();
    let (pressed, menus) = (Count::default(), Count::default());
    desk.with(|cx| {
        pressed.on(cx, square, EventType::PointerDown);
        menus.on(cx, square, EventType::ContextMenu);
        cx.scene.set_cursor(square, "pointer").unwrap();
    });
    let cover = element("div");
    cover.style().set_css_text("position:fixed");
    place(&cover, [0.0, 0.0, 800.0, 600.0]);
    body().append_child(&cover).unwrap();
    click([20.0, 20.0]).await;
    assert_eq!(pressed.get(), 0);

    desk.with(|cx| cx.app.set_target_element(Some(cover.clone())));
    assert_eq!(value_of(&desk.canvas, "touch-action"), "");
    assert_eq!(value_of(&cover, "touch-action"), "none");
    // As in PixiJS, it only gets the cursor when that changes.
    click([100.0, 100.0]).await;
    assert_eq!(value_of(&cover, "cursor"), "inherit");
    click([20.0, 20.0]).await;
    assert_eq!(pressed.get(), 1);
    assert_eq!(value_of(&cover, "cursor"), "pointer");
    desk.open_menu(20.0, 20.0);
    assert_eq!(menus.get(), 0);
    cover
        .dispatch_event(&web_sys::MouseEvent::new("contextmenu").unwrap())
        .unwrap();
    assert_eq!(menus.get(), 1);

    desk.with(|cx| cx.app.set_target_element(None));
    click([20.0, 20.0]).await;
    assert_eq!(pressed.get(), 1);
    cover.remove();
}

/// Presses the mouse and a finger on a node, and releases them at several places.
async fn releases_are_told_apart(mode: ShadowRootMode) {
    use EventType::{PointerTap, PointerUp, PointerUpOutside};
    set_viewport(1000, 800, 1.0).await;
    let mut desk = Desk::in_shadow(mode);
    desk.outside
        .style()
        .set_property("position", "fixed")
        .unwrap();
    // Larger than the canvas.
    place(&desk.outside, [0.0, 0.0, 900.0, 700.0]);
    let log = Log::default();
    desk.with(|cx| {
        // It would go on below the canvas.
        let stage = cx.app.stage();
        let column = rect(cx, stage, [0.0, 0.0, 50.0, 1000.0]);
        set_modes(cx, EventMode::Static, [column]);
        for kind in [PointerUp, PointerTap, PointerUpOutside] {
            let log = log.clone();
            let listener = move |_: &mut Context<'_>, _: &mut FederatedEvent| log.add(kind);
            cx.scene.on(column, kind, listener).unwrap();
        }
        cx.render_stage().unwrap();
    });
    let (inside, outside) = (vec![PointerUp, PointerTap], vec![PointerUpOutside]);
    // The last column is for fingers, which belong to the canvas wherever they go.
    let cases = [
        ([30.0, 30.0], &inside, &inside),
        // Next to the node, below the canvas, and below the element around it.
        ([400.0, 400.0], &outside, &outside),
        ([20.0, 650.0], &outside, &inside),
        ([20.0, 750.0], &outside, &inside),
        ([20.0, 20.0], &inside, &inside),
    ];
    for (to, expected, _) in cases {
        mouse("mouseMove", [20.0, 20.0]).await;
        mouse("mouseDown", [20.0, 20.0]).await;
        mouse("mouseMove", to).await;
        mouse("mouseUp", to).await;
        assert_eq!(log.take(), *expected, "the mouse at {to:?}");
    }
    for (to, _, expected) in cases {
        for (kind, [x, y]) in [
            ("touchStart", [20.0, 20.0]),
            ("touchMove", to),
            ("touchEnd", to),
        ] {
            drive(&json!({"kind": kind, "points": [{"id": 3, "x": x, "y": y}]})).await;
        }
        assert_eq!(log.take(), *expected, "a finger at {to:?}");
    }
}

#[wasm_bindgen_test]
async fn releases_are_told_apart_in_an_open_shadow_tree() {
    releases_are_told_apart(ShadowRootMode::Open).await;
}

/// In PixiJS, all of them are outside.
#[wasm_bindgen_test]
async fn releases_are_told_apart_in_a_closed_shadow_tree() {
    releases_are_told_apart(ShadowRootMode::Closed).await;
}

fn value_of(element: &HtmlElement, property: &str) -> String {
    element.style().get_property_value(property).unwrap()
}

/// Nothing of an application that has ended stays on the page.
#[wasm_bindgen_test]
async fn nothing_listens_after_the_end() {
    set_viewport(1000, 800, 1.0).await;
    let canvas: HtmlCanvasElement = element("canvas").unchecked_into();
    canvas
        .style()
        .set_css_text("position:fixed;left:0;top:0;width:800px;height:600px");
    body().append_child(&canvas).unwrap();
    let count = Count::default();
    let app = App::with_renderer(
        rpixi::app::testing::TestRenderer::new(),
        std::rc::Rc::new(rpixi_render::registry::ManualClock::default()),
    );
    let app = WebApp::with_app(app, canvas.clone(), |cx| {
        let stage = cx.app.stage();
        let square = rect(cx, stage, [0.0, 0.0, 50.0, 50.0]);
        set_modes(cx, EventMode::Static, [square]);
        count.on(cx, square, EventType::PointerDown);
        cx.render_stage().unwrap();
    });
    assert_eq!(value_of(&canvas, "touch-action"), "none");
    click([20.0, 20.0]).await;
    assert_eq!(count.get(), 1);
    app.destroy();
    assert_eq!(value_of(&canvas, "touch-action"), "");
    assert!(canvas.is_connected());
    click([20.0, 20.0]).await;
    assert_eq!(count.get(), 1);
    canvas.remove();
}

/// The application draws into the `OffscreenCanvas` of a canvas on the page, and gets its input from there.
#[wasm_bindgen_test]
async fn an_offscreen_canvas_gets_input_from_the_page() {
    set_viewport(1000, 800, 1.0).await;
    let canvas: HtmlCanvasElement = element("canvas").unchecked_into();
    canvas.style().set_css_text("position:fixed");
    place(&canvas, [10.0, 10.0, 400.0, 200.0]);
    body().append_child(&canvas).unwrap();
    let count = Count::default();
    let offscreen = canvas.transfer_control_to_offscreen().unwrap();
    let options = options(rpixi_render::wgpu::Backends::GL);
    let app = WebApp::open(offscreen, options, |cx| {
        assert!(cx.app.canvas().is_none());
        cx.app
            .set_target_element(Some(canvas.clone().unchecked_into()));
        let stage = cx.app.stage();
        // The screen has 4 x 2 units.
        let square = rect(cx, stage, [1.0, 1.0, 1.0, 1.0]);
        set_modes(cx, EventMode::Static, [square]);
        count.on(cx, square, EventType::Click);
        cx.render_stage().unwrap();
    });
    let app = app.await.unwrap();
    click([50.0, 50.0]).await;
    assert_eq!(count.get(), 0);
    click([160.0, 160.0]).await;
    assert_eq!(count.get(), 1);
    app.destroy();
    canvas.remove();
}

/// Such as those that a handler sends by itself.
#[wasm_bindgen_test]
fn events_that_arrive_during_another_one_wait_for_its_end() {
    let (mut desk, _, square) = Desk::with_square();
    let log = Log::default();
    let (order, canvas) = (log.clone(), desk.canvas.clone());
    desk.with(|cx| {
        cx.scene
            .on(square, EventType::PointerDown, move |_, _| {
                order.add("down begins");
                let menu = web_sys::MouseEvent::new("contextmenu").unwrap();
                canvas.dispatch_event(&menu).unwrap();
                let options = web_sys::PointerEventInit::new();
                options.set_bubbles(true);
                let up = web_sys::PointerEvent::new_with_event_init_dict("pointerup", &options);
                canvas.dispatch_event(&up.unwrap()).unwrap();
                order.add("down ends");
            })
            .unwrap();
        for (kind, entry) in [
            (EventType::ContextMenu, "menu"),
            (EventType::PointerUp, "up"),
            (EventType::PointerUpOutside, "up outside"),
        ] {
            let order = log.clone();
            let listener = move |_: &mut Context<'_>, _: &mut FederatedEvent| order.add(entry);
            cx.scene.on(square, kind, listener).unwrap();
        }
    });
    desk.press(20.0, 20.0);
    let expected = ["down begins", "down ends", "menu", "up"];
    assert_eq!(log.take(), expected);
}

//! Applications on a canvas, driven by the browser.

use std::cell::Cell;
use std::rc::Rc;

use js_sys::{Function, Promise};
use rpixi::app::{App, UpdatePriority, WebApp};
use rpixi_core::interface::CapturedImage;
use rpixi_render::gpu::Screen;
use rpixi_render::registry::{Clock, ManualClock, SystemClock};
use rpixi_render::wgpu::Backends;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::JsFuture;
use web_sys::{
    CanvasRenderingContext2d, HtmlCanvasElement, WebGl2RenderingContext, WebglLoseContext, Window,
};

use crate::drawing::{on_all_backends, options, rows};
use crate::support::{Log, square};

pub fn window() -> Window {
    web_sys::window().unwrap()
}

pub fn new_canvas() -> HtmlCanvasElement {
    let document = window().document().unwrap();
    document.create_element("canvas").unwrap().unchecked_into()
}

/// What the page shows. Only complete in the task that presented it.
pub fn shown(canvas: &HtmlCanvasElement) -> Vec<String> {
    let (width, height) = (canvas.width(), canvas.height());
    let copy = new_canvas();
    copy.set_width(width);
    copy.set_height(height);
    let context: CanvasRenderingContext2d =
        copy.get_context("2d").unwrap().unwrap().unchecked_into();
    context
        .draw_image_with_html_canvas_element(canvas, 0.0, 0.0)
        .unwrap();
    let data = context.get_image_data(0.0, 0.0, width.into(), height.into());
    rows(&CapturedImage {
        width,
        height,
        pixels: data.unwrap().data().0,
    })
}

pub async fn next_frame() {
    let frame = Promise::new(&mut |resolve: Function, _| {
        window().request_animation_frame(&resolve).unwrap();
    });
    JsFuture::from(frame).await.unwrap();
}

/// Everything that is drawn during a frame appears together, on top of the background.
async fn a_step_draws_everything_at_once(backends: Backends) {
    let canvas = new_canvas();
    let clock = ManualClock::default();
    let mut options = options(backends);
    options.renderer.clock = Rc::new(clock.clone());
    options.renderer.screen = Some(Screen::Canvas(canvas.clone()));
    let mut app = App::open(options).await.unwrap();
    app.with(|cx| {
        square(cx.scene, cx.app.stage(), 1, [255, 0, 0, 255]);
        let overlay = cx.scene.create(rpixi_core::interface::NodeKind::Container);
        let green = square(cx.scene, overlay, 1, [0, 255, 0, 255]);
        cx.scene.set_position(green, (3.0, 1.0)).unwrap();
        cx.app
            .ticker
            .add_with(UpdatePriority::UTILITY, move |cx, _| {
                let options = rpixi_core::interface::RenderOptions {
                    clear: None,
                    ..cx.app.screen_options()
                };
                cx.render(overlay, &options).unwrap();
            });
    });
    for _ in 0..2 {
        clock.advance(16.0);
        let frame = app.frame().unwrap();
        assert!(frame.is_presented && frame.report.errors.is_empty());
        assert_eq!(shown(&canvas), ["RBBB", "BBBG"]);
    }
    app.with(|cx| {
        cx.resize(2.0, 1.0, 1.0);
        cx.render_stage().unwrap();
    });
    assert_eq!(shown(&canvas), ["RB"]);
    // Nothing is new while the clock stands still.
    assert!(!app.frame().unwrap().is_presented);
}

/// Without clearing, the stage leaves what was drawn before it in the same frame, but nothing of earlier ones.
async fn the_stage_can_be_drawn_on_top(backends: Backends) {
    let canvas = new_canvas();
    let clock = ManualClock::default();
    let mut options = options(backends);
    options.clear_before_render = false;
    options.renderer.clock = Rc::new(clock.clone());
    options.renderer.screen = Some(Screen::Canvas(canvas.clone()));
    let mut app = App::open(options).await.unwrap();
    let red = app.with(|cx| {
        let red = square(cx.scene, cx.app.stage(), 1, [255, 0, 0, 255]);
        let below = cx.scene.create(rpixi_core::interface::NodeKind::Container);
        let green = square(cx.scene, below, 1, [0, 255, 0, 255]);
        cx.scene.set_position(green, (3.0, 1.0)).unwrap();
        cx.app.ticker.add(move |cx, _| {
            cx.render(below, &cx.app.screen_options()).unwrap();
        });
        red
    });
    for (x, expected) in [(0.0, ["R...", "...G"]), (1.0, [".R..", "...G"])] {
        app.with(|cx| cx.scene.set_position(red, (x, 0.0)).unwrap());
        clock.advance(16.0);
        assert!(app.frame().unwrap().is_presented);
        assert_eq!(shown(&canvas), expected);
    }
}

async fn the_browser_calls_for_frames(backends: Backends) {
    let canvas = new_canvas();
    let count = Rc::new(Cell::new(0));
    let frames = count.clone();
    let app = WebApp::open(canvas.clone(), options(backends), move |cx| {
        cx.app.ticker.add(move |_, tick| {
            assert!(tick.elapsed_ms > 0.0);
            frames.set(frames.get() + 1);
        });
    });
    let app = app.await.unwrap();
    while count.get() < 3 {
        next_frame().await;
    }

    // Tasks go on without frames.
    app.with(|cx| cx.app.ticker.stop()).unwrap();
    let before = count.get();
    let log = Log::default();
    let done = log.clone();
    app.with(|cx| {
        cx.spawn(next_frame(), move |_, ()| done.add("done"));
    });
    app.settled().await;
    assert_eq!(log.take(), ["done"]);
    next_frame().await;
    next_frame().await;
    assert_eq!(count.get(), before);

    app.with(|cx| cx.app.ticker.start()).unwrap();
    while count.get() < before + 2 {
        next_frame().await;
    }

    // A callback can end the application that it belongs to.
    let other = app.clone();
    app.with(|cx| {
        cx.app.ticker.add(move |cx, _| {
            assert!(other.with(|_| ()).is_none());
            cx.app.exit();
        });
    });
    while app.with(|_| ()).is_some() {
        next_frame().await;
    }
    let last = count.get();
    next_frame().await;
    next_frame().await;
    assert_eq!(count.get(), last);
    app.settled().await;
    app.destroy();
}

/// Nothing panics, and nothing goes on in the background. Going on with a new device is left to whoever opened it.
async fn a_lost_device_ends_the_application(backends: Backends) {
    let canvas = new_canvas();
    let count = Rc::new(Cell::new(0));
    let frames = count.clone();
    let app = WebApp::open(canvas.clone(), options(backends), move |cx| {
        square(cx.scene, cx.app.stage(), 1, [255, 0, 0, 255]);
        cx.app.ticker.add(move |_, _| frames.set(frames.get() + 1));
    });
    let app = app.await.unwrap();
    while count.get() < 2 {
        next_frame().await;
    }
    if backends == Backends::GL {
        let context = canvas.get_context("webgl2").unwrap().unwrap();
        let context: WebGl2RenderingContext = context.unchecked_into();
        let extension = context.get_extension("WEBGL_lose_context");
        let extension: WebglLoseContext = extension.unwrap().unwrap().unchecked_into();
        extension.lose_context();
    } else {
        app.with(|cx| cx.app.wgpu().unwrap().gpu().device().destroy())
            .unwrap();
    }
    while app.with(|_| ()).is_some() {
        next_frame().await;
    }
    let last = count.get();
    next_frame().await;
    next_frame().await;
    assert_eq!(count.get(), last);
    app.settled().await;
    app.destroy();
}

async fn a_callback_can_destroy_the_application_from_outside(backends: Backends) {
    let count = Rc::new(Cell::new(0));
    let frames = count.clone();
    let canvas = web_sys::OffscreenCanvas::new(4, 2).unwrap();
    let app = WebApp::open(canvas, options(backends), |_| ())
        .await
        .unwrap();
    let handle = app.clone();
    app.with(|cx| {
        cx.app.ticker.add(move |_, _| {
            frames.set(frames.get() + 1);
            handle.destroy();
        })
    });
    while app.with(|_| ()).is_some() {
        next_frame().await;
    }
    next_frame().await;
    assert_eq!(count.get(), 1);
}

on_all_backends!(
    a_step_draws_everything_at_once,
    the_stage_can_be_drawn_on_top,
    the_browser_calls_for_frames,
    a_lost_device_ends_the_application,
    a_callback_can_destroy_the_application_from_outside,
);

#[wasm_bindgen_test::wasm_bindgen_test]
async fn the_clock_is_that_of_frames() {
    // The first frame can have begun long ago if the page was busy.
    next_frame().await;
    let clock = SystemClock::default();
    let before = clock.now_ms();
    let time = Promise::new(&mut |resolve: Function, _| {
        window().request_animation_frame(&resolve).unwrap();
    });
    let time = JsFuture::from(time).await.unwrap().as_f64().unwrap();
    // A frame begins a little before its callbacks run.
    assert!((before - 100.0..=clock.now_ms()).contains(&time));
}

//! Applications on a canvas, driven by the browser.

use std::cell::Cell;
use std::rc::Rc;

use js_sys::{Function, Promise};
use rpixi::app::{App, DeviceEvent, UpdatePriority, WebApp};
use rpixi_core::interface::CapturedImage;
use rpixi_render::gpu::{CreateSurface, Screen};
use rpixi_render::registry::{Clock, ManualClock, SystemClock};
use rpixi_render::wgpu::{self, Backends};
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

/// Can take the context of a canvas away, and lets the browser restore it.
pub fn lose_context_extension(canvas: &HtmlCanvasElement) -> WebglLoseContext {
    let context = canvas.get_context("webgl2").unwrap().unwrap();
    let context: WebGl2RenderingContext = context.unchecked_into();
    let extension = context.get_extension("WEBGL_lose_context");
    extension.unwrap().unwrap().unchecked_into()
}

pub async fn sleep(ms: i32) {
    let elapsed = Promise::new(&mut |resolve: Function, _| {
        window()
            .set_timeout_with_callback_and_timeout_and_arguments_0(&resolve, ms)
            .unwrap();
    });
    JsFuture::from(elapsed).await.unwrap();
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

/// The browser wakes the application, which draws again even if the ticker stands still. With WebGL2, nothing is tried
/// before the browser gives the context back.
async fn a_canvas_shows_its_picture_again_after_a_loss(backends: Backends) {
    for is_running in [true, false] {
        let canvas = new_canvas();
        let log = Log::default();
        let events = log.clone();
        let app = WebApp::open(canvas.clone(), options(backends), |cx| {
            square(cx.scene, cx.app.stage(), 1, [255, 0, 0, 255]);
            cx.app.on_device(move |_, event| {
                events.add(match event {
                    DeviceEvent::Lost(_) => "lost",
                    DeviceEvent::Restored => "restored",
                    _ => "failed",
                });
            });
        });
        let app = app.await.unwrap();
        next_frame().await;
        next_frame().await;
        if !is_running {
            app.with(|cx| cx.app.ticker.stop()).unwrap();
        }
        for _ in 0..3 {
            let extension = (backends == Backends::GL).then(|| lose_context_extension(&canvas));
            match &extension {
                Some(extension) => extension.lose_context(),
                None => app
                    .with(|cx| cx.app.wgpu().unwrap().gpu().device().destroy())
                    .unwrap(),
            }
            if let Some(extension) = &extension {
                sleep(100).await;
                assert_eq!(log.take(), ["lost"]);
                assert!(!app.with(|cx| cx.app.recover()).unwrap());
                sleep(50).await;
                assert_eq!(log.take(), [""; 0]);
                extension.restore_context();
            }
            let mut events = Vec::new();
            while events.last() != Some(&"restored") {
                next_frame().await;
                events.extend(log.take());
            }
            // Only the canvas itself tells what the page shows. It is asked before the next picture is drawn.
            let mut picture = Vec::new();
            for _ in 0..10 {
                next_frame().await;
                picture = shown(&canvas);
                if picture == ["RBBB", "BBBB"] {
                    break;
                }
            }
            assert_eq!(picture, ["RBBB", "BBBB"], "{is_running}");
        }
        app.destroy();
    }
}

/// Only the application knows how it has created its surface.
#[wasm_bindgen_test::wasm_bindgen_test]
async fn a_surface_of_ones_own_needs_a_source() {
    let canvas = new_canvas();
    let create: Rc<CreateSurface<'static>> = {
        let canvas = canvas.clone();
        Rc::new(move |instance: &wgpu::Instance| {
            instance.create_surface(wgpu::SurfaceTarget::Canvas(canvas.clone()))
        })
    };
    let mut options = options(Backends::BROWSER_WEBGPU);
    options.renderer.screen = Some(Screen::Surface(&*create));
    let mut app = App::open(options).await.unwrap();
    let log = Log::default();
    let events = log.clone();
    app.with(|cx| {
        square(cx.scene, cx.app.stage(), 1, [255, 0, 0, 255]);
        cx.app.on_device(move |_, event| {
            events.add(match event {
                DeviceEvent::Lost(_) => "lost".to_owned(),
                DeviceEvent::Restored => "restored".to_owned(),
                other => format!("{other:?}"),
            });
        });
    });
    app.frame().unwrap();
    app.with(|cx| cx.app.wgpu().unwrap().gpu().device().destroy());
    let mut events = Vec::new();
    while events.len() < 2 {
        next_frame().await;
        app.frame().unwrap();
        events.extend(log.take());
    }
    assert!(events[1].contains("set_surface_source"), "{events:?}");

    app.with(|cx| {
        cx.app.set_surface_source(create.clone());
        assert!(cx.app.recover());
    });
    while !events.contains(&"restored".to_owned()) {
        next_frame().await;
        app.frame().unwrap();
        events.extend(log.take());
    }
    assert_eq!(events.len(), 3);
    app.with(|cx| cx.render_stage()).unwrap();
    assert_eq!(shown(&canvas), ["RBBB", "BBBB"]);
}

/// Neither the old nor the new device stays, and somebody else can use the canvas.
async fn an_application_can_be_destroyed_without_a_device(backends: Backends) {
    for waits in [0, 1, 5, 30] {
        let canvas = new_canvas();
        let app = WebApp::open(canvas.clone(), options(backends), |_| ());
        let app = app.await.unwrap();
        next_frame().await;
        let extension = (backends == Backends::GL).then(|| lose_context_extension(&canvas));
        match &extension {
            Some(extension) => extension.lose_context(),
            None => app
                .with(|cx| cx.app.wgpu().unwrap().gpu().device().destroy())
                .unwrap(),
        }
        sleep(waits).await;
        app.destroy();
        assert!(app.with(|_| ()).is_none());
        sleep(20).await;
        if let Some(extension) = &extension {
            extension.restore_context();
            sleep(20).await;
        }
        let app = WebApp::open(canvas.clone(), options(backends), |cx| {
            square(cx.scene, cx.app.stage(), 1, [255, 0, 0, 255]);
            cx.render_stage().unwrap();
        });
        let app = app.await.unwrap();
        next_frame().await;
        app.with(|cx| {
            cx.render_stage().unwrap();
            assert_eq!(cx.app.wgpu().unwrap().gpu().take_errors(), [""; 0]);
        });
        assert_eq!(shown(&canvas), ["RBBB", "BBBB"], "{waits}");
        app.destroy();
    }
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
    a_canvas_shows_its_picture_again_after_a_loss,
    an_application_can_be_destroyed_without_a_device,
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

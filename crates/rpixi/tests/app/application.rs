//! Ported from PixiJS v8.24.0 src/app/__tests__/Application.test.ts and src/ticker/__tests__/TickerPlugin.test.ts (MIT,
//! see THIRD_PARTY_NOTICES.md), with single cases about options of the application from other files.

use std::cell::Cell;
use std::rc::Rc;

use rpixi::app::{
    App, AppOptions, Context, DestroyOptions, ExtractOptions, ExtractTarget, Ticker, UpdatePriority,
};
use rpixi_core::graphics::{GraphicsContext, GraphicsPath, default_bezier_smoothness};
use rpixi_core::interface::{
    CaptureOptions, EventMode, Mask, NodeKind, RenderError, SamplerStyle, ScaleMode, Texture,
    TextureDescriptor, TextureFrame, WrapMode,
};
use rpixi_core::scene::Sprite;
use rpixi_core::shapes::Rectangle;
use rpixi_render::registry::ManualClock;
use rpixi_render::wgpu::Backends;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

use crate::drawing::{TIMEOUT, on_all_backends, options, rows};
use crate::support::{Log, Stand, square};

/// An application whose time only goes on with its clock.
async fn open(change: impl FnOnce(&mut AppOptions<'_>), backends: Backends) -> (App, ManualClock) {
    let clock = ManualClock::default();
    let mut options = options(backends);
    options.renderer.clock = Rc::new(clock.clone());
    change(&mut options);
    (App::open(options).await.unwrap(), clock)
}

#[test]
fn children_of_the_stage_outlive_the_application() {
    let mut stand = Stand::new();
    let (stage, child) = stand.app.with(|cx| {
        let stage = cx.app.stage();
        (stage, square(cx.scene, stage, 1, [255; 4]))
    });
    let scene = stand.app.destroy(&DestroyOptions::default());
    assert!(!scene.contains(stage));
    assert!(scene.contains(child));
    assert_eq!(scene.parent(child), None);
}

#[test]
fn the_application_can_take_its_children_along() {
    let mut stand = Stand::new();
    let nodes = stand.app.with(|cx| {
        let stage = cx.app.stage();
        let child = cx.scene.create(NodeKind::Container);
        cx.scene.add_child(stage, child).unwrap();
        let inner = square(cx.scene, child, 1, [255; 4]);
        [stage, child, inner]
    });
    let scene = stand.app.destroy(&DestroyOptions { children: true });
    assert!(nodes.iter().all(|node| !scene.contains(*node)));
}

/// One application after the other, on the same device settings. The first leaves nothing on the GPU.
async fn applications_can_follow_each_other(backends: Backends) {
    for children in [false, true] {
        let (mut app, clock) = open(|_| (), backends).await;
        let nodes = app.with(|cx| {
            let stage = cx.app.stage();
            let graphics = GraphicsContext::new();
            graphics.rect(0.0, 0.0, 10.0, 10.0).fill("red");
            let masked = square(cx.scene, stage, 1, [255, 0, 0, 255]);
            let mask = square(cx.scene, stage, 1, [255, 0, 0, 255]);
            cx.scene.set_mask(masked, Some(Mask::new(mask))).unwrap();
            let shape = cx.scene.create(NodeKind::Graphics(graphics.into()));
            cx.scene.add_child(stage, shape).unwrap();
            let shown = square(cx.scene, stage, 1, [0, 255, 0, 255]);
            [stage, masked, mask, shape, shown]
        });
        clock.advance(16.0);
        app.with(|cx| {
            let image = cx.extract(nodes[4], &ExtractOptions::default());
            cx.spawn(image, |_, image| {
                assert_eq!(rows(&image.unwrap()), ["G"]);
            });
        });
        app.settled().await;
        app.with(|cx| {
            let stats = *cx.app.wgpu().unwrap().stats();
            assert!(stats.live_textures > 0 && stats.live_buffers > 0);
            // This is the first thing that `App::destroy` does, and the last that can be asked for its result.
            cx.app.renderer().destroy();
            let options = CaptureOptions {
                width: 1,
                height: 1,
                clear: [0.0; 4],
                transform: None,
                antialias: false,
                timeout: TIMEOUT,
            };
            let image = cx.capture(nodes[4], 1.0, &options);
            cx.spawn(image, |_, image| {
                assert_eq!(image, Err(RenderError::Destroyed));
            });
            let stats = *cx.app.wgpu().unwrap().stats();
            assert_eq!((stats.live_textures, stats.live_buffers), (0, 0));
        });
        app.settled().await;
        let scene = app.destroy(&DestroyOptions { children });
        let left = nodes.iter().filter(|node| scene.contains(**node)).count();
        assert_eq!(left, if children { 0 } else { nodes.len() - 1 });
    }
}

/// Two pixels that are mixed wherever they do not lie exactly on those of the target.
async fn round_pixels_is_an_option(backends: Backends) {
    for round_pixels in [false, true] {
        let (mut app, _) = open(
            |options| options.renderer.round_pixels = round_pixels,
            backends,
        )
        .await;
        let log = Log::default();
        app.with(|cx| {
            let descriptor = TextureDescriptor {
                style: SamplerStyle::new(WrapMode::ClampToEdge, ScaleMode::Linear),
                ..TextureDescriptor::new(2, 1)
            };
            let pixels = vec![255, 0, 0, 255, 0, 255, 0, 255];
            let texture = cx.scene.textures.create(descriptor, pixels).unwrap();
            let group = cx.scene.create(NodeKind::Container);
            let sprite = cx.scene.create(Sprite::new(texture));
            cx.scene.add_child(group, sprite).unwrap();
            cx.scene.set_position(sprite, (0.4, 0.0)).unwrap();
            let options = ExtractOptions {
                region: Some(Rectangle::new(0.0, 0.0, 2.0, 1.0)),
                ..ExtractOptions::default()
            };
            let image = cx.extract(group, &options);
            let result = log.clone();
            cx.spawn(image, move |_, image| result.add(rows(&image.unwrap())));
        });
        app.settled().await;
        let expected = if round_pixels { "RG" } else { "R?" };
        assert_eq!(log.take(), [[expected]]);
    }
}

async fn the_mode_of_nodes_is_an_option(backends: Backends) {
    for mode in [EventMode::Passive, EventMode::Dynamic] {
        let (mut app, _) = open(|options| options.event_mode = mode, backends).await;
        app.with(|cx| {
            let node = cx.scene.create(NodeKind::Container);
            for node in [cx.app.stage(), node] {
                assert_eq!(cx.scene.event_mode(node), mode);
                assert_eq!(cx.scene.is_interactive(node), mode.is_interactive());
            }
        });
    }
}

/// How high curves reach that are drawn as lines: the higher, the more points they have.
fn height_of_curves() -> f32 {
    let curves = (1..40).map(|i| {
        let mut path = GraphicsPath::new();
        path.move_to(0.0, 0.0);
        let height = 7.0 * i as f32;
        path.bezier_curve_to(10.0, height, 60.0, height, 100.0, 0.0, None);
        path.bounds().max_y
    });
    curves.sum()
}

async fn curves_are_as_smooth_as_the_application_wants(backends: Backends) {
    let before = default_bezier_smoothness();
    let mut heights = Vec::new();
    for smoothness in [0.5, 0.75] {
        open(
            |options| options.bezier_smoothness = Some(smoothness),
            backends,
        )
        .await;
        heights.push(height_of_curves());
    }
    assert!(heights[1] > heights[0], "{heights:?}");
    open(|_| (), backends).await;
    assert_eq!(default_bezier_smoothness(), 0.75);
    open(|options| options.bezier_smoothness = Some(before), backends).await;
}

/// Extracts a part of a node, and a part of a texture.
async fn pictures_can_be_extracted(backends: Backends) {
    let (mut app, _) = open(|_| (), backends).await;
    let log = Log::default();
    // Errors arrive first.
    let count = Cell::new(0);
    let extract = |cx: &mut Context<'_>, target: ExtractTarget, options: &ExtractOptions| {
        let image = cx.extract(target, options);
        let (log, index) = (log.clone(), count.replace(count.get() + 1));
        cx.spawn(image, move |_, image| {
            log.add((index, image.map(|image| rows(&image))));
        });
    };
    app.with(|cx| {
        let group = cx.scene.create(NodeKind::Container);
        let red = square(cx.scene, group, 1, [255, 0, 0, 255]);
        let green = square(cx.scene, group, 1, [0, 255, 0, 255]);
        cx.scene.set_position(red, (5.0, 5.0)).unwrap();
        cx.scene.set_position(green, (6.0, 6.0)).unwrap();
        let options = ExtractOptions::default();
        // The bounds decide.
        extract(cx, group.into(), &options);
        let blue = ExtractOptions {
            clear: [0.0, 0.0, 1.0, 1.0],
            region: Some(Rectangle::new(6.0, 5.0, 1.0, 2.0)),
            resolution: Some(2.0),
            ..options.clone()
        };
        extract(cx, group.into(), &blue);
        // Not even the color behind it is there, as in PixiJS.
        cx.scene.set_visible(group, false).unwrap();
        extract(cx, group.into(), &blue);
        cx.scene.set_visible(group, true).unwrap();
        let empty = cx.scene.create(NodeKind::Container);
        extract(cx, empty.into(), &options);
        let count = cx.scene.textures.iter().count();
        let id = cx.extract_texture(group, &options).unwrap();
        assert_eq!(cx.scene.textures.iter().count(), count + 1);
        let frame = TextureFrame {
            frame: Some(Rectangle::new(1.0, 0.0, 1.0, 2.0)),
            ..TextureFrame::default()
        };
        extract(cx, Texture::from(id).into(), &options);
        extract(cx, Texture::new(id, frame).into(), &options);
        cx.scene.textures.destroy(id);
        cx.scene.destroy(empty).unwrap();
        extract(cx, empty.into(), &options);
    });
    app.settled().await;
    let image = |rows: &[&str]| Ok(rows.iter().map(|row| (*row).to_owned()).collect::<Vec<_>>());
    let expected = [
        image(&["R.", ".G"]),
        image(&["BB", "BB", "GG", "GG"]),
        image(&["..", "..", "..", ".."]),
        image(&["."]),
        image(&["R.", ".G"]),
        image(&[".", "G"]),
        Err(RenderError::Hidden),
    ];
    let mut images = log.take();
    images.sort_by_key(|(index, _)| *index);
    let images: Vec<_> = images.into_iter().map(|(_, image)| image).collect();
    assert_eq!(images, expected);
}

on_all_backends!(
    applications_can_follow_each_other,
    curves_are_as_smooth_as_the_application_wants,
    nothing_is_drawn_before_the_start,
    pictures_can_be_extracted,
    round_pixels_is_an_option,
    the_mode_of_nodes_is_an_option,
);

async fn nothing_is_drawn_before_the_start(backends: Backends) {
    let (mut app, clock) = open(|options| options.auto_start = false, backends).await;
    let count = Rc::new(Cell::new(0));
    let frames = Rc::clone(&count);
    app.with(|cx| {
        assert!(!cx.app.ticker.is_started());
        cx.app.ticker.add_once(UpdatePriority::NORMAL, move |_, _| {
            frames.set(frames.get() + 1);
        });
    });
    clock.advance(16.0);
    app.frame().unwrap();
    assert_eq!(count.get(), 0);
    app.with(|cx| cx.app.ticker.start());
    for _ in 0..2 {
        clock.advance(16.0);
        app.frame().unwrap();
        assert_eq!(count.get(), 1);
    }
}

#[test]
fn another_ticker_can_take_over() {
    let mut stand = Stand::new();
    let log = Log::default();
    let frames = Rc::clone(&stand.frames);
    stand.app.with(|cx| {
        cx.app.ticker.add(log.entry((0, "old")));
    });
    stand.step(16.0);
    assert_eq!(log.take(), [(0, "old")]);
    let mut ticker = Ticker::new(Rc::new(stand.clock.clone()));
    for (name, priority) in [
        ("normal", UpdatePriority::NORMAL),
        ("low", UpdatePriority::LOW),
    ] {
        let (log, frames) = (log.clone(), Rc::clone(&frames));
        ticker.add_with(priority, move |cx, _| {
            // Shows whether the stage was drawn before.
            cx.app.renderer().present();
            log.add((frames.get(), name));
        });
    }
    let old = stand
        .app
        .with(|cx| std::mem::replace(&mut cx.app.ticker, ticker));
    stand.step(16.0);
    assert_eq!(log.take(), []);
    assert_eq!(frames.get(), 1);
    stand.app.with(|cx| cx.app.ticker.start());
    stand.step(16.0);
    assert_eq!(log.take(), [(1, "normal"), (2, "low")]);
    assert_eq!(frames.get(), 2);

    // A ticker that stands still is the same as none.
    stand.app.with(|cx| cx.app.ticker.stop());
    stand.step(16.0);
    assert_eq!(frames.get(), 2);
    stand.app.with(|cx| {
        cx.app.ticker = old;
        cx.app.ticker.start();
    });
    stand.step(16.0);
    assert_eq!(log.take(), [(0, "old")]);
    assert_eq!(frames.get(), 3);
}

#[test]
fn listeners_for_sizes_can_change_their_list() {
    let mut stand = Stand::new();
    let log = Log::default();
    stand.app.with(|cx| {
        let entries = log.clone();
        let last = Rc::new(Cell::new(None));
        let to_remove = Rc::clone(&last);
        cx.app.on_resize(move |cx| {
            entries.add("first");
            if let Some(last) = to_remove.take() {
                assert!(cx.app.off_resize(last));
                let entries = entries.clone();
                cx.app.on_resize(move |_| entries.add("new"));
            }
        });
        let entries = log.clone();
        last.set(Some(cx.app.on_resize(move |_| entries.add("removed"))));
        cx.resize(100.0, 100.0, 1.0);
        assert_eq!(log.take(), ["first"]);
        cx.resize(200.0, 200.0, 1.0);
        assert_eq!(log.take(), ["first", "new"]);
    });
}

/// The new ticker does not go on in the middle of the old one.
#[test]
fn a_callback_can_replace_its_ticker() {
    let mut stand = Stand::new();
    let log = Log::default();
    stand.app.with(|cx| {
        let clock = stand.clock.clone();
        let entries = log.clone();
        cx.app.ticker.add(move |cx, _| {
            entries.add("old");
            let mut ticker = Ticker::new(Rc::new(clock.clone()));
            ticker.add(entries.entry("new"));
            ticker.start();
            cx.app.ticker = ticker;
        });
        cx.app.ticker.add(log.entry("old, too"));
    });
    stand.step(16.0);
    assert_eq!(log.take(), ["old"]);
    for _ in 0..2 {
        stand.step(16.0);
        assert_eq!(log.take(), ["new"]);
    }
}

#[cfg(target_arch = "wasm32")]
mod page {
    use rpixi::app::{ResizeTo, WebApp};
    use rpixi_render::gpu::Screen;
    use wasm_bindgen::JsCast;
    use wasm_bindgen_test::wasm_bindgen_test;
    use web_sys::{HtmlCanvasElement, HtmlElement, OffscreenCanvas};

    use super::*;
    use crate::canvas::{new_canvas, next_frame, shown, window};
    use crate::events::web::{body, set_viewport};

    /// An application with the size of a `div`.
    struct Sized {
        app: WebApp,
        canvas: HtmlCanvasElement,
        div: HtmlElement,
        /// Every new size.
        sizes: Log<(f32, f32)>,
    }

    impl Drop for Sized {
        fn drop(&mut self) {
            self.app.destroy();
            self.div.remove();
        }
    }

    fn set_size(div: &HtmlElement, width: u32, height: u32) {
        let style = div.style();
        style.set_property("width", &format!("{width}px")).unwrap();
        style
            .set_property("height", &format!("{height}px"))
            .unwrap();
    }

    impl Sized {
        async fn new(change: impl FnOnce(&mut AppOptions<'_>)) -> Self {
            let document = window().document().unwrap();
            let div: HtmlElement = document.create_element("div").unwrap().unchecked_into();
            set_size(&div, 100, 200);
            body().append_child(&div).unwrap();
            let canvas = new_canvas();
            let mut options = options(Backends::GL);
            options.resize_to = Some(ResizeTo::Element(div.clone()));
            change(&mut options);
            let sizes = Log::default();
            let log = sizes.clone();
            let app = WebApp::open(canvas.clone(), options, move |cx| {
                cx.app.on_resize(move |cx| {
                    let screen = cx.app.screen();
                    log.add((screen.width, screen.height));
                });
            });
            Self {
                app: app.await.unwrap(),
                canvas,
                div,
                sizes,
            }
        }

        fn resize(&self, width: u32, height: u32) {
            set_size(&self.div, width, height);
            self.app.with(|cx| cx.fit()).unwrap();
        }

        fn queue_resize(&self, width: u32, height: u32) {
            set_size(&self.div, width, height);
            self.app.with(|cx| cx.app.queue_resize()).unwrap();
        }

        fn pixels(&self) -> (u32, u32) {
            (self.canvas.width(), self.canvas.height())
        }
    }

    #[wasm_bindgen_test]
    async fn the_size_can_follow_an_element() {
        let sized = Sized::new(|_| ()).await;
        assert_eq!(sized.pixels(), (100, 200));
        sized.app.with(|cx| {
            let resize_to = cx.app.resize_to();
            assert!(matches!(resize_to, Some(ResizeTo::Element(div)) if *div == sized.div));
            assert_eq!(cx.app.screen(), Rectangle::new(0.0, 0.0, 100.0, 200.0));
            cx.set_resize_to(None);
            cx.app.queue_resize();
        });
        set_size(&sized.div, 300, 400);
        next_frame().await;
        next_frame().await;
        assert_eq!(sized.pixels(), (100, 200));
        assert_eq!(sized.sizes.take(), []);
    }

    #[wasm_bindgen_test]
    async fn every_size_counts_at_once() {
        let sized = Sized::new(|_| ()).await;
        sized.resize(200, 400);
        sized.resize(300, 500);
        assert_eq!(sized.sizes.take(), [(200.0, 400.0), (300.0, 500.0)]);
        // The canvas gets its pixels with the next picture, so that it is never empty.
        next_frame().await;
        next_frame().await;
        assert_eq!(sized.pixels(), (300, 500));
    }

    /// The ticker does not matter for that.
    #[wasm_bindgen_test]
    async fn sizes_that_can_wait_become_one() {
        for auto_start in [false, true] {
            let sized = Sized::new(|options| options.auto_start = auto_start).await;
            sized.queue_resize(200, 400);
            sized.queue_resize(300, 500);
            assert_eq!(sized.sizes.take(), []);
            next_frame().await;
            next_frame().await;
            assert_eq!(sized.sizes.take(), [(300.0, 500.0)]);
            assert_eq!(sized.pixels(), (300, 500));
        }
    }

    #[wasm_bindgen_test]
    async fn no_new_size_comes_after_the_end() {
        let sized = Sized::new(|_| ()).await;
        sized.queue_resize(200, 400);
        sized.app.destroy();
        next_frame().await;
        next_frame().await;
        assert_eq!(sized.sizes.take(), []);
    }

    #[wasm_bindgen_test]
    async fn a_size_that_counts_at_once_replaces_those_that_wait() {
        let sized = Sized::new(|_| ()).await;
        sized.queue_resize(200, 400);
        sized.resize(300, 500);
        sized.app.destroy();
        next_frame().await;
        next_frame().await;
        assert_eq!(sized.sizes.take(), [(300.0, 500.0)]);
    }

    #[wasm_bindgen_test]
    async fn the_resolution_decides_about_the_pixels() {
        for auto_density in [false, true] {
            let sized = Sized::new(|options| {
                options.renderer.resolution = 2.0;
                options.auto_density = auto_density;
            });
            let sized = sized.await;
            assert_eq!(sized.pixels(), (200, 400));
            let size = |name| sized.canvas.style().get_property_value(name).unwrap();
            let expected = if auto_density {
                ("100px", "200px")
            } else {
                ("", "")
            };
            assert_eq!((&*size("width"), &*size("height")), expected);
            sized.resize(30, 50);
            next_frame().await;
            next_frame().await;
            assert_eq!(sized.pixels(), (60, 100));
            let expected = if auto_density {
                ("30px", "50px")
            } else {
                ("", "")
            };
            assert_eq!((&*size("width"), &*size("height")), expected);
        }
    }

    /// The browser tells of the new size.
    #[wasm_bindgen_test]
    async fn the_size_can_follow_the_window() {
        set_viewport(1000, 800, 1.0).await;
        let sized = Sized::new(|options| options.resize_to = Some(ResizeTo::Window)).await;
        assert_eq!(sized.pixels(), (1000, 800));
        let stage = sized.app.with(|cx| cx.app.stage()).unwrap();
        sized
            .app
            .with(|cx| square(cx.scene, stage, 2, [255, 0, 0, 255]));
        set_viewport(500, 400, 1.0).await;
        let mut sizes = sized.sizes.take();
        while sizes.is_empty() {
            next_frame().await;
            sizes = sized.sizes.take();
        }
        assert_eq!(sizes, [(500.0, 400.0)]);
        assert_eq!(sized.pixels(), (500, 400));
        sized.app.destroy();
        set_viewport(1000, 800, 1.0).await;
        next_frame().await;
        assert_eq!(sized.sizes.take(), []);
    }

    #[wasm_bindgen_test]
    async fn frames_only_come_after_the_start() {
        let count = Rc::new(Cell::new(0));
        let frames = Rc::clone(&count);
        let mut options = options(Backends::GL);
        options.auto_start = false;
        let app = WebApp::open(new_canvas(), options, move |cx| {
            cx.app.ticker.add(move |_, _| frames.set(frames.get() + 1));
        });
        let app = app.await.unwrap();
        for _ in 0..3 {
            next_frame().await;
        }
        assert_eq!(count.get(), 0);
        app.with(|cx| cx.app.ticker.start());
        for _ in 0..3 {
            next_frame().await;
        }
        assert!(count.get() > 0);
        app.with(|cx| cx.app.ticker.stop());
        let before = count.get();
        for _ in 0..3 {
            next_frame().await;
        }
        assert_eq!(count.get(), before);
        app.destroy();
    }

    #[wasm_bindgen_test]
    async fn the_canvas_stays_unless_told_otherwise() {
        for removes_canvas in [false, true] {
            let canvas = new_canvas();
            body().append_child(&canvas).unwrap();
            let app = WebApp::open(canvas.clone(), options(Backends::GL), |_| ());
            let app = app.await.unwrap();
            app.with(|cx| assert_eq!(cx.app.canvas(), Some(&canvas)));
            assert!(canvas.is_connected());
            if removes_canvas {
                app.destroy_with_canvas();
            } else {
                app.destroy();
            }
            assert!(app.with(|_| ()).is_none());
            assert_eq!(canvas.is_connected(), !removes_canvas);
            canvas.remove();
        }
    }

    async fn a_canvas_can_be_used_again(backends: Backends) {
        let canvas = new_canvas();
        for color in [[255, 0, 0, 255], [0, 255, 0, 255]] {
            let mut options = options(backends);
            options.auto_start = false;
            let app = WebApp::open(canvas.clone(), options, |cx| {
                square(cx.scene, cx.app.stage(), 4, color);
            });
            let app = app.await.unwrap();
            app.with(|cx| cx.render_stage().unwrap()).unwrap();
            let expected = if color[0] == 255 { "RRRR" } else { "GGGG" };
            assert_eq!(shown(&canvas), [expected; 2]);
            app.destroy();
        }
    }

    async fn an_offscreen_canvas_is_enough(backends: Backends) {
        let canvas = OffscreenCanvas::new(1, 1).unwrap();
        let mut options = options(backends);
        options.renderer.width = 1.0;
        options.renderer.height = 1.0;
        let count = Rc::new(Cell::new(0));
        let frames = Rc::clone(&count);
        let app = WebApp::open(Screen::from(canvas.clone()), options, move |cx| {
            cx.app.ticker.add(move |_, _| frames.set(frames.get() + 1));
        });
        let app = app.await.unwrap();
        assert!(app.with(|cx| cx.app.canvas().is_none()).unwrap());
        while count.get() < 2 {
            next_frame().await;
        }
        assert_eq!((canvas.width(), canvas.height()), (1, 1));
        app.destroy();
    }

    on_all_backends!(a_canvas_can_be_used_again, an_offscreen_canvas_is_enough);
}

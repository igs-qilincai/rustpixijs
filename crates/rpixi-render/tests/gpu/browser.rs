//! Canvases: what they show, and who may use their WebGL2 context.

use std::task::{Context, Waker};

use js_sys::{Function, Object, Promise, Reflect};
use rpixi_core::interface::testing::FrameBuilder;
use rpixi_core::interface::{
    Backend, BlendMode, CapturedImage, ElementDesc, Filter, FilterProgram, Mask, Payload, PipeId,
    RenderError, RenderOptions, Renderer, TextureDescriptor,
};
use rpixi_core::math::Matrix;
use rpixi_render::filter::AlphaFilter;
use rpixi_render::gpu::Screen;
use rpixi_render::wgpu::{self, Backends};
use rpixi_render::{RendererOptions, WgpuRenderer};
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;
use wasm_bindgen_test::wasm_bindgen_test;
use web_sys::{
    CanvasRenderingContext2d, HtmlCanvasElement, OffscreenCanvas, WebGl2RenderingContext,
    WebglLoseContext,
};

use crate::harness::*;
use crate::meshes;
use crate::random::Drawing;
use crate::shaders::Show;
use crate::world::World;

pub async fn sleep(ms: i32) {
    let global = js_sys::global();
    let set_timeout: Function = Reflect::get(&global, &"setTimeout".into())
        .unwrap()
        .unchecked_into();
    let elapsed = Promise::new(&mut |resolve, _| {
        set_timeout.call2(&global, &resolve, &ms.into()).unwrap();
    });
    JsFuture::from(elapsed).await.unwrap();
}

pub fn lose_context_extension(canvas: &OffscreenCanvas) -> WebglLoseContext {
    let context: WebGl2RenderingContext = canvas
        .get_context("webgl2")
        .unwrap()
        .unwrap()
        .unchecked_into();
    let extension = context.get_extension("WEBGL_lose_context");
    extension.unwrap().unwrap().unchecked_into()
}

fn new_canvas() -> HtmlCanvasElement {
    let document = web_sys::window().unwrap().document().unwrap();
    document.create_element("canvas").unwrap().unchecked_into()
}

/// What the page shows. Only complete in the task that presented it.
fn shown(canvas: &HtmlCanvasElement) -> CapturedImage {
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
    CapturedImage {
        width,
        height,
        pixels: data.unwrap().data().0,
    }
}

async fn on_canvas(
    backend: Backends,
    canvas: &HtmlCanvasElement,
    change: impl FnOnce(&mut RendererOptions<'_>),
) -> Stage {
    let mut options = RendererOptions {
        screen: Some(Screen::Canvas(canvas.clone())),
        width: 4.0,
        height: 2.0,
        ..options(backend)
    };
    change(&mut options);
    Stage::with(options).await
}

fn draw_screen(stage: &mut Stage, clear: Option<[f32; 4]>, x: f32) -> Result<(), RenderError> {
    let options = RenderOptions {
        clear,
        transform: Some(Matrix::new(1.0, 0.0, 0.0, 1.0, x, 0.0)),
        ..RenderOptions::default()
    };
    stage.renderer.render(&mut stage.builder.frame(), &options)
}

fn red_dot(stage: &mut Stage) {
    let node = stage.builder.node();
    let red = colored(0, [0.0, 0.0, 1.0, 1.0], [1.0, 0.0, 0.0, 1.0]);
    stage.write(|writer| draw(writer, node, &[red]));
}

async fn the_canvas_shows_what_was_drawn(backend: Backends) {
    for (antialias, depth) in [(false, false), (true, false), (false, true)] {
        let canvas = new_canvas();
        let mut stage = on_canvas(backend, &canvas, |options| {
            options.antialias = antialias;
            options.depth = depth;
        })
        .await;
        red_dot(&mut stage);
        draw_screen(&mut stage, Some([0.0, 0.0, 1.0, 0.5]), 1.0).unwrap();
        assert_eq!(rows(&shown(&canvas)), ["bRbb", "bbbb"]);
        // The next image starts empty.
        draw_screen(&mut stage, None, 2.0).unwrap();
        assert_eq!(rows(&shown(&canvas)), ["..R.", "...."]);

        stage.renderer.resize(1.5, 1.0, 2.0);
        assert_eq!(stage.renderer.size(), (3, 2));
        draw_screen(&mut stage, Some([0.0; 4]), 0.0).unwrap();
        assert_eq!((canvas.width(), canvas.height()), (3, 2));
        assert_eq!(rows(&shown(&canvas)), ["R..", "..."]);
        // There is nothing to draw into, which is no error.
        stage.renderer.resize(0.0, 1.0, 1.0);
        draw_screen(&mut stage, None, 0.0).unwrap();
        stage.renderer.resize(2.0, 1.0, 1.0);
        draw_screen(&mut stage, None, 0.0).unwrap();
        assert_eq!(rows(&shown(&canvas)), ["R."]);
    }
}

async fn several_calls_can_share_an_image(backend: Backends) {
    for antialias in [false, true] {
        let canvas = new_canvas();
        let mut stage = on_canvas(backend, &canvas, |options| {
            options.antialias = antialias;
            options.auto_present = false;
        })
        .await;
        red_dot(&mut stage);
        for _ in 0..2 {
            draw_screen(&mut stage, Some([0.0, 1.0, 0.0, 1.0]), 0.0).unwrap();
            draw_screen(&mut stage, None, 2.0).unwrap();
            stage.renderer.present();
            assert_eq!(rows(&shown(&canvas)), ["RGRG", "GGGG"]);
        }
    }
}

/// Canvases with WebGL2 cannot be read, so they need a copy.
async fn blend_modes_see_the_canvas(backend: Backends) {
    for (antialias, auto_present) in [(false, true), (true, true), (false, false), (true, false)] {
        let canvas = new_canvas();
        let mut stage = on_canvas(backend, &canvas, |options| {
            options.antialias = antialias;
            options.auto_present = auto_present;
        })
        .await;
        let green = Some([0.0, 1.0, 0.0, 1.0]);
        let node = stage.builder.node();
        let yellow = ElementDesc {
            blend: BlendMode::Difference,
            ..colored(0, [0.0, 0.0, 2.0, 1.0], [1.0, 1.0, 0.0, 1.0])
        };
        for size in [4, 4, 5] {
            stage.renderer.resize(size as f32, 2.0, 1.0);
            stage.write(|writer| draw(writer, node, &[yellow]));
            draw_screen(&mut stage, green, 1.0).unwrap();
            let mut expected = "GRRGG";
            if !auto_present {
                draw_screen(&mut stage, None, 2.0).unwrap();
                expected = "GRGRG";
                stage.renderer.present();
            }
            assert_eq!(rows(&shown(&canvas)), [&expected[..size], &"GGGGG"[..size]]);
            // Nothing has to be read now.
            red_dot(&mut stage);
            draw_screen(&mut stage, green, 1.0).unwrap();
            stage.renderer.present();
            assert_eq!(rows(&shown(&canvas))[0], "GRGGG"[..size]);
        }
    }
}

/// Only the first image is drawn before it is known that it has to be read.
#[wasm_bindgen_test]
async fn canvases_can_be_read_after_the_first_image() {
    let canvas = new_canvas();
    let mut stage = on_canvas(Backends::GL, &canvas, |options| {
        options.auto_present = false
    })
    .await;
    let node = stage.builder.node();
    let yellow = ElementDesc {
        blend: BlendMode::Difference,
        ..colored(0, [0.0, 0.0, 2.0, 1.0], [1.0, 1.0, 0.0, 1.0])
    };
    // At first, the yellow dot is blended with nothing.
    for expected in ["R??G", "RRRG", "RRRG"] {
        red_dot(&mut stage);
        draw_screen(&mut stage, Some([0.0, 1.0, 0.0, 1.0]), 0.0).unwrap();
        stage.write(|writer| draw(writer, node, &[yellow]));
        draw_screen(&mut stage, None, 1.0).unwrap();
        stage.renderer.present();
        assert_eq!(rows(&shown(&canvas))[0], expected);
    }
}

/// Only the canvas itself is shown in full.
async fn other_calls_do_not_crop_the_canvas(backend: Backends) {
    for antialias in [false, true] {
        let canvas = new_canvas();
        let mut stage = on_canvas(backend, &canvas, |options| {
            options.antialias = antialias;
            options.auto_present = false;
        })
        .await;
        red_dot(&mut stage);
        let library = &mut stage.builder.textures;
        let small = library.create_target(TextureDescriptor::new(2, 1)).unwrap();
        for _ in 0..2 {
            draw_screen(&mut stage, Some([0.0, 0.0, 1.0, 1.0]), 0.0).unwrap();
            stage.render_to(small, Some([0.0; 4]), None).unwrap();
            stage.renderer.present();
            assert_eq!(rows(&shown(&canvas)), ["RBBB", "BBBB"]);
            assert_eq!(rows(&stage.read(small).await), ["R."]);
        }
    }
}

/// The scissor of the last mask only limits what is drawn with it. Filters may begin the last pass themselves.
async fn masks_do_not_crop_the_canvas(backend: Backends) {
    const OWN_PASS: PipeId = PipeId("own pass");
    let own_pass = FilterProgram::Pipe {
        pipe: OWN_PASS,
        parameters: Payload::new(0.0_f32),
    };
    let filters = [
        None,
        Some(AlphaFilter::new(1.0).filter()),
        Some(Filter::new(own_pass)),
    ];
    for antialias in [false, true] {
        for (filter, auto_present) in filters.iter().flat_map(|f| [(f, false), (f, true)]) {
            let canvas = new_canvas();
            let mut world = World::with(RendererOptions {
                screen: Some(Screen::Canvas(canvas.clone())),
                width: 4.0,
                height: 2.0,
                antialias,
                auto_present,
                ..options(backend)
            })
            .await;
            let extensions = world.renderer.extensions();
            extensions.add_filter(OWN_PASS, Show::new("texel"));
            let root = world.root;
            world.rect(root, [0.0, 0.0, 4.0, 2.0], 0x0000ff);
            let square = world.rect(root, [0.0, 0.0, 4.0, 2.0], 0xff0000);
            world.filter(square, filter.clone());
            let shape = world.rect(root, [1.0, 0.0, 1.0, 1.0], 0xffffff);
            world
                .scene
                .set_mask(square, Some(Mask::new(shape)))
                .unwrap();
            for _ in 0..2 {
                let (renderer, mut frame) = world.parts();
                renderer
                    .render(&mut frame, &RenderOptions::default())
                    .unwrap();
                renderer.present();
                let message = format!("{filter:?}, {antialias}, {auto_present}");
                assert_eq!(rows(&shown(&canvas)), ["BRBB", "BBBB"], "{message}");
            }
        }
    }
}

/// An application can change the canvas before the renderer does, which empties it. The batches are recorded by then.
async fn the_size_of_a_canvas_can_change_outside(backend: Backends) {
    for antialias in [false, true] {
        let canvas = new_canvas();
        let mut stage = on_canvas(backend, &canvas, |options| options.antialias = antialias).await;
        let node = stage.builder.node();
        let colors = [[1.0, 0.0, 0.0, 1.0], [0.0, 0.0, 1.0, 1.0]];
        // Each has another blend mode than the one before, and so a draw call.
        let dots = (0..12).map(|x: usize| ElementDesc {
            blend: [BlendMode::Add, BlendMode::Normal][x % 2],
            ..colored(x as u64, [x as f32, 0.0, 1.0, 1.0], colors[x % 2])
        });
        let dots: Vec<_> = dots.collect();
        stage.write(|writer| draw(writer, node, &dots));
        let library = &mut stage.builder.textures;
        let small = library.create_target(TextureDescriptor::new(2, 1)).unwrap();
        for (width, height) in [(4, 2), (12, 3), (5, 1), (12, 1), (4, 2)] {
            stage.renderer.resize(width as f32, height as f32, 1.0);
            canvas.set_width(width);
            canvas.set_height(height);
            let mut expected = vec![".".repeat(width as usize); height as usize];
            assert_eq!(rows(&shown(&canvas)), expected);
            expected[0] = "RB".repeat(6)[..width as usize].to_owned();
            for _ in 0..3 {
                draw_screen(&mut stage, None, 0.0).unwrap();
                assert_eq!(rows(&shown(&canvas)), expected, "{width} x {height}");
                // Another viewport in between.
                stage.render_to(small, Some([0.0; 4]), None).unwrap();
            }
            assert_eq!(rows(&stage.read(small).await), ["RB"]);
        }
    }
}

/// A canvas in which another renderer already drew.
async fn a_canvas_can_be_used_again(backend: Backends) {
    let canvas = new_canvas();
    for _ in 0..3 {
        let mut stage = on_canvas(backend, &canvas, |_| {}).await;
        red_dot(&mut stage);
        draw_screen(&mut stage, None, 1.0).unwrap();
        assert_eq!(rows(&shown(&canvas)), [".R..", "...."]);
        stage.renderer.destroy();
        assert_eq!(
            draw_screen(&mut stage, None, 1.0),
            Err(RenderError::Destroyed)
        );
    }
}

/// Ported from PixiJS v8.24.0 src/rendering/renderers/shared/view/__tests__/ViewSystem.test.ts.
async fn the_canvas_has_the_format_asked_for(backend: Backends) {
    let mut stage = on_canvas(backend, &new_canvas(), |_| {}).await;
    draw_screen(&mut stage, None, 0.0).unwrap();
    let preferred = stage.renderer.screen_format().unwrap();
    let formats = [
        wgpu::TextureFormat::Rgba8Unorm,
        wgpu::TextureFormat::Bgra8Unorm,
    ];
    assert!(formats.contains(&preferred));
    let is_webgpu = stage.renderer.info().backend == Backend::WebGpu;
    let mut possible = vec![preferred];
    if is_webgpu {
        let get = |from: &JsValue, name: &str| Reflect::get(from, &name.into()).unwrap();
        let gpu = get(&get(&js_sys::global(), "navigator"), "gpu");
        let ask: Function = get(&gpu, "getPreferredCanvasFormat").unchecked_into();
        let name = ask.call0(&gpu).unwrap().as_string();
        assert_eq!(name, Some(format!("{preferred:?}").to_lowercase()));
        possible.extend(formats);
        possible.push(wgpu::TextureFormat::Rgba16Float);
    }
    for format in possible {
        let canvas = new_canvas();
        let mut stage = on_canvas(backend, &canvas, |options| options.format = Some(format)).await;
        red_dot(&mut stage);
        draw_screen(&mut stage, None, 1.0).unwrap();
        assert_eq!(stage.renderer.screen_format(), Some(format));
        assert_eq!(rows(&shown(&canvas)), [".R..", "...."], "{format:?}");
    }
    let refused = WgpuRenderer::new(RendererOptions {
        screen: Some(Screen::Canvas(new_canvas())),
        format: Some(wgpu::TextureFormat::Rgba32Float),
        ..options(backend)
    });
    let error = refused.await.err().unwrap().to_string();
    assert!(error.contains("Rgba32Float"), "{error}");
}

/// Two canvases for one device, which WebGL2 cannot do.
#[wasm_bindgen_test]
async fn canvases_can_share_a_device() {
    let canvases = [new_canvas(), new_canvas()];
    let mut first = on_canvas(Backends::BROWSER_WEBGPU, &canvases[0], |_| {}).await;
    let mut second = Stage::with(RendererOptions {
        screen: Some(Screen::Canvas(canvases[1].clone())),
        width: 4.0,
        height: 2.0,
        share: Some(first.renderer.gpu()),
        ..RendererOptions::default()
    })
    .await;
    red_dot(&mut first);
    red_dot(&mut second);
    draw_screen(&mut first, None, 1.0).unwrap();
    draw_screen(&mut second, None, 2.0).unwrap();
    assert_eq!(rows(&shown(&canvases[0])), [".R..", "...."]);
    assert_eq!(rows(&shown(&canvases[1])), ["..R.", "...."]);
    first.renderer.destroy();
    draw_screen(&mut second, None, 0.0).unwrap();
    assert_eq!(rows(&shown(&canvases[1])), ["R...", "...."]);

    let mut webgl = on_canvas(Backends::GL, &new_canvas(), |_| {}).await;
    let refused = WgpuRenderer::new(RendererOptions {
        screen: Some(Screen::Canvas(new_canvas())),
        share: Some(webgl.renderer.gpu()),
        ..RendererOptions::default()
    });
    let error = refused.await.err().unwrap().to_string();
    assert!(error.contains("second canvas"), "{error}");
    red_dot(&mut webgl);
    draw_screen(&mut webgl, None, 0.0).unwrap();
}

on_all_backends!(
    the_canvas_has_the_format_asked_for,
    the_canvas_shows_what_was_drawn,
    several_calls_can_share_an_image,
    blend_modes_see_the_canvas,
    other_calls_do_not_crop_the_canvas,
    masks_do_not_crop_the_canvas,
    the_size_of_a_canvas_can_change_outside,
    a_canvas_can_be_used_again,
);

fn offscreen(canvas: &OffscreenCanvas) -> RendererOptions<'static> {
    RendererOptions {
        screen: Some(Screen::OffscreenCanvas(canvas.clone())),
        width: 4.0,
        height: 4.0,
        ..options(Backends::GL)
    }
}

#[wasm_bindgen_test]
async fn a_lost_context_cannot_be_opened_until_it_is_restored() {
    let canvas = OffscreenCanvas::new(4, 4).unwrap();
    let mut stage = Stage::with(offscreen(&canvas)).await;
    red_dot(&mut stage);
    let extension = lose_context_extension(&canvas);
    extension.lose_context();
    assert!(stage.renderer.lost().is_some());

    let error = WgpuRenderer::new(offscreen(&canvas)).await.err().unwrap();
    assert!(error.to_string().contains("not restored"), "{error}");
    let screen = Screen::OffscreenCanvas(canvas.clone());
    let error = stage.renderer.reopen(Some(screen.clone())).await;
    let error = error.unwrap_err();
    assert!(error.to_string().contains("not restored"), "{error}");
    // Restoring is only possible because the event was handled.
    sleep(20).await;
    extension.restore_context();
    sleep(20).await;
    stage.renderer.reopen(Some(screen)).await.unwrap();
    draw_screen(&mut stage, None, 0.0).unwrap();
    assert_eq!(rows(&stage.capture(2, 1).await), ["R."]);
}

/// Only the browser restores a context that it took away, and it can take it away again at once.
#[wasm_bindgen_test]
async fn a_context_can_be_lost_again_before_anyone_uses_it() {
    let canvas = OffscreenCanvas::new(4, 4).unwrap();
    let screen = || Some(Screen::OffscreenCanvas(canvas.clone()));
    let mut stage = Stage::with(offscreen(&canvas)).await;
    red_dot(&mut stage);
    // The renderer restores the context here, but not later.
    stage.renderer.destroy();
    stage.renderer.reopen(screen()).await.unwrap();
    let context = canvas.get_context("webgl2").unwrap().unwrap();
    let context: WebGl2RenderingContext = context.unchecked_into();
    let extension = lose_context_extension(&canvas);
    extension.lose_context();
    sleep(20).await;
    let mut opening = Box::pin(stage.renderer.start_reopening().open(screen()));
    for _ in 0..3 {
        let waiting = opening
            .as_mut()
            .poll(&mut Context::from_waker(Waker::noop()));
        assert!(waiting.is_pending());
        sleep(20).await;
        assert!(context.is_context_lost());
        extension.restore_context();
        sleep(20).await;
        extension.lose_context();
        sleep(20).await;
    }
    extension.restore_context();
    sleep(20).await;
    assert!(!context.is_context_lost());
    stage
        .renderer
        .finish_reopening(opening.await.unwrap())
        .unwrap();
    draw_screen(&mut stage, None, 0.0).unwrap();
    assert_eq!(rows(&stage.capture(2, 1).await), ["R."]);
}

/// It is a setting of the context, which starts from scratch.
#[wasm_bindgen_test]
async fn flat_values_are_the_same_in_a_restored_context() {
    let canvas = OffscreenCanvas::new(4, 4).unwrap();
    let screen = || Some(Screen::OffscreenCanvas(canvas.clone()));
    let mut stage = meshes::stage_with(offscreen(&canvas)).await;
    meshes::show(&mut stage, Matrix::IDENTITY, vec![meshes::first_corner()]);
    assert_eq!(rows(&stage.capture(2, 2).await), ["KK"; 2]);

    let extension = lose_context_extension(&canvas);
    extension.lose_context();
    sleep(20).await;
    extension.restore_context();
    sleep(20).await;
    stage.renderer.reopen(screen()).await.unwrap();
    assert_eq!(rows(&stage.capture(2, 2).await), ["KK"; 2]);
    // The renderer restores a context that it gave up itself.
    stage.renderer.destroy();
    stage.renderer.reopen(screen()).await.unwrap();
    assert_eq!(rows(&stage.capture(2, 2).await), ["KK"; 2]);
}

/// All corners of an element have the same slot, so batches do not care where it comes from.
#[wasm_bindgen_test]
async fn batches_do_not_need_the_first_corner() {
    let canvas = OffscreenCanvas::new(4, 4).unwrap();
    let context = canvas.get_context("webgl2").unwrap().unwrap();
    let without = Function::new_with_args(
        "name",
        "return name === 'WEBGL_provoking_vertex'
            ? null
            : WebGL2RenderingContext.prototype.getExtension.call(this, name);",
    );
    Reflect::set(&context, &"getExtension".into(), &without).unwrap();
    let mut stage = meshes::stage_with(offscreen(&canvas)).await;
    meshes::show(&mut stage, Matrix::IDENTITY, vec![meshes::first_corner()]);
    assert_ne!(rows(&stage.capture(2, 2).await), ["KK"; 2]);

    let colors = [RED, GREEN, BLUE, WHITE];
    for count in [2, 3, 5, 16] {
        let library = &mut stage.builder.textures;
        let elements: Vec<_> = (0..count)
            .map(|index| {
                let id = texture(library, 1, &[colors[index % 4]]);
                sprite(index as u64, [index as f32, 0.0, 1.0, 2.0], id)
            })
            .collect();
        let node = stage.builder.node();
        stage.write(|writer| draw(writer, node, &elements));
        let shown = rows(&stage.capture(count as u32, 2).await);
        let expected = "RGBW".repeat(4)[..count].to_owned();
        assert_eq!(shown, [expected.clone(), expected]);
        assert_eq!(stage.renderer.stats().draw_calls, 1);
    }
}

/// Even if the context works again by then, everything in it is gone.
#[wasm_bindgen_test]
async fn a_restored_context_does_not_revive_the_renderer() {
    let canvas = OffscreenCanvas::new(4, 4).unwrap();
    let mut stage = Stage::with(offscreen(&canvas)).await;
    red_dot(&mut stage);
    let extension = lose_context_extension(&canvas);
    extension.lose_context();
    sleep(20).await;
    extension.restore_context();
    sleep(20).await;
    let error = draw_screen(&mut stage, None, 0.0).unwrap_err();
    assert!(matches!(error, RenderError::Lost(_)), "{error}");
    // But the canvas is free, and stays with whoever took it.
    let mut other = Stage::with(offscreen(&canvas)).await;
    drop(stage);
    red_dot(&mut other);
    draw_screen(&mut other, None, 0.0).unwrap();
    assert_eq!(rows(&other.capture(2, 1).await), ["R."]);
}

#[wasm_bindgen_test]
async fn a_canvas_has_one_renderer() {
    let canvas = OffscreenCanvas::new(4, 4).unwrap();
    let mut first = Stage::with(offscreen(&canvas)).await;
    let error = WgpuRenderer::new(offscreen(&canvas)).await.err().unwrap();
    assert!(error.to_string().contains("another renderer"), "{error}");
    red_dot(&mut first);
    draw_screen(&mut first, None, 0.0).unwrap();
}

/// The browser only has a few contexts and takes the oldest one away if there are too many.
#[wasm_bindgen_test]
async fn destroyed_renderers_give_their_context_back() {
    let mut kept = Stage::new(Backends::GL).await;
    for _ in 0..40 {
        WgpuRenderer::new(options(Backends::GL))
            .await
            .unwrap()
            .destroy();
    }
    sleep(20).await;
    assert_eq!(kept.renderer.lost(), None);
    red_dot(&mut kept);
    assert_eq!(rows(&kept.capture(2, 1).await), ["R."]);
}

/// Opens a renderer as in a browser that has no WebGPU.
async fn without_webgpu(options: RendererOptions<'_>) -> WgpuRenderer {
    let navigator = Reflect::get(&js_sys::global(), &"navigator".into()).unwrap();
    let hidden = Object::new();
    Reflect::set(&hidden, &"value".into(), &wasm_bindgen::JsValue::UNDEFINED).unwrap();
    Reflect::set(&hidden, &"configurable".into(), &true.into()).unwrap();
    let navigator: Object = navigator.unchecked_into();
    Object::define_property(&navigator, &"gpu".into(), &hidden);
    let opened = WgpuRenderer::new(options).await;
    Reflect::delete_property(&navigator, &"gpu".into()).unwrap();
    opened.unwrap()
}

/// The type of the first context of a canvas is final, so the order of the attempts matters.
#[wasm_bindgen_test]
async fn webgl2_takes_over_if_webgpu_does_not_work() {
    let renderer = without_webgpu(RendererOptions {
        screen: Some(Screen::Canvas(new_canvas())),
        ..RendererOptions::default()
    })
    .await;
    assert_eq!(renderer.info().backend, Backend::WebGl2);
    assert_eq!(renderer.info().skipped.len(), 1);
    let default = WgpuRenderer::new(RendererOptions::default()).await.unwrap();
    assert_eq!(default.info().backend, Backend::WebGpu);
    assert!(default.info().skipped.is_empty());
}

/// The canvas cannot change to WebGPU, even if that works by now.
#[wasm_bindgen_test]
async fn the_backend_stays_after_a_loss() {
    let canvas = OffscreenCanvas::new(4, 4).unwrap();
    let screen = || Some(Screen::OffscreenCanvas(canvas.clone()));
    let renderer = without_webgpu(RendererOptions {
        screen: screen(),
        width: 4.0,
        height: 4.0,
        ..RendererOptions::default()
    })
    .await;
    let mut stage = Stage {
        builder: FrameBuilder::new(),
        renderer,
    };
    red_dot(&mut stage);
    let extension = lose_context_extension(&canvas);
    extension.lose_context();
    sleep(20).await;
    extension.restore_context();
    let device = stage.renderer.start_reopening().open(screen()).await;
    stage.renderer.finish_reopening(device.unwrap()).unwrap();
    assert_eq!(stage.renderer.info().backend, Backend::WebGl2);
    assert_eq!(stage.renderer.info().skipped.len(), 1);
    draw_screen(&mut stage, None, 0.0).unwrap();
    assert_eq!(rows(&stage.capture(2, 1).await), ["R."]);
}

/// Textures are drawn upside down in WebGL2, so a copy into a canvas would show it.
#[wasm_bindgen_test]
async fn an_offscreen_canvas_is_a_screen() {
    let canvas = OffscreenCanvas::new(4, 4).unwrap();
    let mut stage = Stage::with(offscreen(&canvas)).await;
    let id = stage
        .builder
        .textures
        .create_target(TextureDescriptor::new(4, 4))
        .unwrap();
    red_dot(&mut stage);
    draw_screen(&mut stage, None, 0.0).unwrap();
    stage.render_to(id, None, None).unwrap();
    assert_eq!(rows(&stage.read(id).await)[0], "R...");
}

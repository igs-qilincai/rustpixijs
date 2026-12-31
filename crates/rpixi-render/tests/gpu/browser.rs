//! Canvases: what they show, and who may use their WebGL2 context.

use js_sys::{Function, Object, Promise, Reflect};
use rpixi_core::interface::{
    Backend, CapturedImage, RenderError, RenderOptions, Renderer, TextureDescriptor,
};
use rpixi_core::math::Matrix;
use rpixi_render::gpu::Screen;
use rpixi_render::wgpu::Backends;
use rpixi_render::{RendererOptions, WgpuRenderer};
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::JsFuture;
use wasm_bindgen_test::wasm_bindgen_test;
use web_sys::{
    CanvasRenderingContext2d, HtmlCanvasElement, OffscreenCanvas, WebGl2RenderingContext,
    WebglLoseContext,
};

use crate::harness::*;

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
    for antialias in [false, true] {
        let canvas = new_canvas();
        let mut stage = on_canvas(backend, &canvas, |options| options.antialias = antialias).await;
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

on_all_backends!(
    the_canvas_shows_what_was_drawn,
    several_calls_can_share_an_image,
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

/// The type of the first context of a canvas is final, so the order of the attempts matters.
#[wasm_bindgen_test]
async fn webgl2_takes_over_if_webgpu_does_not_work() {
    let navigator = Reflect::get(&js_sys::global(), &"navigator".into()).unwrap();
    let hidden = Object::new();
    Reflect::set(&hidden, &"value".into(), &wasm_bindgen::JsValue::UNDEFINED).unwrap();
    Reflect::set(&hidden, &"configurable".into(), &true.into()).unwrap();
    let navigator: Object = navigator.unchecked_into();
    Object::define_property(&navigator, &"gpu".into(), &hidden);
    let canvas = new_canvas();
    let opened = WgpuRenderer::new(RendererOptions {
        screen: Some(Screen::Canvas(canvas)),
        ..RendererOptions::default()
    })
    .await;
    Reflect::delete_property(&navigator, &"gpu".into()).unwrap();
    let renderer = opened.unwrap();
    assert_eq!(renderer.info().backend, Backend::WebGl2);
    assert_eq!(renderer.info().skipped.len(), 1);
    let default = WgpuRenderer::new(RendererOptions::default()).await.unwrap();
    assert_eq!(default.info().backend, Backend::WebGpu);
    assert!(default.info().skipped.is_empty());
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

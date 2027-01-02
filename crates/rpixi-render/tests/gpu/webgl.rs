//! The calls that reach WebGL2.
//!
//! All tests of this crate can also run in two other ways. With `RPIXI_WEBGL_CALLS=check` at compile time, every draw
//! call and every upload compares the state of the context with what was asked for. With `RPIXI_WEBGL_CALLS=all` the
//! filter is off.

use std::sync::Once;

use js_sys::{Function, Object, Reflect};
use rpixi_core::interface::{BlendMode, ElementDesc, Renderer};
use rpixi_render::filter::AlphaFilter;
use rpixi_render::gpu::Screen;
use rpixi_render::wgpu::Backends;
use rpixi_render::{RendererOptions, WgpuRenderer};
use wasm_bindgen::prelude::wasm_bindgen;
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_test::wasm_bindgen_test;
use web_sys::{OffscreenCanvas, WebGl2RenderingContext};

use crate::browser::{lose_context_extension, sleep};
use crate::harness::*;
use crate::world::World;

#[wasm_bindgen(module = "/src/gpu/webgl_filter.js")]
extern "C" {
    #[wasm_bindgen(thread_local_v2, js_name = install)]
    static INSTALL: Function;
    #[wasm_bindgen(thread_local_v2, js_name = uninstall)]
    static UNINSTALL: Function;
    #[wasm_bindgen(thread_local_v2, js_name = beginSubmission)]
    static BEGIN_SUBMISSION: Function;
    #[wasm_bindgen(thread_local_v2, js_name = endSubmission)]
    static END_SUBMISSION: Function;
}

#[wasm_bindgen(module = "/tests/gpu/webgl.js")]
extern "C" {
    #[wasm_bindgen(js_name = checkAll)]
    fn check_all();
    fn check(context: &WebGl2RenderingContext);
    fn count(context: &WebGl2RenderingContext) -> Object;
    #[wasm_bindgen(catch, js_name = checkProgramAfterFilter)]
    fn check_program_after_filter(install: &Function, change: &Function) -> Result<(), JsValue>;
    #[wasm_bindgen(catch, js_name = checkProgramLeftAlone)]
    fn check_program_left_alone(install: &Function, uninstall: &Function) -> Result<(), JsValue>;
    #[wasm_bindgen(catch, js_name = compareRandomCalls)]
    fn compare_random_calls(
        filter: &Object,
        seed: u32,
        steps: u32,
        on_framebuffers: bool,
    ) -> Result<Vec<f64>, JsValue>;
}

/// Prepares the way the tests were asked to run in. Returns whether to filter.
pub fn filter() -> bool {
    static CHECK: Once = Once::new();
    match option_env!("RPIXI_WEBGL_CALLS") {
        None => true,
        Some("check") => {
            CHECK.call_once(check_all);
            true
        }
        Some("all") => false,
        Some(other) => panic!("RPIXI_WEBGL_CALLS cannot be {other}"),
    }
}

fn context(canvas: &OffscreenCanvas) -> WebGl2RenderingContext {
    let attributes = Object::new();
    Reflect::set(&attributes, &"antialias".into(), &false.into()).unwrap();
    let context = canvas.get_context_with_context_options("webgl2", &attributes);
    context.unwrap().unwrap().unchecked_into()
}

fn number(counts: &Object, name: &str) -> f64 {
    let value = Reflect::get(counts, &name.into()).unwrap();
    value.as_f64().unwrap()
}

fn on(canvas: &OffscreenCanvas, filter: bool) -> RendererOptions<'static> {
    let mut options = RendererOptions {
        screen: Some(Screen::OffscreenCanvas(canvas.clone())),
        width: 4.0,
        height: 4.0,
        ..options(Backends::GL)
    };
    options.gpu.filter_webgl_calls = filter;
    options
}

#[wasm_bindgen_test]
fn uninstalling_restores_the_requested_program() {
    INSTALL
        .with(|install| UNINSTALL.with(|uninstall| check_program_after_filter(install, uninstall)))
        .unwrap();
}

#[wasm_bindgen_test]
fn reinstalling_restores_the_requested_program() {
    INSTALL
        .with(|install| check_program_after_filter(install, install))
        .unwrap();
}

#[wasm_bindgen_test]
fn uninstalling_skips_switched_deleted_and_lost_programs() {
    INSTALL
        .with(|install| UNINSTALL.with(|uninstall| check_program_left_alone(install, uninstall)))
        .unwrap();
}

#[wasm_bindgen_test]
fn random_calls_have_the_same_effect() {
    let filter = Object::new();
    for (name, function) in [
        ("install", &INSTALL),
        ("uninstall", &UNINSTALL),
        ("beginSubmission", &BEGIN_SUBMISSION),
        ("endSubmission", &END_SUBMISSION),
    ] {
        function.with(|function| Reflect::set(&filter, &name.into(), function).unwrap());
    }
    let mut totals = [0.0; 4];
    for seed in 0..40 {
        let calls = compare_random_calls(&filter, seed, 1000, seed % 2 == 1);
        let calls = calls.unwrap_or_else(|error| panic!("seed {seed}: {error:?}"));
        for (total, calls) in totals.iter_mut().zip(calls) {
            *total += calls;
        }
    }
    let [bindings, arrived_bindings, attachments, arrived_attachments] = totals;
    assert!(arrived_bindings < bindings * 0.99, "{totals:?}");
    assert!(arrived_attachments < attachments * 0.8, "{totals:?}");
}

/// The random calls rarely get to these places. Calls that fail change nothing, and after a flush, others can use the
/// context, even if the submission goes on.
#[wasm_bindgen_test]
fn failures_and_flushes_leave_no_wrong_record() {
    use WebGl2RenderingContext as Gl;
    let context = context(&OffscreenCanvas::new(4, 4).unwrap());
    // Goes around the filter, like the calls of others.
    let disable = Reflect::get(&context, &"disable".into()).unwrap();
    let disable: Function = disable.unchecked_into();
    let (texture, framebuffer) = (context.create_texture(), context.create_framebuffer());
    for function in [&INSTALL, &BEGIN_SUBMISSION] {
        function.with(|function| function.call1(&JsValue::NULL, &context).unwrap());
    }
    context.use_program(None);

    let (target, point) = (Gl::FRAMEBUFFER, Gl::COLOR_ATTACHMENT0);
    context.bind_texture(Gl::TEXTURE_2D, texture.as_ref());
    context.bind_framebuffer(target, framebuffer.as_ref());
    context.framebuffer_texture_2d(target, point, Gl::TEXTURE_2D, texture.as_ref(), 0);
    context.framebuffer_renderbuffer(target, point, Gl::RGBA, None);
    context.framebuffer_renderbuffer(target, point, Gl::RENDERBUFFER, None);
    let kind = Gl::FRAMEBUFFER_ATTACHMENT_OBJECT_TYPE;
    let attached = context.get_framebuffer_attachment_parameter(target, point, kind);
    assert_eq!(attached.unwrap(), JsValue::from(Gl::NONE));
    assert_eq!(context.get_error(), Gl::INVALID_ENUM);

    context.use_program(None);
    context.enable(Gl::BLEND);
    context.flush();
    disable.call1(&context, &Gl::BLEND.into()).unwrap();
    context.enable(Gl::BLEND);
    assert!(context.is_enabled(Gl::BLEND));
    for function in [&END_SUBMISSION, &UNINSTALL] {
        function.with(|function| function.call1(&JsValue::NULL, &context).unwrap());
    }
}

/// Also those in render bundles, which are made when something is drawn again, and those of filters.
#[wasm_bindgen_test]
async fn every_draw_call_is_counted() {
    let canvas = OffscreenCanvas::new(16, 16).unwrap();
    let counts = count(&context(&canvas));
    let mut world = World::with(on(&canvas, true)).await;
    world.with_effects([None, None, None]);
    for parent in [world.root, world.container(world.root, 0.0, 0.0)] {
        world.scene.set_render_group(parent, true).unwrap();
        for index in 0..40 {
            let node = world.rect(parent, [0.0, 0.0, 4.0, 4.0], 0xff0000);
            if index % 2 == 1 {
                world.scene.set_blend(node, BlendMode::Add).unwrap();
            }
        }
    }
    let draws = || {
        let names = ["drawArrays", "drawArraysInstanced"].into_iter();
        let names = names.chain(["drawElements", "drawElementsInstanced"]);
        names.map(|name| number(&counts, name)).sum::<f64>()
    };
    for round in 0..4 {
        let before = draws();
        world.capture(16, 16).await;
        let counted = world.renderer.take_stats().draw_calls;
        assert!(counted > 80);
        assert_eq!(draws() - before, f64::from(counted), "{round}");
    }
}

/// How often the browser is called for each additional batch.
async fn calls_per_batch(filter: bool, describe: fn(&mut ElementDesc<'static>, usize)) -> [f64; 4] {
    const BATCHES: usize = 20;
    let canvas = OffscreenCanvas::new(4, 4).unwrap();
    let counts = count(&context(&canvas));
    let mut stage = Stage::with(on(&canvas, filter)).await;
    let mut totals = Vec::new();
    for batches in [BATCHES, 2 * BATCHES] {
        let library = &mut stage.builder.textures;
        let textures: Vec<_> = (0..32).map(|_| texture(library, 1, &[RED])).collect();
        let elements: Vec<_> = (0..batches * 16)
            .map(|index| {
                let area = [(index % 4) as f32, 0.0, 1.0, 1.0];
                let mut element = sprite(index as u64, area, textures[index % 32]);
                describe(&mut element, index / 16);
                element
            })
            .collect();
        let node = stage.builder.node();
        stage.write(|writer| draw(writer, node, &elements));
        stage.capture(4, 4).await;
        let names = [
            "all",
            "useProgram",
            "texParameteri",
            "drawElementsInstanced",
        ];
        let before = names.map(|name| number(&counts, name));
        stage.capture(4, 4).await;
        let after = names.map(|name| number(&counts, name));
        totals.push(std::array::from_fn::<_, 4, _>(|index| {
            after[index] - before[index]
        }));
    }
    std::array::from_fn(|index| (totals[1][index] - totals[0][index]) / BATCHES as f64)
}

#[wasm_bindgen_test]
async fn calls_that_change_nothing_are_dropped() {
    let same_blend: fn(&mut ElementDesc<'static>, usize) = |_, _| {};
    let blend_in_turn: fn(&mut ElementDesc<'static>, usize) = |element, batch| {
        element.texture = None;
        if batch % 2 == 1 {
            element.blend = BlendMode::Add;
        }
    };
    // For each of 16 textures, a unit is selected and the texture is bound.
    assert_eq!(
        calls_per_batch(true, same_blend).await,
        [33.0, 0.0, 0.0, 1.0]
    );
    // Only the blend function changes.
    assert_eq!(
        calls_per_batch(true, blend_in_turn).await,
        [2.0, 0.0, 0.0, 1.0]
    );
    let all = calls_per_batch(false, blend_in_turn).await;
    assert!(all[0] > 25.0 && all[1] == 1.0, "{all:?}");
    let all = calls_per_batch(false, same_blend).await;
    assert!(all[0] > 80.0 && all[2] == 32.0, "{all:?}");
}

/// wgpu empties its framebuffer before every pass, whether there was something or not.
#[wasm_bindgen_test]
async fn empty_points_are_not_emptied_again() {
    // Ten more inputs take ten passes. Crossing the limit of 16 filters per
    // batch adds one more pass to composite their results.
    const EXTRA_PASSES: u32 = 11;
    for (filter, expected) in [(true, 2.0), (false, 9.0)] {
        let canvas = OffscreenCanvas::new(4, 4).unwrap();
        let counts = count(&context(&canvas));
        let mut world = World::with(on(&canvas, filter)).await;
        let mut totals = Vec::new();
        for _ in 0..2 {
            for _ in 0..10 {
                let node = world.rect(world.root, [0.0, 0.0, 4.0, 4.0], 0xff0000);
                world.filter(node, [AlphaFilter::new(0.5).filter()]);
            }
            world.capture(4, 4).await;
            let names = ["framebufferTexture2D", "framebufferRenderbuffer"];
            let before = names.map(|name| number(&counts, name));
            world.capture(4, 4).await;
            let after = names.map(|name| number(&counts, name));
            let calls = after[0] + after[1] - before[0] - before[1];
            totals.push((world.renderer.stats().passes, calls));
        }
        assert_eq!(totals[1].0 - totals[0].0, EXTRA_PASSES);
        let calls = (totals[1].1 - totals[0].1) / f64::from(EXTRA_PASSES);
        if filter {
            // The last texture is detached, and the next one attached.
            assert_eq!(calls, expected);
        } else {
            assert!(calls > expected, "{calls}");
        }
    }
}

#[wasm_bindgen_test]
async fn the_filter_is_there_once_and_as_long_as_the_renderer() {
    let canvas = OffscreenCanvas::new(4, 4).unwrap();
    let context = context(&canvas);
    let prototype = Object::get_prototype_of(&context);
    let layers = || {
        let mut current = Object::get_prototype_of(&context);
        let mut layers = 0;
        while current != prototype {
            current = Object::get_prototype_of(&current);
            layers += 1;
        }
        layers
    };
    let mut stage = Stage::with(on(&canvas, true)).await;
    assert_eq!(layers(), 1);
    for _ in 0..2 {
        // The renderer restores the context by itself.
        stage.renderer.destroy();
        assert_eq!(layers(), 0);
        let screen = Screen::OffscreenCanvas(canvas.clone());
        stage.renderer.reopen(Some(screen)).await.unwrap();
        assert_eq!(layers(), 1);
    }
    let extension = lose_context_extension(&canvas);
    extension.lose_context();
    sleep(20).await;
    assert_eq!(layers(), 0);
    extension.restore_context();
    sleep(20).await;
    let second = WgpuRenderer::new(on(&canvas, true)).await.unwrap();
    assert_eq!(layers(), 1);
    // The first one has lost the context and must not take the filter away.
    stage.renderer.destroy();
    assert_eq!(layers(), 1);
    drop(second);
    assert_eq!(layers(), 0);
    let _third = WgpuRenderer::new(on(&canvas, false)).await.unwrap();
    assert_eq!(layers(), 0);
}

/// Programs, recorded draw calls and the state that the filter remembers are those of the new context. So every frame
/// makes the same calls as before.
#[wasm_bindgen_test]
async fn everything_starts_over_with_a_restored_context() {
    let canvas = OffscreenCanvas::new(4, 4).unwrap();
    let context = context(&canvas);
    let counts = count(&context);
    let prototype = Object::get_prototype_of(&context);
    let mut stage = Stage::with(on(&canvas, true)).await;
    let elements: Vec<_> = (0..40_u8)
        .map(|index| {
            let area = [f32::from(index % 4), f32::from(index / 4 % 2), 1.0, 1.0];
            let mut element = colored(index.into(), area, [1.0, 0.0, 0.0, 1.0]);
            if index % 2 == 1 {
                element.blend = BlendMode::Add;
            }
            element
        })
        .collect();
    let node = stage.builder.node();
    stage.write(|writer| draw(writer, node, &elements));
    let mut expected = None;
    for round in 0..3 {
        for _ in 0..3 {
            assert_eq!(rows(&stage.capture(4, 2).await), ["RRRR"; 2], "{round}");
        }
        let names = ["useProgram", "drawElementsInstanced", "blendFuncSeparate"];
        let before = names.map(|name| number(&counts, name));
        stage.capture(4, 2).await;
        let after = names.map(|name| number(&counts, name));
        let calls: [f64; 3] = std::array::from_fn(|index| after[index] - before[index]);
        assert_eq!(*expected.get_or_insert(calls), calls, "{round}");
        assert_eq!(context.get_error(), 0, "{round}");

        let extension = lose_context_extension(&canvas);
        extension.lose_context();
        sleep(20).await;
        assert_eq!(Object::get_prototype_of(&context), prototype);
        let screen = Screen::OffscreenCanvas(canvas.clone());
        let reopening = stage.renderer.start_reopening().open(Some(screen));
        extension.restore_context();
        let device = reopening.await.unwrap();
        stage.renderer.finish_reopening(device).unwrap();
        assert_ne!(Object::get_prototype_of(&context), prototype);
        // The old device has deleted objects that were gone already, which is an error without an effect.
        context.get_error();
    }
}

/// The check has to be able to fail.
#[wasm_bindgen_test]
fn the_check_notices_a_wrong_state() {
    let canvas = OffscreenCanvas::new(4, 4).unwrap();
    let context = context(&canvas);
    check(&context);
    let call = |name: &str, values: &[JsValue]| {
        let function: Function = Reflect::get(&context, &name.into())
            .unwrap()
            .unchecked_into();
        function.apply(&context, &values.iter().collect())
    };
    let draw = || {
        let points = WebGl2RenderingContext::POINTS;
        call("drawArrays", &[points.into(), 0.into(), 0.into()])
    };
    let blend = WebGl2RenderingContext::BLEND;
    call("enable", &[blend.into()]).unwrap();
    draw().unwrap();
    // Goes around the check, as a filter would by dropping the call above.
    let prototype = Object::get_prototype_of(&context);
    let disable: Function = Reflect::get(&prototype, &"disable".into())
        .unwrap()
        .unchecked_into();
    disable.call1(&context, &blend.into()).unwrap();
    assert!(draw().is_err());

    // The same with something attached to a framebuffer.
    let framebuffer = WebGl2RenderingContext::FRAMEBUFFER;
    let texture = context.create_texture();
    let first: JsValue = WebGl2RenderingContext::COLOR_ATTACHMENT0.into();
    let plane: JsValue = WebGl2RenderingContext::TEXTURE_2D.into();
    let attached = [
        framebuffer.into(),
        first.clone(),
        plane.clone(),
        texture.into(),
        0.into(),
    ];
    let nothing = [framebuffer.into(), first, plane, JsValue::NULL, 0.into()];
    let clear = || call("clear", &[0.into()]);
    let target: JsValue = context.create_framebuffer().into();
    call("bindFramebuffer", &[framebuffer.into(), target]).unwrap();
    call("framebufferTexture2D", &attached).unwrap();
    clear().unwrap();
    call("framebufferTexture2D", &nothing).unwrap();
    clear().unwrap();
    let attach: Function = Reflect::get(&prototype, &"framebufferTexture2D".into())
        .unwrap()
        .unchecked_into();
    attach.apply(&context, &attached.iter().collect()).unwrap();
    assert!(clear().is_err());
}

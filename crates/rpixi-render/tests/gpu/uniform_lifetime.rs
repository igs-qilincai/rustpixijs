//! The idle clock and ownership of uniform buffers are independent.

use std::rc::Rc;

use rpixi_core::interface::{Renderer, ShaderResource, UniformGroup};
use rpixi_core::math::Matrix;
use rpixi_render::RendererOptions;
use rpixi_render::registry::ManualClock;
use rpixi_render::wgpu::Backends;

use crate::harness::*;
use crate::meshes::*;
use crate::random::replace_device;

fn triangle_strip() -> Mesh {
    flat(&source(PLAIN), [0., 0., 1., 1.], 0., &[0., 0.], OPAQUE_RED)
}

fn green() -> UniformGroup {
    UniformGroup::new([("color", OPAQUE_GREEN.into())])
}

fn colored(mesh: &Mesh, group: &UniformGroup) -> Mesh {
    let mut next = mesh.clone();
    next.shader
        .set("color", ShaderResource::Uniforms(group.clone()));
    next
}

fn upload(stage: &mut Stage) -> u32 {
    stage.renderer.upload(&mut stage.builder.frame()).unwrap();
    stage.renderer.stats().live_buffers
}

// A large one-off burst and a smaller stream, with exactly the same geometry and number of
// draws as the reuse case. The old uniform buffer must go away even without another sweep.
async fn repeated_and_replaced_uniforms_have_bounded_peaks(backend: Backends) {
    let mut stage = stage_with(RendererOptions {
        clock: Rc::new(ManualClock::default()),
        max_idle_ms: None,
        ..options(backend)
    })
    .await;
    stage.renderer.set_gc_enabled(false);
    let geometry = triangle_strip();
    const COUNT: usize = 300;
    let set = |stage: &mut Stage, fresh: usize| {
        let mut meshes = vec![geometry.clone(); COUNT];
        for mesh in &mut meshes[..fresh] {
            mesh.shader.set("color", ShaderResource::Uniforms(green()));
        }
        show(stage, Matrix::IDENTITY, meshes);
        upload(stage)
    };
    let stable = set(&mut stage, 0);
    assert_eq!(set(&mut stage, 0), stable);
    assert_eq!(stage.renderer.stats().buffer_uploads, 0);

    let burst = set(&mut stage, COUNT);
    let after_burst = set(&mut stage, 0);
    let mut peak = 0;
    for _ in 0..40 {
        peak = peak.max(set(&mut stage, 12));
    }
    let settled = set(&mut stage, 0);
    assert_eq!(burst, stable + COUNT as u32);
    assert_eq!((after_burst, peak, settled), (stable, stable + 12, stable));
    assert_eq!(stage.renderer.stats().buffer_uploads, 0);
    assert_eq!(rows(&stage.capture(1, 1).await), ["R"]);
}

async fn a_late_last_drop_reaches_both_renderers_without_new_groups(backend: Backends) {
    let clock = ManualClock::default();
    let settings = || RendererOptions {
        clock: Rc::new(clock.clone()),
        max_idle_ms: Some(0.),
        ..options(backend)
    };
    let mut a = stage_with(settings()).await;
    let mut b = stage_with(settings()).await;
    b.renderer.set_gc_enabled(false);
    let geometry = triangle_strip();
    let group = green();
    let owner = group.clone();
    let mesh = colored(&geometry, &group);
    drop(group);
    let mut starts = Vec::new();
    for stage in [&mut a, &mut b] {
        show(stage, Matrix::IDENTITY, vec![geometry.clone()]);
        assert_eq!(rows(&stage.capture(1, 1).await), ["R"]);
        let start = upload(stage);
        starts.push(start);
        show(stage, Matrix::IDENTITY, vec![mesh.clone()]);
        assert_eq!(upload(stage), start + 1);
        assert_eq!(rows(&stage.capture(1, 1).await), ["G"]);
        show(stage, Matrix::IDENTITY, vec![geometry.clone()]);
        for _ in 0..32 {
            assert_eq!(upload(stage), start + 1);
        }
    }
    drop(mesh);
    a.renderer.collect_garbage();
    assert_eq!(a.renderer.stats().live_buffers, starts[0] + 1);
    owner.set("color", OPAQUE_RED).unwrap();
    for stage in [&mut a, &mut b] {
        show(stage, Matrix::IDENTITY, vec![colored(&geometry, &owner)]);
        assert_eq!(rows(&stage.capture(1, 1).await), ["R"]);
        show(stage, Matrix::IDENTITY, vec![geometry.clone()]);
        upload(stage);
    }
    drop(owner);
    // Explicit collection can forget dead owners even at the same timestamp. The other
    // renderer eventually notices on its own, although scheduled collection is disabled.
    a.renderer.collect_garbage();
    assert_eq!(a.renderer.stats().live_buffers, starts[0]);
    for _ in 0..16 {
        upload(&mut b);
    }
    assert_eq!(b.renderer.stats().live_buffers, starts[1]);
}

async fn live_groups_obey_idle_limits_and_survive_device_replacement(backend: Backends) {
    let clock = ManualClock::default();
    let mut stage = stage_with(RendererOptions {
        clock: Rc::new(clock.clone()),
        max_idle_ms: Some(10.),
        ..options(backend)
    })
    .await;
    stage.renderer.set_gc_enabled(false);
    let geometry = triangle_strip();
    let group = green();
    let mesh = colored(&geometry, &group);
    show(&mut stage, Matrix::IDENTITY, vec![geometry.clone()]);
    let start = upload(&mut stage);
    show(&mut stage, Matrix::IDENTITY, vec![mesh.clone()]);
    assert_eq!(upload(&mut stage), start + 1);
    show(&mut stage, Matrix::IDENTITY, vec![geometry.clone()]);
    clock.advance(9.);
    upload(&mut stage);
    stage.renderer.collect_garbage();
    assert_eq!(stage.renderer.stats().live_buffers, start + 1);
    clock.advance(1.);
    assert_eq!(upload(&mut stage), start + 1);
    stage.renderer.collect_garbage();
    assert_eq!(stage.renderer.stats().live_buffers, start);
    show(&mut stage, Matrix::IDENTITY, vec![mesh.clone()]);
    assert_eq!(upload(&mut stage), start + 1);
    assert_eq!(stage.renderer.stats().buffer_uploads, 1);

    assert!(stage.renderer.set_gc_frequency_ms(10.));
    stage.renderer.set_gc_enabled(true);
    show(&mut stage, Matrix::IDENTITY, vec![geometry]);
    clock.advance(10.);
    assert_eq!(upload(&mut stage), start);
    group.set("color", OPAQUE_RED).unwrap();
    show(&mut stage, Matrix::IDENTITY, vec![mesh]);
    assert_eq!(rows(&stage.capture(1, 1).await), ["R"]);
    replace_device(&mut stage, 2).await;
    group.set("color", OPAQUE_GREEN).unwrap();
    assert_eq!(rows(&stage.capture(1, 1).await), ["G"]);
}

on_all_backends!(
    repeated_and_replaced_uniforms_have_bounded_peaks,
    a_late_last_drop_reaches_both_renderers_without_new_groups,
    live_groups_obey_idle_limits_and_survive_device_replacement,
);

//! Observable collection behavior of PixiJS 8.24.0 GCSystem and the
//! renderer's own counters, including WebGPU where wgpu cannot count.

use std::rc::Rc;

use rpixi_core::graphics::{BatchMode, Graphics, GraphicsContext};
use rpixi_core::interface::{FilterAntialias, RenderGroup, TextureDescriptor, TextureLibrary};
use rpixi_core::scene::Sprite;
use rpixi_render::RendererOptions;
use rpixi_render::filter::AlphaFilter;
use rpixi_render::registry::ManualClock;
use rpixi_render::wgpu::Backends;

use crate::harness::*;
use crate::random::replace_device;
use crate::world::World;

async fn schedule_and_current_frame(backend: Backends) {
    let clock = ManualClock::default();
    clock.advance(90_000.);
    let mut stage = Stage::with(RendererOptions {
        clock: Rc::new(clock.clone()),
        ..options(backend)
    })
    .await;
    for bad in [-1., f64::INFINITY, f64::NAN] {
        assert!(!stage.renderer.set_gc_frequency_ms(bad));
        assert!(!stage.renderer.set_max_idle_ms(Some(bad)));
    }
    assert_eq!(stage.renderer.gc_frequency_ms(), 30_000.);
    assert!(stage.renderer.gc_enabled());
    assert_eq!(stage.renderer.max_idle_ms(), Some(60_000.));
    let id = texture(&mut stage.builder.textures, 1, &[RED]);
    let copy = |stage: &mut Stage| stage.renderer.texture(&stage.builder.textures, id).unwrap();
    let first = copy(&mut stage);
    // The first check cannot release this copy. The second is due
    // exactly one interval later, even with a nonzero clock origin.
    clock.advance(30_000.);
    stage.capture(1, 1).await;
    let before = stage.renderer.stats().live_textures;
    clock.advance(29_999.);
    stage.capture(1, 1).await;
    assert_eq!(stage.renderer.stats().live_textures, before);
    clock.advance(1.);
    stage.capture(1, 1).await;
    assert_eq!(stage.renderer.stats().live_textures, before - 1);
    let second = copy(&mut stage);
    assert_ne!(first, second);
    assert!(stage.renderer.set_max_idle_ms(None));
    clock.advance(600_000.);
    stage.capture(1, 1).await;
    stage.renderer.collect_garbage();
    assert_eq!(copy(&mut stage), second);

    assert!(stage.renderer.set_gc_frequency_ms(5.));
    assert!(stage.renderer.set_max_idle_ms(Some(0.)));
    stage.renderer.set_gc_enabled(false);
    stage.renderer.set_gc_enabled(false);
    assert!(!stage.renderer.gc_enabled());
    clock.advance(10.);
    stage.capture(1, 1).await;
    assert_eq!(copy(&mut stage), second);
    clock.advance(10.);
    stage.renderer.set_gc_enabled(true);
    clock.advance(4.);
    stage.capture(1, 1).await;
    assert_eq!(copy(&mut stage), second);
    stage.renderer.set_gc_enabled(true);
    clock.advance(1.);
    stage.capture(1, 1).await;
    let third = copy(&mut stage);
    assert_ne!(second, third);
    assert!(stage.renderer.set_gc_frequency_ms(0.));
    stage.capture(1, 1).await;
    stage.renderer.collect_garbage();
    assert_eq!(copy(&mut stage), third);
    clock.advance(0.5);
    stage.capture(1, 1).await;
    assert_ne!(copy(&mut stage), third);
    let fourth = copy(&mut stage);
    stage.renderer.set_gc_enabled(false);
    clock.advance(1.);
    stage.renderer.collect_garbage();
    assert_ne!(copy(&mut stage), fourth);
    let fifth = copy(&mut stage);
    clock.advance(60_000.);
    assert_eq!(rows(&stage.read(id).await), ["R"]);
    stage.renderer.collect_garbage();
    assert_eq!(copy(&mut stage), fifth);
}

async fn texture_opt_out_survives_new_copies_and_devices(backend: Backends) {
    let clock = ManualClock::default();
    let mut world = World::with(RendererOptions {
        clock: Rc::new(clock.clone()),
        max_idle_ms: Some(10.),
        ..options(backend)
    })
    .await;
    let id = texture(&mut world.scene.textures, 1, &[RED]);
    let mut other = TextureLibrary::default();
    assert_eq!(texture(&mut other, 1, &[GREEN]), id);
    world.add(world.root, Sprite::new(id));
    let copy = |world: &mut World| world.renderer.texture(&world.scene.textures, id).unwrap();
    assert!(
        world
            .renderer
            .set_texture_auto_gc(&world.scene.textures, id, false)
    );
    let red = copy(&mut world);
    let green = world.renderer.texture(&other, id).unwrap();
    clock.advance(10.);
    world.renderer.collect_garbage();
    assert_ne!(world.renderer.texture(&other, id).unwrap(), green);
    assert_eq!(copy(&mut world), red);
    world.scene.textures.unload(id).unwrap();
    let reloaded = copy(&mut world);
    assert_ne!(red, reloaded);
    clock.advance(10.);
    world.renderer.collect_garbage();
    assert_eq!(copy(&mut world), reloaded);
    assert_eq!(rows(&world.capture(1, 1).await), ["R"]);
    assert!(world.renderer.set_gc_frequency_ms(7.));
    replace_device(&mut world, 2).await;
    assert_eq!(world.renderer.gc_frequency_ms(), 7.);
    assert_eq!(world.renderer.max_idle_ms(), Some(10.));
    assert_eq!(rows(&world.capture(1, 1).await), ["R"]);
    let after = copy(&mut world);
    clock.advance(10.);
    world.renderer.collect_garbage();
    assert_eq!(copy(&mut world), after);
    assert!(
        world
            .renderer
            .set_texture_auto_gc(&world.scene.textures, id, true)
    );
    clock.advance(10.);
    world.renderer.collect_garbage();
    assert_ne!(copy(&mut world), after);
    assert!(
        world
            .renderer
            .set_texture_auto_gc(&world.scene.textures, id, false)
    );
    assert!(world.scene.textures.destroy(id));
    assert!(
        !world
            .renderer
            .set_texture_auto_gc(&world.scene.textures, id, true)
    );
    assert!(world.renderer.texture(&world.scene.textures, id).is_none());
}

async fn collected_drawings_recover_without_scene_changes(backend: Backends) {
    let clock = ManualClock::default();
    let mut world = World::with(RendererOptions {
        clock: Rc::new(clock.clone()),
        max_idle_ms: Some(30.),
        ..options(backend)
    })
    .await;
    world.with_effects([None, None, None]);
    let context = GraphicsContext::new();
    context.set_batch_mode(BatchMode::NoBatch);
    context.rect(1., 1., 3., 5.).fill(0xff0000);
    world.add(world.root, Graphics::from_context(context));
    let before = world.capture(16, 16).await;
    assert_eq!(pixel(&before, 2, 2), RED);
    let live = *world.renderer.stats();
    clock.advance(30.);
    world.renderer.collect_garbage();
    assert!(world.renderer.stats().live_buffers < live.live_buffers);
    assert!(world.renderer.stats().live_textures < live.live_textures);
    assert_eq!(world.capture(16, 16).await, before);
    assert_eq!(world.renderer.stats().triangulations, 0);
    assert!(world.renderer.stats().buffer_uploads > 0);
}

/// The filter leaves the multisampled target and then resumes it.
/// Check the pool's transient attachment separately from the source textures.
async fn transient_samples_and_sprite_bindings_return_after_collection(backend: Backends) {
    let clock = ManualClock::default();
    let mut world = World::with(RendererOptions {
        clock: Rc::new(clock.clone()),
        max_idle_ms: Some(30.),
        ..options(backend)
    })
    .await;
    let red = texture(&mut world.scene.textures, 8, &[RED; 32]);
    let blue = texture(&mut world.scene.textures, 4, &[BLUE; 16]);
    world.add(world.root, Sprite::new(red));
    let over = world.add(world.root, Sprite::new(blue));
    let mut filter = AlphaFilter::new(0.5).filter();
    filter.antialias = FilterAntialias::Off;
    world.filter(over, [filter]);
    let mut options = image(8, 4);
    let baseline = world.capture_with(&options).await;
    let plain = world.renderer.stats().live_textures;
    options.antialias = true;
    let before = world.capture_with(&options).await;
    assert_near(pixel(&before, 1, 2), [128, 0, 128, 255], 1);
    assert_eq!(pixel(&before, 6, 2), RED);
    let live = world.renderer.stats().live_textures;
    assert_eq!(live, plain + 1);

    // Texture bind groups can outlive the first sweep by two rounds.
    for _ in 0..3 {
        clock.advance(31.);
        world.renderer.collect_garbage();
    }
    assert!(world.renderer.stats().live_textures < plain);
    options.antialias = false;
    assert_eq!(world.capture_with(&options).await, baseline);
    assert_eq!(world.renderer.stats().live_textures, plain);
    assert_eq!(world.renderer.stats().texture_uploads, 2);
    options.antialias = true;
    assert_eq!(world.capture_with(&options).await, before);
    assert_eq!(world.renderer.stats().live_textures, live);
    assert_eq!(world.renderer.stats().texture_uploads, 0);
}

async fn thousand_frames_and_final_idle_collection(backend: Backends) {
    let clock = ManualClock::default();
    let mut stage = Stage::with(RendererOptions {
        clock: Rc::new(clock.clone()),
        max_idle_ms: Some(32.),
        ..options(backend)
    })
    .await;
    assert!(stage.renderer.set_gc_frequency_ms(16.));
    let target = stage
        .builder
        .textures
        .create_target(TextureDescriptor::new(2, 1))
        .unwrap();
    let red = texture(&mut stage.builder.textures, 1, &[RED]);
    let active = stage.builder.node();
    let mut warm = None;
    for frame in 1..=1000 {
        clock.advance(16.);
        // All previous groups and sources stay alive in the scene. Their
        // copies must be collected by age alone.
        let group = stage.builder.groups.insert(RenderGroup::default());
        let transient = stage.builder.node();
        let green = texture(&mut stage.builder.textures, 1, &[GREEN]);
        stage.write_group(group, |writer| {
            draw(writer, transient, &[sprite(0, [1., 0., 1., 1.], green)])
        });
        stage.write(|writer| {
            draw(writer, active, &[sprite(0, [0., 0., 1., 1.], red)])?;
            writer.group(group);
            Ok(())
        });
        stage.render_to(target, Some([0.; 4]), None).unwrap();
        let stats = *stage.renderer.stats();
        if frame > 1 {
            assert_eq!(
                stats.texture_uploads, 1,
                "active source was lost at frame {frame}"
            );
        }
        if frame == 10 {
            warm = Some(stats);
            assert_eq!(rows(&stage.read(target).await), ["RG"]);
        }
    }
    let warm = warm.unwrap();
    let live = *stage.renderer.stats();
    assert!(live.live_buffers <= warm.live_buffers);
    assert!(live.live_textures <= warm.live_textures);
    clock.advance(33.);
    stage.renderer.collect_garbage();
    let idle = *stage.renderer.stats();
    assert!(idle.live_buffers < live.live_buffers);
    assert!(idle.live_textures < live.live_textures);
    let before = stage.read(target).await;
    assert_eq!(rows(&before), ["RG"]);
    stage.render_to(target, Some([0.; 4]), None).unwrap();
    assert_eq!(stage.renderer.stats().texture_uploads, 2);
    assert_eq!(stage.read(target).await, before);
}

on_all_backends!(
    schedule_and_current_frame,
    texture_opt_out_survives_new_copies_and_devices,
    collected_drawings_recover_without_scene_changes,
    transient_samples_and_sprite_bindings_return_after_collection,
    thousand_frames_and_final_idle_collection,
);

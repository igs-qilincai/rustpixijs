//! From PixiJS v8.24.0 src/scene/particle-container/shared/__tests__/
//! {ParticleContainer,ParticleContainerWorldColor}.test.ts (MIT, see THIRD_PARTY_NOTICES.md).

use std::rc::Rc;

use rpixi_core::interface::{NodeId, Texture, TextureDescriptor};
use rpixi_core::objects::{Particle, ParticleContainer, ParticleId};
use rpixi_render::RendererOptions;
use rpixi_render::registry::ManualClock;
use rpixi_render::wgpu::Backends;

use crate::harness::{assert_near, on_all_backends, options, pixel};
use crate::random::replace_device;
use crate::world::World;

fn white(world: &mut World) -> Texture {
    world
        .scene
        .textures
        .create(TextureDescriptor::new(2, 2), vec![255; 16])
        .unwrap()
        .into()
}

fn add(world: &mut World, texture: &Texture, x: f32) -> (NodeId, ParticleId) {
    let mut container = ParticleContainer::new();
    let mut particle = Particle::new(texture.clone());
    particle.position.x = x;
    let id = container.add_particle(particle);
    let node = world.scene.create_view(container);
    world.scene.add_child(world.root, node).unwrap();
    (node, id)
}

async fn particles_inherit_the_world_color_and_recover_after_loss(backend: Backends) {
    let mut world = World::new(backend).await;
    let texture = white(&mut world);
    let (node, _) = add(&mut world, &texture, 0.0);
    world.scene.set_render_group(world.root, true).unwrap();
    let initial = world.capture(2, 2).await;
    assert_eq!(pixel(&initial, 0, 0), [255; 4]);
    world.scene.set_alpha(world.root, 0.5).unwrap();
    let faded = world.capture(2, 2).await;
    assert_near(pixel(&faded, 0, 0), [255, 255, 255, 128], 1);
    world.scene.set_alpha(world.root, 1.0).unwrap();
    world.scene.set_tint(world.root, [255, 0, 0]).unwrap();
    let tinted = world.capture(2, 2).await;
    assert_eq!(pixel(&tinted, 0, 0), [255, 0, 0, 255]);
    world.scene.set_alpha(node, 0.5).unwrap();
    let both = world.capture(2, 2).await;
    assert_near(pixel(&both, 0, 0), [255, 0, 0, 128], 1);
    replace_device(&mut world, 2).await;
    assert_eq!(world.capture(2, 2).await.pixels, both.pixels);
}

async fn particles_upload_positions_separately_and_release_their_buffers(backend: Backends) {
    let clock = ManualClock::default();
    let mut world = World::with(RendererOptions {
        clock: Rc::new(clock.clone()),
        max_idle_ms: None,
        ..options(backend)
    })
    .await;
    let texture = white(&mut world);
    let (_, other) = add(&mut world, &texture, 0.0);
    world.capture(6, 2).await;
    let baseline = world.renderer.stats().live_buffers;

    let (node, id) = add(&mut world, &texture, 2.0);
    let initial = world.capture(6, 2).await;
    assert_eq!(pixel(&initial, 2, 0), [255; 4]);
    assert_eq!(world.renderer.stats().live_buffers, baseline + 3);
    let container = world.scene.view_mut::<ParticleContainer>(node).unwrap();
    assert_eq!(container.remove_particles(&[other; 200]), 0);
    let p = container.particle_mut(id).unwrap();
    p.position.x = 4.0;
    p.set_tint(0x00ff00).unwrap();
    let moved = world.capture(6, 2).await;
    assert_eq!(pixel(&moved, 2, 0), [0; 4]);
    assert_eq!(pixel(&moved, 4, 0), [255; 4]);
    let stats = world.renderer.stats();
    assert_eq!((stats.buffer_uploads, stats.uploaded_bytes), (1, 8));

    world
        .scene
        .view_mut::<ParticleContainer>(node)
        .unwrap()
        .update();
    let changed = world.capture(6, 2).await;
    assert_eq!(pixel(&changed, 4, 0), [0, 255, 0, 255]);
    let stats = world.renderer.stats();
    assert_eq!((stats.buffer_uploads, stats.uploaded_bytes), (2, 64));
    let container = world.scene.view_mut::<ParticleContainer>(node).unwrap();
    assert!(container.add_existing(id));
    assert!(container.remove_particle(id));
    world.capture(6, 2).await;
    let stats = world.renderer.stats();
    assert_eq!((stats.buffer_uploads, stats.uploaded_bytes), (2, 64));
    world.scene.destroy(node).unwrap();
    let removed = world.capture(6, 2).await;
    assert_eq!(pixel(&removed, 4, 0), [0; 4]);
    clock.advance(31_000.0);
    world.capture(6, 2).await;
    assert_eq!(world.renderer.stats().live_buffers, baseline);
}

on_all_backends!(
    particles_inherit_the_world_color_and_recover_after_loss,
    particles_upload_positions_separately_and_release_their_buffers,
);

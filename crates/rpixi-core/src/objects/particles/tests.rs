//! Checks from PixiJS v8.24.0 src/scene/particle-container/shared/__tests__/
//! {Particle,ParticleContainer,generateParticleUpdateFunction}.test.ts (MIT, see THIRD_PARTY_NOTICES.md).

use super::*;
use crate::interface::{FrameInput, NodeId, NodeKind, TextureDescriptor, TextureFrame};
use crate::math::{GroupD8, Point};
use crate::scene::Scene;
use crate::shapes::Rectangle;

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn image(scene: &mut Scene) -> Texture {
    scene
        .textures
        .create_target(TextureDescriptor::new(16, 8))
        .unwrap()
        .into()
}

fn frame(scene: &mut Scene, root: NodeId) -> bool {
    let report = scene.update(&FrameInput {
        root,
        resolution: 1.0,
        delta_ms: 0.0,
    });
    assert!(report.errors.is_empty(), "{:?}", report.errors);
    !report.rebuilt_groups.is_empty()
}

fn draw(scene: &Scene) -> Option<&ParticleDraw> {
    let (_, group) = scene.render_groups().iter().next()?;
    group.instructions.customs().first()?.payload.get()
}

#[test]
fn particle_defaults_and_packed_tint_preserve_zero_values() {
    let texture = image(&mut Scene::new());
    let mut p = Particle::new(texture.clone());
    assert!(p.texture.same_as(&texture));
    assert_eq!(p.position, Point::ZERO);
    assert_eq!(p.anchor, Point::ZERO);
    assert_eq!(p.scale, Point::splat(1.0));
    assert_eq!(p.rotation, 0.0);
    assert_eq!(p.alpha(), 1.0);
    assert_eq!(p.tint(), 0xffffff);
    assert_eq!(p.color(), 0xffffffff);
    p.anchor = Point::new(0.5, 0.25);
    p.position = Point::new(0.0, -15.0);
    p.scale = Point::new(0.0, 2.5);
    p.rotation = std::f32::consts::FRAC_PI_4;
    p.set_tint(0).unwrap();
    p.set_alpha(0.0);
    assert_eq!(p.color(), 0);
    assert_eq!(p.scale.x, 0.0);
    assert_eq!(p.position.y, -15.0);
    p.set_tint(0xffcc99).unwrap();
    p.set_alpha(0.5);
    assert_eq!(p.tint(), 0xffcc99);
    assert_eq!(p.color(), 0x7f99ccff);
    p.set_tint("#ffcc99").unwrap();
    assert_eq!(p.color(), 0x7f99ccff);
    assert!(p.set_tint("invalid").is_err());
    assert_eq!(p.tint(), 0xffcc99);
    p.set_tint(0xffffff).unwrap();
    p.set_alpha(2.0);
    assert_eq!((p.alpha(), p.color()), (1.0, 0xffffffff));
    p.set_alpha(-1.0);
    assert_eq!((p.alpha(), p.color()), (0.0, 0x00ffffff));
}

#[test]
fn containers_have_manual_bounds_and_inherit_their_blend_mode() {
    let mut scene = Scene::new();
    let empty = ParticleContainer::default();
    assert!(empty.texture.is_none() && !empty.accepts_children());
    let node = scene.create_view(empty);
    let child = scene.create(NodeKind::Container);
    assert_eq!(
        scene.add_child(node, child),
        Err(crate::interface::SceneError::NoChildrenAllowed(node))
    );
    assert_eq!(scene.parent(child), None);
    scene.set_width(node, 100.0).unwrap();
    assert_eq!(scene.width(node).unwrap(), 0.0);
    scene.destroy(node).unwrap();
    let root = scene.create(NodeKind::Container);
    scene.set_render_group(root, true).unwrap();
    let parent = scene.create(NodeKind::Container);
    scene.set_blend(parent, BlendMode::Add).unwrap();
    scene.add_child(root, parent).unwrap();
    let texture = image(&mut scene);
    let mut container = ParticleContainer::new();
    container.texture = Some(texture.clone());
    container.add_particle(Particle::new(texture.clone()));
    let node = scene.create_view(container);
    scene.add_child(parent, node).unwrap();
    scene
        .set_bounds_area(node, Some(Rectangle::new(0.0, 0.0, 50.0, 100.0)))
        .unwrap();
    assert_eq!(scene.size(node).unwrap(), Point::new(50.0, 100.0));
    scene.set_width(node, 100.0).unwrap();
    assert_eq!(scene.width(node).unwrap(), 100.0);
    assert!(frame(&mut scene, root));
    let custom = scene
        .render_groups()
        .iter()
        .flat_map(|(_, g)| g.instructions.customs())
        .next()
        .unwrap();
    assert_eq!(custom.blend, BlendMode::Add);
    assert_eq!(custom.pipe, PIPE);
    assert_eq!(
        custom.payload.get::<ParticleDraw>().unwrap().texture,
        texture.source()
    );
    scene.destroy(root).unwrap();
}

#[test]
fn duplicate_handles_remove_only_the_first_remaining_occurrence_in_order() {
    let particle = Particle::new(image(&mut Scene::new()));
    let mut other = ParticleContainer::new();
    let unknown: Vec<_> = (0..200)
        .map(|_| other.add_particle(particle.clone()))
        .collect();
    for count in [3, 200] {
        let mut list = ParticleContainer::new();
        let ids: Vec<_> = (0..500)
            .map(|_| list.add_particle(particle.clone()))
            .collect();
        for &id in &ids[..50] {
            assert!(list.add_existing(id));
        }
        assert!(!list.add_existing(unknown[0]));
        let mut expected = list.particles().to_vec();
        list.dirty = false;
        for n in [1, 200] {
            assert_eq!(list.remove_particles(&unknown[..n]), 0);
            assert!(!list.dirty);
            assert_eq!(list.particles(), expected);
        }
        let mut remove: Vec<_> = (0..count).map(|i| ids[(i * 37) % 120]).collect();
        remove.extend([ids[0], unknown[0]]);
        for id in &remove {
            if let Some(index) = expected.iter().position(|other| other == id) {
                expected.remove(index);
            }
        }
        assert_eq!(list.remove_particles(&remove), 550 - expected.len());
        assert!(list.dirty);
        assert_eq!(list.particles(), expected);
        for id in ids {
            assert_eq!(list.particle(id).is_some(), expected.contains(&id));
        }
    }
}

#[test]
fn old_handles_stay_invalid_when_adding_new_particles() {
    let particle = Particle::new(image(&mut Scene::new()));
    let mut list = ParticleContainer::new();
    let ids: Vec<_> = (0..5)
        .map(|_| list.add_particle(particle.clone()))
        .collect();
    assert!(list.remove_particle(ids[2]));
    assert_eq!(list.particles(), [ids[0], ids[1], ids[3], ids[4]]);
    let replacement = list.add_particle_at(2, particle.clone()).unwrap();
    assert_ne!(replacement, ids[2]);
    assert!(list.particle_mut(ids[2]).is_none());
    assert!(!list.remove_particle(ids[2]));
    assert!(list.add_particle_at(6, particle).is_none());
    assert!(list.remove_particle_at(5).is_none());
    assert_eq!(list.remove_particle_at(2), Some(replacement));
    assert!(!list.remove_range(2..5));
    assert!(list.remove_range(1..3));
    assert_eq!(list.particles(), [ids[0], ids[4]]);
    assert!(list.remove_range(0..2));
    assert!(list.particles().is_empty());
}

#[test]
fn opposite_corners_cover_trimmed_and_scaled_quads() {
    let mut scene = Scene::new();
    let texture = image(&mut scene);
    let mut p = Particle::new(texture.clone());
    p.anchor = Point::splat(0.5);
    p.scale.x = 2.0;
    let corners = || buffer::corners(&p, &scene.textures.layout(&texture).unwrap());
    let [l, t, r, b] = corners();
    assert_eq!(
        [l, t, r, t, r, b, l, b],
        [-16.0, -4.0, 16.0, -4.0, 16.0, 4.0, -16.0, 4.0]
    );
    texture.set_frame(TextureFrame {
        frame: Some(Rectangle::new(4.0, 0.0, 4.0, 8.0)),
        orig: Some(Rectangle::new(0.0, 0.0, 16.0, 8.0)),
        trim: Some(Rectangle::new(3.0, 1.0, 8.0, 4.0)),
        rotate: GroupD8::S,
    });
    assert_eq!(corners(), [-10.0, -3.0, 6.0, 1.0]);
}

#[test]
fn position_is_dynamic_while_other_changes_wait_for_update() {
    let mut scene = Scene::new();
    let texture = image(&mut scene);
    let mut container = ParticleContainer::new();
    let id = container.add_particle(Particle::new(texture.clone()));
    let root = scene.create_view(container);
    assert!(frame(&mut scene, root));
    let draw_ref = draw(&scene).unwrap();
    let attr = |name| {
        draw_ref
            .geometry
            .attributes
            .iter()
            .find(|a| a.name == name)
            .unwrap()
            .buffer
            .clone()
    };
    let fixed = attr("aColor");
    let dynamic = attr("aPosition");
    let colors = || fixed.read(|b| <[u8; 4]>::try_from(&b[52..56]).unwrap());
    assert_eq!(colors(), [255; 4]);
    let first = fixed.revision();
    let old = dynamic.revision();
    let list = scene.view_mut::<ParticleContainer>(root).unwrap();
    let p = list.particle_mut(id).unwrap();
    p.position = Point::new(10.0, 20.0);
    p.set_tint(0x806040).unwrap();
    p.set_alpha(0.5);
    assert!(!frame(&mut scene, root));
    assert_eq!(fixed.revision(), first);
    assert_ne!(dynamic.revision(), old);
    assert_eq!(
        dynamic.read(bytemuck::pod_read_unaligned::<[f32; 2]>),
        [10.0, 20.0]
    );
    assert_eq!(colors(), [255; 4]);
    scene.view_mut::<ParticleContainer>(root).unwrap().update();
    assert!(!frame(&mut scene, root));
    assert_ne!(fixed.revision(), first);
    assert_eq!(colors(), [128, 96, 64, 127]);
    let list = scene.view_mut::<ParticleContainer>(root).unwrap();
    assert!(list.add_existing(id));
    assert!(!frame(&mut scene, root));
    assert_eq!(draw(&scene).unwrap().geometry.instance_count, Some(2));
    assert_eq!(
        dynamic.read(bytemuck::pod_read_unaligned::<[f32; 4]>),
        [10.0, 20.0, 10.0, 20.0]
    );
    scene
        .textures
        .set_resolution(texture.source(), 2.0)
        .unwrap();
    assert!(!frame(&mut scene, root));
    let extent = fixed.read(|bytes| bytemuck::pod_read_unaligned::<[f32; 4]>(&bytes[..16]));
    assert_eq!(extent, [0.0, 0.0, 8.0, 4.0]);
    scene.textures.destroy(texture.source());
    assert!(frame(&mut scene, root));
    assert!(draw(&scene).is_none());
}

#[test]
fn each_of_the_32_attribute_splits_uses_exactly_one_record_per_instance() {
    let mut scene = Scene::new();
    let texture = image(&mut scene);
    let mut container = ParticleContainer::new();
    for i in 0..3 {
        let mut p = Particle::new(texture.clone());
        p.position.x = i as f32;
        p.rotation = i as f32 * 0.25;
        container.add_particle(p);
    }
    let root = scene.create_view(container);
    for i in 0..32 {
        let list = scene.view_mut::<ParticleContainer>(root).unwrap();
        list.dynamic_properties = DynamicProperties {
            vertex: i & 1 != 0,
            position: i & 2 != 0,
            rotation: i & 4 != 0,
            uvs: i & 8 != 0,
            color: i & 16 != 0,
        };
        assert_eq!(frame(&mut scene, root), i == 0);
        let draw = draw(&scene).unwrap();
        assert_eq!(draw.geometry.instance_count, Some(3));
        assert_eq!(draw.geometry.attributes.len(), 7);
        for attribute in &draw.geometry.attributes[1..] {
            assert!(attribute.offset + attribute.format.size() <= attribute.stride);
            assert_eq!(
                attribute.buffer.read(<[u8]>::len),
                attribute.stride as usize * 3
            );
            let value = |i| {
                attribute.buffer.read(|b| {
                    let offset = (attribute.offset + i * attribute.stride) as usize;
                    bytemuck::pod_read_unaligned::<f32>(&b[offset..offset + 4])
                })
            };
            if attribute.name == "aPosition" {
                assert_eq!(value(2), 2.0);
            }
            if attribute.name == "aRotation" {
                assert_eq!(value(2), 0.5);
            }
        }
    }
}

#[test]
fn dynamic_atlas_fields_follow_shared_frame_edits_and_replacements() {
    let mut scene = Scene::new();
    let first = image(&mut scene);
    let second = Texture::from(first.source());
    let mut list = ParticleContainer::new();
    list.dynamic_properties.uvs = true;
    list.dynamic_properties.vertex = true;
    let id = list.add_particle(Particle::new(first.clone()));
    let node = scene.create_view(list);
    let atlas = |x| TextureFrame {
        frame: Some(Rectangle::new(x, 0.0, 4.0, 8.0)),
        ..TextureFrame::default()
    };
    let top = |scene: &Scene| {
        let draw = draw(scene).unwrap();
        let attr = draw
            .geometry
            .attributes
            .iter()
            .find(|a| a.name == "aTop")
            .unwrap();
        let start = attr.offset as usize;
        attr.buffer
            .read(|b| bytemuck::pod_read_unaligned::<[f32; 4]>(&b[start..start + 16]))
    };
    assert!(frame(&mut scene, node));
    assert_eq!(top(&scene), [0.0, 0.0, 1.0, 0.0]);
    first.set_frame(atlas(4.0));
    assert!(!frame(&mut scene, node));
    assert_eq!(top(&scene), [0.25, 0.0, 0.5, 0.0]);
    let list = scene.view_mut::<ParticleContainer>(node).unwrap();
    list.particle_mut(id).unwrap().texture = second.clone();
    assert!(!frame(&mut scene, node));
    assert_eq!(top(&scene), [0.0, 0.0, 1.0, 0.0]);
    second.set_frame(atlas(12.0));
    assert!(!frame(&mut scene, node));
    assert_eq!(top(&scene), [0.75, 0.0, 1.0, 0.0]);
    scene.destroy(node).unwrap();
    second.set_frame(atlas(8.0));
}

#[test]
fn mixing_sources_reports_one_error_without_losing_the_container() {
    let mut scene = Scene::new();
    let a = image(&mut scene);
    let b = image(&mut scene);
    let mut list = ParticleContainer::new();
    list.add_particle(Particle::new(a.clone()));
    let id = list.add_particle(Particle::new(b));
    let root = scene.create_view(list);
    let report = scene.update(&FrameInput {
        root,
        resolution: 1.0,
        delta_ms: 0.0,
    });
    assert_eq!(report.errors.len(), 1);
    assert!(draw(&scene).is_none());
    let list = scene.view_mut::<ParticleContainer>(root).unwrap();
    list.particle_mut(id).unwrap().texture = a;
    assert!(frame(&mut scene, root));
    assert_eq!(draw(&scene).unwrap().geometry.instance_count, Some(2));
}

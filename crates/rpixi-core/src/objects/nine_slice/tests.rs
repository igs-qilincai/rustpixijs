//! Checks from PixiJS v8.24.0 src/scene/sprite-nine-slice/__tests__/NineSliceSprite.test.ts
//! and src/scene/sprite/__tests__/Sprite.test.ts (MIT, see THIRD_PARTY_NOTICES.md).

use super::*;
use crate::interface::{FrameInput, NodeId, TextureDescriptor, TextureFrame};
use crate::math::GroupD8;
use crate::scene::Scene;

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn image(scene: &mut Scene, size: u32) -> Texture {
    scene
        .textures
        .create_target(TextureDescriptor::new(size, size))
        .unwrap()
        .into()
}

fn update(scene: &mut Scene, root: NodeId) -> bool {
    let report = scene.update(&FrameInput {
        root,
        resolution: 1.0,
        delta_ms: 0.0,
    });
    assert!(report.errors.is_empty(), "{:?}", report.errors);
    !report.rebuilt_groups.is_empty()
}

#[test]
fn panel_uses_texture_defaults_until_explicitly_resized() {
    let mut scene = Scene::new();
    let texture = image(&mut scene, 256);
    let sprite = NineSliceSprite::from_texture(texture.clone(), &scene.textures).unwrap();
    assert!(sprite.texture.same_as(&texture));
    assert!(!sprite.accepts_children());
    assert_eq!(sprite.borders.left, 10.0);
    assert!(sprite.trim().is_none());
    let node = scene.create_view(sprite);
    assert_eq!(scene.label(node), Some("NineSliceSprite"));
    assert_eq!(
        scene.global_bounds(node).unwrap(),
        Bounds::new(0.0, 0.0, 256.0, 256.0)
    );
    scene.view_mut::<NineSliceSprite>(node).unwrap().anchor = Point::splat(0.5);
    assert_eq!(
        scene.local_bounds(node).unwrap(),
        Bounds::new(-128.0, -128.0, 128.0, 128.0)
    );
    scene.set_position(node, (10.0, 20.0)).unwrap();
    let sprite = scene.view_mut::<NineSliceSprite>(node).unwrap();
    sprite.set_size(100.0, 200.0);
    assert_eq!((sprite.width, sprite.height), (100.0, 200.0));
    assert_eq!(sprite.anchor, Point::splat(0.5));
    assert_eq!(scene.position(node), Point::new(10.0, 20.0));
    scene
        .view_mut::<NineSliceSprite>(node)
        .unwrap()
        .set_size(200.0, 300.0);
    scene.set_position(node, (50.0, 40.0)).unwrap();
    scene.set_scale(node, (-2.0, 2.0)).unwrap();
    let bounds = scene.global_bounds(node).unwrap().rectangle();
    assert_eq!(bounds, Rectangle::new(-150.0, -260.0, 400.0, 600.0));
    scene.destroy(node).unwrap();
    assert!(scene.textures.contains(texture.source()));
}

#[test]
fn point_tests_include_the_last_edge_and_follow_the_anchor() {
    let texture = image(&mut Scene::new(), 100);
    let mut sprite = NineSliceSprite::new(texture, 200.0, 300.0);
    for point in [(0.0, 0.0), (100.0, 150.0), (200.0, 300.0)] {
        assert!(sprite.contains_point(point.into()));
    }
    for point in [(-1.0, -1.0), (201.0, 301.0)] {
        assert!(!sprite.contains_point(point.into()));
    }
    sprite.anchor = Point::splat(0.5);
    for point in [(0.0, 0.0), (100.0, 150.0), (-1.0, -1.0)] {
        assert!(sprite.contains_point(point.into()));
    }
    assert!(!sprite.contains_point(Point::new(100.5, 150.5)));
    sprite.width = 400.0;
    sprite.height = 600.0;
    assert_eq!(
        sprite.bounds().rectangle(),
        Rectangle::new(-200.0, -300.0, 400.0, 600.0)
    );
}

#[test]
fn a_trimmed_image_has_both_original_and_trimmed_dimensions() {
    let mut scene = Scene::new();
    let texture = image(&mut scene, 80);
    let trim = Rectangle::new(10.0, 10.0, 80.0, 80.0);
    texture.set_frame(TextureFrame {
        orig: Some(Rectangle::new(0.0, 0.0, 100.0, 100.0)),
        trim: Some(trim),
        ..TextureFrame::default()
    });
    let sprite = NineSliceSprite::from_texture(texture.clone(), &scene.textures).unwrap();
    assert_eq!(sprite.trim(), Some(trim));
    assert_eq!((sprite.width, sprite.height), (100.0, 100.0));
    let levels = [0.1, 0.2, 0.8, 0.9];
    assert_eq!(
        sprite.grid(&scene.textures).unwrap().uvs,
        grid(levels, levels)
    );
}

#[test]
fn size_and_resolution_changes_update_the_recorded_uvs() {
    let mut scene = Scene::new();
    let texture = image(&mut scene, 100);
    let source = texture.source();
    let node = scene.create_view(NineSliceSprite::new(texture, 100.0, 100.0));
    let check = |scene: &Scene, u, v| {
        let set = &scene.render_groups().iter().next().unwrap().1.instructions;
        let GeometryRef::Mesh { positions, uvs, .. } = set.element(0).unwrap().geometry else {
            panic!()
        };
        assert_eq!(positions[5], [10.0; 2]);
        assert_eq!(positions[15], [100.0; 2]);
        assert_eq!(uvs[0], [0.0; 2]);
        assert_eq!(uvs[15], [1.0; 2]);
        assert_eq!(uvs[5], [u, v]);
    };
    assert!(update(&mut scene, node));
    check(&scene, 0.1, 0.1);
    scene.textures.resize_target(source, 200, 400).unwrap();
    assert!(!update(&mut scene, node));
    check(&scene, 0.05, 0.025);
    scene.textures.set_resolution(source, 2.0).unwrap();
    assert!(!update(&mut scene, node));
    check(&scene, 0.1, 0.05);
}

#[test]
fn small_panels_scale_corners_uniformly_without_changing_their_uvs() {
    let mut scene = Scene::new();
    let borders = TextureBorders {
        left: 6.0,
        top: 4.0,
        right: 2.0,
        bottom: 8.0,
    };
    let texture = Texture::with_defaults(
        image(&mut scene, 16).source(),
        TextureFrame::default(),
        Some(Point::splat(0.5)),
        Some(borders),
    );
    let mut panel = NineSliceSprite::new(texture, 4.0, 12.0);
    assert_eq!(panel.borders, borders);
    let small = panel.grid(&scene.textures).unwrap();
    assert_eq!(
        small.positions,
        grid([-2.0, 1.0, 1.0, 2.0], [-6.0, -4.0, 2.0, 6.0])
    );
    panel.set_size(100.0, 200.0);
    let large = panel.grid(&scene.textures).unwrap();
    assert_eq!(
        large.positions,
        grid([-50.0, -44.0, 48.0, 50.0], [-100.0, -96.0, 92.0, 100.0])
    );
    assert_eq!(large.uvs, small.uvs);
    assert_eq!(large.uvs[5], [0.375, 0.25]);
}

#[test]
fn atlas_updates_reuse_the_mesh_and_destroyed_sources_stop_drawing() {
    let mut scene = Scene::new();
    let texture = image(&mut scene, 128);
    let node = scene.create_view(NineSliceSprite::new(texture.clone(), 200.0, 200.0));
    assert!(update(&mut scene, node));
    texture.set_frame(TextureFrame {
        frame: Some(Rectangle::new(32.0, 16.0, 64.0, 32.0)),
        orig: Some(Rectangle::new(0.0, 0.0, 64.0, 128.0)),
        trim: Some(Rectangle::new(16.0, 32.0, 32.0, 64.0)),
        rotate: GroupD8::S,
    });
    assert!(!update(&mut scene, node));
    let instructions = &scene.render_groups().iter().next().unwrap().1.instructions;
    let element = instructions.element(0).unwrap();
    assert_eq!(element.texture, Some(texture.source()));
    assert_eq!(element.geometry.vertex_count(), 16);
    assert_eq!(element.geometry.index_count(), 54);
    let GeometryRef::Mesh { uvs, .. } = element.geometry else {
        panic!()
    };
    assert_eq!(uvs[0], [0.75, 0.125]);
    assert_eq!(uvs[15], [0.25, 0.375]);
    let other = image(&mut scene, 16);
    scene.view_mut::<NineSliceSprite>(node).unwrap().texture = other.clone();
    assert!(!update(&mut scene, node));
    scene.textures.destroy(other.source());
    assert!(update(&mut scene, node));
    let instructions = &scene.render_groups().iter().next().unwrap().1.instructions;
    assert_eq!(instructions.element_count(), 0);
    scene.destroy(node).unwrap();
    texture.set_frame(TextureFrame::default());
}

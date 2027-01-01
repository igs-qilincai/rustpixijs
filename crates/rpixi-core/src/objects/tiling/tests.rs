//! Checks from PixiJS v8.24.0 src/scene/sprite-tiling/__tests__/TilingSprite.test.ts
//! (MIT, see THIRD_PARTY_NOTICES.md).

use super::*;
use crate::interface::{ElementRef, FrameInput, NodeId, TextureDescriptor, TextureFrame};
use crate::math::GroupD8;
use crate::scene::Scene;

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn image(scene: &mut Scene, width: u32, height: u32) -> Texture {
    scene
        .textures
        .create_target(TextureDescriptor::new(width, height))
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

fn element(scene: &Scene) -> Option<ElementRef<'_>> {
    scene
        .render_groups()
        .iter()
        .next()
        .unwrap()
        .1
        .instructions
        .element(0)
}

#[test]
fn an_empty_view_can_show_a_texture_and_forget_it() {
    let mut scene = Scene::new();
    let root = scene.create_view(TilingSprite::default());
    let sprite = scene.view::<TilingSprite>(root).unwrap();
    assert!(sprite.texture().is_none());
    assert!(!sprite.accepts_children());
    assert_eq!(sprite.bounds(), Bounds::new(0.0, 0.0, 1.0, 1.0));
    assert_eq!(scene.label(root), Some("TilingSprite"));
    assert!(update(&mut scene, root));
    assert!(element(&scene).is_none());
    let image = image(&mut scene, 256, 256);
    let sprite = scene.view_mut::<TilingSprite>(root).unwrap();
    sprite.set_texture(image.clone());
    assert!(sprite.texture().unwrap().same_as(&image));
    sprite.set_size(100.0, 200.0);
    sprite.anchor = Point::splat(0.5);
    scene.set_position(root, [10.0, 20.0]).unwrap();
    scene.set_round_pixels(root, true).unwrap();
    assert!(update(&mut scene, root));
    let element_ref = element(&scene).unwrap();
    assert_eq!(element_ref.material, MaterialId::DEFAULT);
    assert_eq!(element_ref.texture, Some(image.source()));
    assert_eq!(element_ref.geometry.vertex(0).unwrap().0, [-50.0, -100.0]);
    assert!(scene.round_pixels(root));
    assert_eq!(scene.position(root), Point::new(10.0, 20.0));
    scene
        .view_mut::<TilingSprite>(root)
        .unwrap()
        .clear_texture();
    assert!(update(&mut scene, root));
    assert!(element(&scene).is_none());
    scene.destroy(root).unwrap();
    assert!(scene.textures.contains(image.source()));
}

#[test]
fn bounds_follow_anchor_size_and_node_transform() {
    let mut scene = Scene::new();
    let texture = image(&mut scene, 256, 256);
    let sprite = TilingSprite::from_texture(texture, &scene.textures).unwrap();
    let root = scene.create_view(sprite);
    assert_eq!(
        scene.global_bounds(root).unwrap(),
        Bounds::new(0.0, 0.0, 256.0, 256.0)
    );
    scene.view_mut::<TilingSprite>(root).unwrap().anchor = Point::splat(0.5);
    assert_eq!(
        scene.local_bounds(root).unwrap(),
        Bounds::new(-128.0, -128.0, 128.0, 128.0)
    );
    let sprite = scene.view_mut::<TilingSprite>(root).unwrap();
    sprite.set_size(200.0, 300.0);
    assert!(sprite.contains_point(Point::new(100.0, 150.0)));
    assert!(!sprite.contains_point(Point::new(100.5, 150.5)));
    assert!(sprite.contains_point(Point::new(-1.0, -1.0)));
    scene.set_scale(root, [-2.0, 2.0]).unwrap();
    scene.set_position(root, [50.0, 40.0]).unwrap();
    assert_eq!(
        scene.global_bounds(root).unwrap().rectangle(),
        Rectangle::new(-150.0, -260.0, 400.0, 600.0)
    );
    let sprite = scene.view_mut::<TilingSprite>(root).unwrap();
    sprite.anchor = Point::ZERO;
    assert!(sprite.contains_point(Point::ZERO));
    assert!(sprite.contains_point(Point::new(200.0, 300.0)));
    assert!(!sprite.contains_point(Point::new(201.0, 301.0)));
    assert!(!sprite.contains_point(Point::new(-1.0, -1.0)));
    sprite.set_size(400.0, 600.0);
    assert_eq!((sprite.width, sprite.height), (400.0, 600.0));
}

#[test]
fn a_non_square_sprite_rotates_the_pattern_without_shear() {
    let mut scene = Scene::new();
    let mut sprite = TilingSprite::new(image(&mut scene, 26, 37), 200.0, 100.0);
    sprite.tile_rotation = std::f32::consts::FRAC_PI_4;
    let quad = sprite.quad(&mut scene.textures).unwrap();
    let h = std::f32::consts::FRAC_1_SQRT_2 * 100.0;
    let expected = [
        [0.0, 0.0],
        [2.0 * h / 26.0, -2.0 * h / 37.0],
        [3.0 * h / 26.0, -h / 37.0],
        [h / 26.0, h / 37.0],
    ];
    for (actual, wanted) in quad
        .uvs
        .into_iter()
        .flatten()
        .zip(expected.into_iter().flatten())
    {
        assert!((actual - wanted).abs() < 0.000005, "{actual} != {wanted}");
    }
    sprite.set_texture(image(&mut scene, 64, 64));
    let [_, x, _, y] = sprite.quad(&mut scene.textures).unwrap().uvs;
    assert!((x[0] * y[0] + x[1] * y[1]).abs() < 0.000005);
}

#[test]
fn whole_images_use_source_resolution_and_optional_uv_anchor() {
    let mut scene = Scene::new();
    let texture = image(&mut scene, 20, 20);
    let mut sprite = TilingSprite::new(texture.clone(), 20.0, 40.0);
    sprite.tile_position = Point::new(5.0, 0.0);
    sprite.anchor = Point::splat(0.5);
    let root = scene.create_view(sprite);
    assert!(update(&mut scene, root));
    let first = |scene: &Scene| element(scene).unwrap().geometry.vertex(0).unwrap();
    assert_eq!(first(&scene), ([-10.0, -20.0], [-0.25, 0.0]));
    scene
        .textures
        .set_resolution(texture.source(), 2.0)
        .unwrap();
    assert!(!update(&mut scene, root));
    assert_eq!(first(&scene).1, [-0.5, 0.0]);
    let sprite = scene.view_mut::<TilingSprite>(root).unwrap();
    sprite.apply_anchor_to_texture = true;
    sprite.tile_scale = Point::new(-1.0, 2.0);
    assert!(!update(&mut scene, root));
    assert_eq!(first(&scene), ([-10.0, -20.0], [1.5, -1.0]));
    scene.view_mut::<TilingSprite>(root).unwrap().tile_scale.x = 0.0;
    assert!(update(&mut scene, root));
    assert!(element(&scene).is_none());
}

#[test]
fn switching_to_an_atlas_frame_maps_trim_before_rotation_and_keeps_the_shared_sampler() {
    let mut scene = Scene::new();
    let texture = image(&mut scene, 128, 128);
    let frame = TextureFrame {
        frame: Some(Rectangle::new(32.0, 16.0, 64.0, 32.0)),
        orig: Some(Rectangle::new(0.0, 0.0, 64.0, 128.0)),
        trim: Some(Rectangle::new(16.0, 32.0, 32.0, 64.0)),
        rotate: GroupD8::S,
    };
    texture.set_frame(frame);
    let wrap = |scene: &Scene| {
        scene
            .textures
            .get(texture.source())
            .unwrap()
            .descriptor()
            .style
            .wrap
    };
    let mut sprite = TilingSprite::new(texture.clone(), 128.0, 128.0);
    sprite.anchor = Point::splat(0.5);
    sprite.apply_anchor_to_texture = true;
    sprite.clamp_margin = Some(-0.5);
    sprite.clamp_offset = 1.0;
    let root = scene.create_view(sprite);
    let check_atlas = |scene: &Scene| {
        let element = element(scene).unwrap();
        assert_eq!(element.material, ATLAS_MATERIAL);
        assert_eq!(element.geometry.vertex(0).unwrap().1, [0.0, 0.0]);
        assert_eq!(element.geometry.vertex(2).unwrap().1, [2.0, 1.0]);
        let data: [[f32; 12]; 4] = bytemuck::pod_read_unaligned(element.extras);
        assert_eq!(
            data,
            [[
                0.0,
                0.5,
                -1.0,
                0.0,
                1.0,
                0.0,
                1.0 / 128.0,
                1.0 / 128.0,
                32.5 / 128.0,
                16.5 / 128.0,
                97.5 / 128.0,
                49.5 / 128.0
            ]; 4]
        );
    };
    assert!(update(&mut scene, root));
    check_atlas(&scene);
    assert_eq!(wrap(&scene), [WrapMode::ClampToEdge; 3]);
    texture.set_frame(TextureFrame::default());
    assert!(update(&mut scene, root));
    let plain = element(&scene).unwrap();
    assert_eq!(plain.material, MaterialId::DEFAULT);
    assert!(plain.extras.is_empty());
    assert_eq!(plain.geometry.vertex(0).unwrap().1, [-0.5, -0.5]);
    assert_eq!(wrap(&scene), [WrapMode::Repeat; 3]);
    texture.set_frame(frame);
    assert!(update(&mut scene, root));
    check_atlas(&scene);
    assert_eq!(wrap(&scene), [WrapMode::Repeat; 3]);
    scene.textures.destroy(texture.source());
    assert!(update(&mut scene, root));
    assert!(element(&scene).is_none());
    scene.destroy(root).unwrap();
    texture.set_frame(TextureFrame::default());
}

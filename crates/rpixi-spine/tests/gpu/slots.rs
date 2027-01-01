//! Checks a slot object against the moving outline, including the last slot of the clip.

use rpixi_core::scene::Sprite;
use rpixi_render::wgpu::Backends;
use rpixi_spine::{SlotObjectOptions, Spine, SpineData};

use crate::{Stage, common, on_all_backends};

async fn a_slot_object_follows_a_moving_clip(backend: Backends) {
    let mut stage = Stage::new(backend).await;
    // Transparent pages leave just the node in the slot.
    let pages = vec![
        stage.texture(64, 64, &[[0; 4]; 64 * 64]),
        stage.texture(32, 32, &[[0; 4]; 32 * 32]),
    ];
    let atlas = common::atlas().with_textures(pages).unwrap();
    let data = SpineData::from_json(&common::moving_clip(), &atlas).unwrap();
    let mut spine = Spine::new(&data);
    spine.play(0, "swap", false).unwrap();
    let node = stage.scene.create_view(spine);
    stage.scene.add_child(stage.root, node).unwrap();
    stage.scene.set_position(node, (8.0, 8.0)).unwrap();
    let mut sprite = Sprite::new(stage.texture(16, 16, &[[255; 4]; 16 * 16]));
    sprite.set_anchor((0.5, 0.5).into());
    let child = stage.scene.create(sprite);
    let slot = data.slot("clipped").unwrap();
    Spine::add_slot_object(
        &mut stage.scene,
        node,
        slot,
        child,
        SlotObjectOptions::default(),
    )
    .unwrap();
    for offset in [0, 1] {
        stage
            .scene
            .view_mut::<Spine>(node)
            .unwrap()
            .update(offset as f32);
        let pixels = stage.capture(16, 16).await;
        for (i, pixel) in pixels.iter().enumerate() {
            let (x, y) = (i % 16, i / 16);
            let inside = (4 + offset..12 + offset).contains(&x) && (4..12).contains(&y);
            let expected = if inside { [255.0; 4] } else { [0.0; 4] };
            assert_eq!(pixel, &expected, "({x}, {y}), offset {offset}");
        }
    }
}

on_all_backends!(a_slot_object_follows_a_moving_clip);

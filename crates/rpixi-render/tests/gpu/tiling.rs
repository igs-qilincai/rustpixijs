//! GPU equivalents of PixiJS v8.24.0 src/scene/sprite-tiling/__tests__/TilingSprite.test.ts,
//! including the Canvas checks (MIT, see THIRD_PARTY_NOTICES.md).

use rpixi_core::interface::{
    SamplerStyle, ScaleMode, Texture, TextureDescriptor, TextureFrame, WrapMode,
};
use rpixi_core::math::Point;
use rpixi_core::objects::TilingSprite;
use rpixi_core::shapes::Rectangle;
use rpixi_render::wgpu::Backends;

use crate::harness::{on_all_backends, pixel};
use crate::random::replace_device;
use crate::world::World;

fn frame(x: f32, width: f32) -> TextureFrame {
    TextureFrame {
        frame: Some(Rectangle::new(x, 0.0, width, 1.0)),
        ..TextureFrame::default()
    }
}

async fn tiling_alpha_and_tint(backend: Backends) {
    let mut world = World::new(backend).await;
    for (i, (alpha, tint)) in [(0, 255), (128, 255), (255, 255), (255, 128)]
        .into_iter()
        .enumerate()
    {
        let pixels = [[255, 0, 0, 255], [32, 64, 96, alpha], [255, 0, 0, 255]].concat();
        let source = world
            .scene
            .textures
            .create(TextureDescriptor::new(3, 1), pixels)
            .unwrap();
        let texture = Texture::new(source, frame(1.0, 1.0));
        let sprite = world
            .scene
            .create_view(TilingSprite::new(texture, 2.0, 2.0));
        world
            .scene
            .set_position(sprite, [i as f32 * 2.0, 0.0])
            .unwrap();
        world.scene.set_tint(sprite, [tint; 3]).unwrap();
        world.scene.add_child(world.root, sprite).unwrap();
    }
    let image = world.capture(8, 2).await;
    let expected = [
        [0; 4],
        [32, 64, 96, 128],
        [32, 64, 96, 255],
        [16, 32, 48, 255],
    ];
    for (i, color) in expected.into_iter().enumerate() {
        assert_eq!(pixel(&image, i as u32 * 2 + 1, 1), color);
    }
}

async fn tiling_whole_source_and_atlas_share_a_sampler_after_recovery(backend: Backends) {
    let mut world = World::new(backend).await;
    let colors = [
        [255, 0, 0, 255],
        [0, 255, 0, 255],
        [0, 0, 255, 255],
        [255, 255, 0, 255],
    ];
    let source = world
        .scene
        .textures
        .create(TextureDescriptor::new(4, 1), colors.concat())
        .unwrap();
    let atlas = Texture::new(source, frame(1.0, 2.0));
    let mut sprite = TilingSprite::new(atlas.clone(), 8.0, 1.0);
    sprite.clamp_margin = Some(0.5);
    sprite.tile_scale = Point::new(2.0, 1.0);
    let first = world.scene.create_view(sprite);
    world.scene.add_child(world.root, first).unwrap();
    let before = world.capture(8, 2).await;
    let second = world.scene.create_view(TilingSprite::new(source, 8.0, 1.0));
    world.scene.set_position(second, [0.0, 1.0]).unwrap();
    world.scene.add_child(world.root, second).unwrap();
    let after = world.capture(8, 2).await;
    for x in 0..8 {
        assert_eq!(pixel(&after, x, 0), pixel(&before, x, 0));
        assert_eq!(pixel(&after, x, 1), colors[x as usize % 4]);
    }
    for x in [0, 4] {
        assert_eq!(pixel(&after, x, 0), colors[1]);
        assert_eq!(pixel(&after, x + 3, 0), colors[2]);
    }
    replace_device(&mut world, 2).await;
    assert_eq!(after.pixels, world.capture(8, 2).await.pixels);
    world
        .scene
        .view_mut::<TilingSprite>(second)
        .unwrap()
        .set_texture(atlas);
    let replaced = world.capture(8, 2).await;
    for x in 0..8 {
        assert_eq!(pixel(&replaced, x, 1), colors[1 + x as usize % 2]);
    }
    world.scene.destroy(first).unwrap();
    world.scene.destroy(second).unwrap();
    assert_eq!(world.capture(8, 2).await.pixels, vec![0; 8 * 2 * 4]);
}

async fn tiling_position_at_double_resolution(backend: Backends) {
    let mut world = World::new(backend).await;
    let mut descriptor = TextureDescriptor::new(20, 20);
    descriptor.resolution = 2.0;
    descriptor.style = SamplerStyle::new(WrapMode::ClampToEdge, ScaleMode::Nearest);
    let red = [255, 0, 0, 255];
    let blue = [0, 0, 255, 255];
    let pixels = (0..400)
        .flat_map(|i| if i % 20 < 10 { red } else { blue })
        .collect();
    let source = world.scene.textures.create(descriptor, pixels).unwrap();
    let mut sprite = TilingSprite::new(source, 20.0, 20.0);
    sprite.tile_position.x = 5.0;
    let sprite = world.scene.create_view(sprite);
    world.scene.add_child(world.root, sprite).unwrap();
    world.scene.set_scale(sprite, [2.0, 2.0]).unwrap();
    let image = world.capture(40, 40).await;
    for x in 0..40 {
        assert_eq!(pixel(&image, x, 0), if x % 20 < 10 { blue } else { red });
    }
}

on_all_backends!(
    tiling_alpha_and_tint,
    tiling_whole_source_and_atlas_share_a_sampler_after_recovery,
    tiling_position_at_double_resolution,
);

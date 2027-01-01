//! GPU equivalents of PixiJS v8.24.0 src/scene/sprite-tiling/__tests__/TilingSprite.test.ts,
//! including the Canvas checks (MIT, see THIRD_PARTY_NOTICES.md).

use rpixi_core::interface::{
    Backend, Renderer, SamplerStyle, ScaleMode, Texture, TextureDescriptor, TextureFrame, WrapMode,
};
use rpixi_core::math::Point;
use rpixi_core::objects::TilingSprite;
use rpixi_core::shapes::Rectangle;
use rpixi_render::RendererOptions;
use rpixi_render::wgpu::Backends;

use crate::harness::{image, on_all_backends, options, pixel};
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

/// PixiJS src/scene/__tests__/roundPixels.test.ts, on the whole image and atlas paths.
async fn tiling_pixel_edges_and_cleanup(backend: Backends) {
    let mut capture = image(8, 8);
    capture.antialias = true;
    for forced in [false, true] {
        let mut world = World::with(RendererOptions {
            round_pixels: forced,
            ..options(backend)
        })
        .await;
        let descriptor = || TextureDescriptor::new(4, 1);
        let keep = world
            .scene
            .textures
            .create(descriptor(), vec![255; 16])
            .unwrap();
        // Keep both materials warm. No per-sprite resources should remain.
        for (x, texture) in [
            (6.0, Texture::from(keep)),
            (7.0, Texture::new(keep, frame(1.0, 2.0))),
        ] {
            let tile = world
                .scene
                .create_view(TilingSprite::new(texture, 1.0, 1.0));
            world.scene.add_child(world.root, tile).unwrap();
            world.scene.set_position(tile, (x, 0.0)).unwrap();
        }
        let before = world.capture_with(&capture).await;
        let baseline = world.renderer.stats();
        let (buffers, textures) = (baseline.live_buffers, baseline.live_textures);
        let source = world
            .scene
            .textures
            .create(descriptor(), vec![255; 16])
            .unwrap();
        let node = world.scene.create_view(TilingSprite::new(source, 5.0, 8.0));
        world.scene.add_child(world.root, node).unwrap();
        world.scene.set_position(node, (0.45, 0.0)).unwrap();
        assert!(!world.scene.round_pixels(node));
        for atlas in [false, true] {
            if atlas {
                let tile = world.scene.view_mut::<TilingSprite>(node).unwrap();
                tile.set_texture(Texture::new(source, frame(1.0, 2.0)));
            }
            for round in [false, true] {
                world.scene.set_round_pixels(node, round).unwrap();
                let picture = world.capture_with(&capture).await;
                let alpha = pixel(&picture, 0, 4)[3];
                assert_eq!(
                    alpha == 255,
                    forced || round,
                    "{atlas} {forced} {round} {alpha}"
                );
                assert!(alpha > 0);
            }
        }
        assert_eq!(world.renderer.stats().live_textures, textures + 1);
        world.scene.destroy(node).unwrap();
        assert!(world.scene.textures.destroy(source));
        assert_eq!(world.capture_with(&capture).await, before);
        let after = world.renderer.stats();
        assert_eq!(after.live_buffers, buffers);
        assert_eq!(after.live_textures, textures);
    }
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

async fn tiling_offset_and_mip_bias_are_local_to_each_view(backend: Backends) {
    let mut world = World::new(backend).await;
    let descriptor = TextureDescriptor {
        mip_level_count: 2,
        style: SamplerStyle::new(WrapMode::ClampToEdge, ScaleMode::Nearest),
        ..TextureDescriptor::new(32, 16)
    };
    let stripe = |x: u8| [x * 7, 0, 0, 255];
    let level_one = [0, 255, 0, 255];
    let base = (0..32 * 16).flat_map(|i| stripe((i % 32) as u8)).collect();
    let source = world
        .scene
        .textures
        .create_with_mipmaps(descriptor, vec![base, level_one.repeat(16 * 8)])
        .unwrap();
    let texture = Texture::new(
        source,
        TextureFrame {
            frame: Some(Rectangle::new(8.0, 4.0, 16.0, 8.0)),
            ..TextureFrame::default()
        },
    );
    let mut shifted = TilingSprite::new(texture.clone(), 32.0, 8.0);
    shifted.clamp_margin = Some(1.5);
    shifted.clamp_offset = 2.0;
    let a = world.scene.create_view(shifted);
    let b = world
        .scene
        .create_view(TilingSprite::new(texture, 32.0, 8.0));
    world.scene.set_position(b, [0.0, 8.0]).unwrap();
    world.scene.add_child(world.root, a).unwrap();
    world.scene.add_child(world.root, b).unwrap();
    let shown = world.capture(32, 16).await;
    let gl = matches!(world.renderer.info().backend, Backend::WebGl2 | Backend::Gl);
    // At the offset seam, the two neighboring pixels read x = 24.5 and x = 11.5
    // (clamped from 9.5). The jump in the derivative selects the green mip except
    // on the side where PixiJS applies the -32 bias. WGSL and GLSL disagree there.
    for x in [0, 16] {
        assert_eq!(pixel(&shown, x, 4), if gl { level_one } else { stripe(24) });
        assert_eq!(
            pixel(&shown, x + 1, 4),
            if gl { stripe(11) } else { level_one }
        );
        assert_eq!(pixel(&shown, x + 2, 4), stripe(11));
        assert_eq!(pixel(&shown, x + 15, 4), stripe(23));
    }
    for x in 0..32 {
        assert_eq!(pixel(&shown, x, 12), stripe(8 + (x % 16) as u8));
    }
    let sprite = world.scene.view_mut::<TilingSprite>(a).unwrap();
    sprite.clamp_margin = None;
    sprite.clamp_offset = 0.0;
    let reset = world.capture(32, 16).await;
    for x in 0..32 {
        assert_eq!(pixel(&reset, x, 4), pixel(&shown, x, 12));
        assert_eq!(pixel(&reset, x, 12), pixel(&shown, x, 12));
    }
}

on_all_backends!(
    tiling_pixel_edges_and_cleanup,
    tiling_offset_and_mip_bias_are_local_to_each_view,
    tiling_alpha_and_tint,
    tiling_whole_source_and_atlas_share_a_sampler_after_recovery,
    tiling_position_at_double_resolution,
);

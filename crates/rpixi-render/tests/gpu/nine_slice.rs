//! Checks from PixiJS v8.24.0 src/scene/sprite-nine-slice/__tests__/CanvasNineSliceSpritePipe.test.ts
//! on the GPU backends (MIT, see THIRD_PARTY_NOTICES.md).

use rpixi_core::interface::{TextureBorders, TextureDescriptor};
use rpixi_core::objects::NineSliceSprite;
use rpixi_render::wgpu::Backends;

use crate::harness::{on_all_backends, pixel};
use crate::random::replace_device;
use crate::world::World;

async fn nine_slice_borders_and_recovery(backend: Backends) {
    let mut world = World::new(backend).await;
    let colors = [
        [255, 0, 0, 255],
        [0, 255, 0, 255],
        [0, 0, 255, 255],
        [255, 255, 0, 255],
    ];
    let pixels = (0..3600)
        .flat_map(|i| colors[(i % 60) / 30 + (i / 1800) * 2])
        .collect();
    let source = world
        .scene
        .textures
        .create(TextureDescriptor::new(60, 60), pixels)
        .unwrap();
    let node = world
        .scene
        .create_view(NineSliceSprite::new(source, 128.0, 128.0));
    world.scene.add_child(world.root, node).unwrap();
    for edge in [30.0, 40.0] {
        let panel = world.scene.view_mut::<NineSliceSprite>(node).unwrap();
        panel.borders = TextureBorders {
            left: edge,
            top: edge,
            right: edge,
            bottom: edge,
        };
        let image = world.capture(128, 128).await;
        for ((x, y), expected) in [(10, 10), (118, 10), (10, 118), (118, 118)]
            .into_iter()
            .zip(colors)
        {
            assert_eq!(pixel(&image, x, y), expected);
        }
        for (x, y) in [(64, 10), (10, 64), (64, 64)] {
            assert_eq!(pixel(&image, x, y)[3], 255);
        }
        if edge == 30.0 {
            replace_device(&mut world, 2).await;
            assert_eq!(image.pixels, world.capture(128, 128).await.pixels);
        }
    }
    world
        .scene
        .view_mut::<NineSliceSprite>(node)
        .unwrap()
        .borders = TextureBorders {
        left: 10.0,
        top: 10.0,
        right: 10.0,
        bottom: 10.0,
    };
    for size in [0.0, -50.0] {
        let panel = world.scene.view_mut::<NineSliceSprite>(node).unwrap();
        panel.set_size(size, size);
        let image = world.capture(128, 128).await;
        assert_eq!(pixel(&image, 0, 0), [0; 4]);
        assert_eq!(pixel(&image, 5, 5), [0; 4]);
    }
}

on_all_backends!(nine_slice_borders_and_recovery);

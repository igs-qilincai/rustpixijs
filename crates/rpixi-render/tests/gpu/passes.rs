//! More passes than Metal takes in a single submission.

use rpixi_core::interface::{BlendMode, TextureDescriptor, TextureId, TextureRegion, TextureShape};
use rpixi_core::scene::Sprite;
use rpixi_render::filter::AlphaFilter;
use rpixi_render::wgpu::Backends;

use crate::harness::*;
use crate::world::World;

/// wgpu needs at least two command buffers for each pass, and cannot have more of them that were not submitted.
const TOO_MANY: u32 = 4096 / 2;

/// Differs for all numbers below 4096, also if it is halved.
const fn color(index: u32) -> [u8; 4] {
    [
        (index % 16 * 16) as u8,
        (index / 16 % 16 * 16) as u8,
        (index / 256 * 16) as u8,
        255,
    ]
}

/// One pixel for each effect. Every other one reads what is behind it, which takes a copy between two passes.
async fn frames_can_have_any_number_of_passes(backends: Backends) {
    let mut world = World::new(backends).await;
    let (width, height) = (50, 40);
    let root = world.root;
    world.rect(root, [0.0, 0.0, 50.0, 40.0], 0);
    for index in 0..width * height {
        let area = [(index % width) as f32, (index / width) as f32, 1.0, 1.0];
        let [r, g, b, _] = color(index);
        let node = world.rect(root, area, u32::from_be_bytes([0, r, g, b]));
        if index % 2 == 0 {
            world.filter(node, [AlphaFilter::new(0.5).filter()]);
        } else {
            world.scene.set_blend(node, BlendMode::Difference).unwrap();
        }
    }
    for antialias in [false, true] {
        let mut options = image(width, height);
        options.antialias = antialias;
        let picture = world.capture_with(&options).await;
        for index in 0..width * height {
            let [r, g, b, _] = color(index);
            let expected = if index % 2 == 0 {
                [r / 2, g / 2, b / 2, 255]
            } else {
                [r, g, b, 255]
            };
            assert_near(pixel(&picture, index % width, index / width), expected, 1);
        }
        assert!(world.renderer.stats().passes > 2 * TOO_MANY);
    }
}

const WIDTH: u32 = 128;
const LEVELS: u32 = 8;

async fn any_number_of_textures_can_get_mipmaps(backends: Backends) {
    let mut world = World::new(backends).await;
    let count = TOO_MANY / (LEVELS - 1) + 100;
    for index in 0..count {
        let descriptor = TextureDescriptor {
            mip_level_count: LEVELS,
            generate_mipmaps: true,
            ..TextureDescriptor::new(WIDTH, 1)
        };
        let pixels = [color(index)].repeat(WIDTH as usize).into_flattened();
        let texture = world.scene.textures.create(descriptor, pixels).unwrap();
        let sprite = world.add(world.root, Sprite::new(texture));
        world
            .scene
            .set_position(sprite, [index as f32, 0.0])
            .unwrap();
        // So small that only the last level is visible.
        let scale = 1.0 / WIDTH as f32;
        world.scene.set_scale(sprite, [scale, 1.0]).unwrap();
    }
    let picture = world.capture(count, 1).await;
    for index in 0..count {
        assert_near(pixel(&picture, index, 0), color(index), 0);
    }
}

async fn any_number_of_layers_can_get_mipmaps(backends: Backends) {
    let mut world = World::new(backends).await;
    let (width, layers, mip_level_count) = (2048, 256, 12);
    assert!(layers * (mip_level_count - 1) > TOO_MANY);
    let descriptor = TextureDescriptor {
        shape: TextureShape::D2Array { layers },
        mip_level_count,
        generate_mipmaps: true,
        ..TextureDescriptor::new(width, 1)
    };
    let pixels = (0..layers).flat_map(|layer| [color(layer)].repeat(width as usize));
    let pixels = pixels.collect::<Vec<_>>().into_flattened();
    let id: TextureId = world.scene.textures.create(descriptor, pixels).unwrap();
    for layer in [0, layers / 2, layers - 1] {
        let last = TextureRegion {
            mip_level: mip_level_count - 1,
            layer,
            x: 0,
            y: 0,
            width: 1,
            height: 1,
        };
        let library = &world.scene.textures;
        let read = world
            .renderer
            .read_texture(library, id, Some(last), TIMEOUT);
        assert_near(pixel(&read.await.unwrap(), 0, 0), color(layer), 0);
    }
}

on_all_backends!(
    frames_can_have_any_number_of_passes,
    any_number_of_textures_can_get_mipmaps,
    any_number_of_layers_can_get_mipmaps,
);

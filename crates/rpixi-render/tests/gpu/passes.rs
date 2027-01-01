//! More passes than Metal takes in a single submission.

use rpixi_core::interface::{
    BlendMode, CacheOptions, TextureDescriptor, TextureId, TextureRegion, TextureShape,
};
use rpixi_core::scene::Sprite;
use rpixi_render::filter::{AlphaFilter, BlurFilter, ColorMatrixFilter};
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
        assert!(world.renderer.stats().passes > TOO_MANY);
    }
}

/// All of them belong to one node. Half of them make everything brighter again.
async fn nodes_can_have_any_number_of_filters(backends: Backends) {
    let mut world = World::new(backends).await;
    let node = world.rect(world.root, [0.0, 0.0, 4.0, 4.0], 0x80ff00);
    let count = TOO_MANY + 100;
    let filters = (0..count).map(|index| {
        let filter = ColorMatrixFilter::new();
        filter.brightness(if index % 2 == 0 { 0.5 } else { 2.0 }, false);
        filter.filter()
    });
    world.filter(node, filters);
    let picture = world.capture(4, 4).await;
    assert!(world.renderer.stats().passes > count);
    assert_near(pixel(&picture, 1, 1), [128, 255, 0, 255], 1);
}

/// One filter can exceed the limit before the renderer gets back to the list of filters.
async fn a_single_blur_can_have_many_passes(backends: Backends) {
    let mut world = World::new(backends).await;
    let node = world.rect(world.root, [0.0, 0.0, 4.0, 4.0], 0xff0000);
    let blur = BlurFilter::new(1.0);
    blur.set_quality(1100);
    blur.set_repeat_edge_pixels(true);
    world.filter(node, [blur.filter()]);
    let picture = world.capture(4, 4).await;
    assert!(world.renderer.stats().passes > 2 * blur.quality());
    assert_near(pixel(&picture, 1, 1), RED, 1);
}

/// None of these passes belongs to a filter.
async fn any_number_of_nodes_can_be_cached(backends: Backends) {
    let mut world = World::new(backends).await;
    let (width, height) = (50, 45);
    assert!(width * height > TOO_MANY);
    for index in 0..width * height {
        let area = [(index % width) as f32, (index / width) as f32, 1.0, 1.0];
        let [r, g, b, _] = color(index);
        let node = world.rect(world.root, area, u32::from_be_bytes([0, r, g, b]));
        let options = CacheOptions::default();
        world.scene.set_cache(node, Some(options)).unwrap();
    }
    let picture = world.capture(width, height).await;
    assert!(world.renderer.stats().passes > TOO_MANY);
    for index in 0..width * height {
        let shown = pixel(&picture, index % width, index / width);
        assert_near(shown, color(index), 0);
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
    nodes_can_have_any_number_of_filters,
    a_single_blur_can_have_many_passes,
    any_number_of_nodes_can_be_cached,
    any_number_of_textures_can_get_mipmaps,
    #[ignore_webgl2 = "wgpu on WebGL2 cannot sample a layer of a D2Array through a D2 view"]
    any_number_of_layers_can_get_mipmaps,
);

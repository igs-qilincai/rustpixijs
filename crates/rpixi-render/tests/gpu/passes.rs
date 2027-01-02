//! Pass counts, ordering and frames that need several submissions.

use std::rc::Rc;

use rpixi_core::graphics::Graphics;
use rpixi_core::interface::{
    BlendMode, CacheOptions, Filter, FilterProgram, Mask, NodeId, Shader, TextureDescriptor,
    TextureId, TextureRegion, TextureShape,
};
use rpixi_core::scene::Sprite;
use rpixi_render::RendererOptions;
use rpixi_render::filter::{AlphaFilter, BlurFilter, ColorMatrixFilter, fragment_source};
use rpixi_render::registry::ManualClock;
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

fn tile(world: &mut World, parent: NodeId, white: TextureId, tint: [u8; 4], x: u32) -> NodeId {
    let sprite = world.add(parent, Sprite::new(white));
    let [r, g, b, _] = tint;
    world.scene.set_tint(sprite, [r, g, b]).unwrap();
    world.scene.set_scale(sprite, [16.0, 16.0]).unwrap();
    world.scene.set_position(sprite, [x as f32, 0.0]).unwrap();
    sprite
}

/// The solid red sprite after each blend supplies the backdrop for the next one.
async fn normal_draws_after_advanced_blends(backends: Backends) {
    let mut world = World::new(backends).await;
    let root = world.root;
    let white = texture(&mut world.scene.textures, 1, &[WHITE]);
    let count = 10;
    tile(&mut world, root, white, RED, 0);
    for i in 0..count {
        let sprite = tile(&mut world, root, white, WHITE, i * 16);
        world
            .scene
            .set_blend(sprite, BlendMode::Difference)
            .unwrap();
        tile(&mut world, root, white, RED, (i + 1) * 16);
    }
    for antialias in [false, true] {
        let mut options = image((count + 1) * 16, 16);
        options.antialias = antialias;
        let picture = world.capture_with(&options).await;
        let stats = world.renderer.stats();
        assert_eq!(
            (stats.passes, stats.draw_calls),
            (2 * count + 1, 3 * count + 1)
        );
        for i in 0..count {
            assert_eq!(pixel(&picture, i * 16 + 8, 8), [0, 255, 255, 255]);
        }
        assert_eq!(pixel(&picture, count * 16 + 8, 8), RED);
    }
}

/// Every result is drawn through a stencil. Restoring the stencil and drawing the
/// next circle must use the right reference even when the last filter was blurred.
async fn stencil_draws_after_stacked_filters(backends: Backends) {
    let mut world = World::new(backends).await;
    let white = texture(&mut world.scene.textures, 1, &[WHITE]);
    let count = 10;
    let blur = BlurFilter::new(1.0);
    blur.set_repeat_edge_pixels(true);
    for i in 0..count {
        let group = world.container(world.root, (i * 16) as f32, 0.0);
        tile(&mut world, group, white, color(i + 1), 0);
        world.filter(group, [ColorMatrixFilter::new().filter(), blur.filter()]);
        let shape = Graphics::new();
        shape.circle(8.0, 8.0, 6.0).fill(0xffffff);
        let circle = world.add(group, shape);
        world
            .scene
            .set_mask(group, Some(Mask::new(circle)))
            .unwrap();
    }
    for antialias in [false, true] {
        let mut options = image(count * 16, 16);
        options.antialias = antialias;
        let picture = world.capture_with(&options).await;
        let stats = world.renderer.stats();
        assert_eq!(
            (stats.passes, stats.draw_calls),
            (10 * count + 1, 12 * count)
        );
        for i in 0..count {
            assert_near(pixel(&picture, i * 16 + 8, 8), color(i + 1), 2);
            assert_eq!(pixel(&picture, i * 16 + 1, 1), [0; 4]);
        }
    }
}

/// The colors distinguish all sources. Reusing any texture while its result
/// still needs it would replace a tile with the wrong color.
async fn adjacent_filters(backends: Backends, blurred: bool) {
    let mut world = World::new(backends).await;
    let root = world.root;
    let count = 33;
    let white = texture(&mut world.scene.textures, 1, &[WHITE]);
    let blur = BlurFilter::new(1.0);
    blur.set_repeat_edge_pixels(true);
    for i in 0..count {
        let node = tile(&mut world, root, white, color(i + 1), 16 * i);
        let filter = if blurred {
            blur.filter()
        } else {
            ColorMatrixFilter::new().filter()
        };
        world.filter(node, [filter]);
    }
    let target = world.target(16 * count, 16);
    let draws = count * if blurred { 9 } else { 2 };
    let mut live = None;
    for _ in 0..2 {
        world.render_to(target).unwrap();
        let stats = world.renderer.stats();
        let passes = 1 + draws - count + count.div_ceil(16);
        assert_eq!((stats.passes, stats.draw_calls), (passes, draws));
        assert_eq!(
            stats.live_textures,
            *live.get_or_insert(stats.live_textures)
        );
        let picture = world.read(target).await;
        for i in 0..count {
            assert_near(pixel(&picture, i * 16 + 8, 8), color(i + 1), 2);
        }
    }
}

async fn adjacent_color_filters(backends: Backends) {
    adjacent_filters(backends, false).await;
}

async fn adjacent_blur_filters(backends: Backends) {
    adjacent_filters(backends, true).await;
}

/// Translucent colors must stay on top of the earlier draws in their batch
/// and under the next batch, including when the last pass has to resolve.
async fn overlapping_filter_batches(backends: Backends) {
    let mut world = World::new(backends).await;
    let root = world.root;
    let white = texture(&mut world.scene.textures, 1, &[WHITE]);
    for i in 0..17 {
        let (tint, alpha) = match i {
            15 => (GREEN, 0.5),
            16 => (BLUE, 0.5),
            _ => (RED, 1.0),
        };
        let node = tile(&mut world, root, white, tint, 0);
        world.filter(node, [AlphaFilter::new(alpha).filter()]);
    }
    for antialias in [false, true] {
        let mut options = image(16, 16);
        options.antialias = antialias;
        let picture = world.capture_with(&options).await;
        let stats = world.renderer.stats();
        assert_eq!((stats.passes, stats.draw_calls), (20, 34));
        assert_near(pixel(&picture, 8, 8), [64, 64, 128, 255], 1);
    }
}

/// Fail halfway through a batch with three different allocation sizes. Retrying
/// the bad filter and repairing it must both give the pool its inputs back.
async fn failed_filter_batch_releases_inputs(backends: Backends) {
    let mut world = World::new(backends).await;
    let root = world.root;
    let white = texture(&mut world.scene.textures, 1, &[WHITE]);
    let mut nodes = Vec::new();
    let valid = || AlphaFilter::new(1.0).filter();
    for i in 0..17 {
        let node = tile(&mut world, root, white, color(i + 1), i * 32);
        world
            .scene
            .set_scale(node, [(8 << (i % 3)) as f32, 16.])
            .unwrap();
        world.filter(node, [valid()]);
        nodes.push(node);
    }
    let bad = Shader::new(fragment_source(
        "missing uniform",
        "
        struct Look { color: vec4f }
        @group(1) @binding(0) var<uniform> look: Look;
        @fragment fn mainFragment(@location(0) uv: vec2f) -> @location(0) vec4f {
            return textureSample(uTexture, uSampler, uv) * look.color;
        }
    ",
    ));
    let target = world.target(17 * 32, 16);
    let mut live = None;
    for _ in 0..3 {
        world.filter(nodes[8], [Filter::new(FilterProgram::Shader(bad.clone()))]);
        let error = world.render_to(target).unwrap_err().to_string();
        assert!(error.contains("nothing was given for `look`"), "{error}");
        world.filter(nodes[8], [valid()]);
        world.render_to(target).unwrap();
        let stats = world.renderer.stats();
        assert_eq!((stats.passes, stats.draw_calls), (20, 34));
        assert_eq!(
            stats.live_textures,
            *live.get_or_insert(stats.live_textures)
        );
        let picture = world.read(target).await;
        for i in 0..17 {
            assert_near(pixel(&picture, i * 32 + 4, 8), color(i + 1), 1);
        }
    }
}

/// Replaying sizes already in the pool should not allocate more copies.
async fn filter_sizes_reach_a_steady_peak(backends: Backends) {
    let mut world = World::new(backends).await;
    let root = world.root;
    let white = texture(&mut world.scene.textures, 1, &[WHITE]);
    let mut nodes = Vec::new();
    for i in 0..17 {
        let node = tile(&mut world, root, white, color(i + 1), 0);
        world.filter(node, [AlphaFilter::new(1.0).filter()]);
        nodes.push(node);
    }
    let target = world.target(64, 16);
    let mut peak = None;
    for _ in 0..3 {
        let mut live = Vec::new();
        for width in [8, 16, 32, 64] {
            for &node in &nodes {
                world.scene.set_scale(node, [width as f32, 16.]).unwrap();
            }
            world.render_to(target).unwrap();
            live.push(world.renderer.stats().live_textures);
            let picture = world.read(target).await;
            assert_near(pixel(&picture, width - 1, 8), color(17), 1);
            if width < 64 {
                assert_eq!(pixel(&picture, width, 8), [0; 4]);
            }
        }
        println!("Live textures after drawing widths 8, 16, 32, 64: {live:?}");
        let last = live[3];
        if let Some(expected) = peak {
            assert_eq!(live, [expected; 4]);
        }
        peak = Some(last);
    }
}

/// Fifteen extra full-size inputs and two half-size ones use the entire
/// budget. Another size has to composite immediately, until collection.
async fn filter_batch_budget_follows_pool_collection(backends: Backends) {
    let clock = ManualClock::default();
    let mut world = World::with(RendererOptions {
        clock: Rc::new(clock.clone()),
        max_idle_ms: Some(1.0),
        ..options(backends)
    })
    .await;
    world.renderer.set_gc_enabled(false);
    let root = world.root;
    let white = texture(&mut world.scene.textures, 1, &[WHITE]);
    let mut nodes = Vec::new();
    for i in 0..17 {
        let (tint, alpha) = match i {
            15 => (GREEN, 0.5),
            16 => (BLUE, 0.5),
            _ => (RED, 1.0),
        };
        let node = tile(&mut world, root, white, tint, 0);
        world.filter(node, [AlphaFilter::new(alpha).filter()]);
        nodes.push(node);
    }
    let target = world.target(1024, 256);
    let draw = |world: &mut World, width, height, composites: u32| {
        for &node in &nodes {
            world.scene.set_scale(node, [width, height]).unwrap();
        }
        world.render_to(target).unwrap();
        let stats = world.renderer.stats();
        assert_eq!((stats.passes, stats.draw_calls), (18 + composites, 34));
        stats.live_textures
    };
    let a = draw(&mut world, 1024., 256., 2);
    let b = draw(&mut world, 512., 256., 6);
    assert_eq!(b, a + 3);
    let full = draw(&mut world, 16., 16., 17);
    assert_eq!(full, b + 1);
    assert_near(
        pixel(&world.read(target).await, 8, 8),
        [64, 64, 128, 255],
        1,
    );
    world.renderer.collect_garbage();
    assert_eq!(draw(&mut world, 16., 16., 17), full);
    clock.advance(1.);
    draw(&mut world, 16., 16., 17);
    world.renderer.collect_garbage();
    assert_eq!(draw(&mut world, 16., 16., 2), a);
    assert_near(
        pixel(&world.read(target).await, 8, 8),
        [64, 64, 128, 255],
        1,
    );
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
    normal_draws_after_advanced_blends,
    stencil_draws_after_stacked_filters,
    adjacent_color_filters,
    adjacent_blur_filters,
    overlapping_filter_batches,
    failed_filter_batch_releases_inputs,
    filter_sizes_reach_a_steady_peak,
    filter_batch_budget_follows_pool_collection,
    frames_can_have_any_number_of_passes,
    nodes_can_have_any_number_of_filters,
    a_single_blur_can_have_many_passes,
    any_number_of_nodes_can_be_cached,
    any_number_of_textures_can_get_mipmaps,
    #[ignore_webgl2 = "wgpu on WebGL2 cannot sample a layer of a D2Array through a D2 view"]
    any_number_of_layers_can_get_mipmaps,
);

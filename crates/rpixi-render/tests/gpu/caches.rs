//! Nodes with `cacheAsTexture` in scenes: when their texture is drawn again, and what is in it. How it is made is tested
//! in `groups`.

use std::f32::consts::FRAC_PI_2;

use rpixi_core::interface::{BlendMode, CacheOptions, FilterResolution, NodeId, ScaleMode};
use rpixi_core::scene::{RenderLayer, Scene, Sprite};
use rpixi_render::RendererOptions;
use rpixi_render::filter::{AlphaFilter, BlurFilter, blend_filter};
use rpixi_render::wgpu::Backends;

use crate::harness::*;
use crate::world::World;

fn cache(scene: &mut Scene, node: NodeId, options: CacheOptions) {
    scene.set_cache(node, Some(options)).unwrap();
}

/// Ported from PixiJS v8.24.0 src/scene/container/__tests__/RenderGroupSystem.test.ts.
async fn cached_containers_can_move(backend: Backends) {
    let mut world = World::new(backend).await;
    for _ in 0..5 {
        world.rect(world.root, [0.0, 0.0, 1.0, 1.0], 0xffffff);
    }
    let cached = world.container(world.root, 4.0, 4.0);
    world.rect(cached, [0.0, 0.0, 8.0, 8.0], 0xff0000);
    cache(&mut world.scene, cached, CacheOptions::default());
    let target = world.target(32, 32);
    world.render_to(target).unwrap();
    assert_eq!(pixel(&world.read(target).await, 8, 8), RED);
    world.scene.set_position(cached, [20.0, 20.0]).unwrap();
    world.render_to(target).unwrap();
    let shown = world.read(target).await;
    assert_eq!(pixel(&shown, 24, 24), RED);
    assert_eq!(pixel(&shown, 8, 8), [0; 4]);
}

async fn caches_are_sampled_as_asked(backend: Backends) {
    let mut world = World::new(backend).await;
    let cached = world.container(world.root, 0.0, 0.0);
    let halves = [
        ([0.0, 0.0, 1.0, 1.0], 0xff0000),
        ([1.0, 0.0, 1.0, 1.0], 0x0000ff),
    ];
    world.rects(cached, &halves);
    world.scene.set_scale(cached, [4.0, 4.0]).unwrap();
    for scale_mode in [ScaleMode::Nearest, ScaleMode::Linear, ScaleMode::Nearest] {
        let options = CacheOptions {
            scale_mode,
            ..CacheOptions::default()
        };
        cache(&mut world.scene, cached, options);
        let shown = world.capture(8, 4).await;
        if scale_mode == ScaleMode::Nearest {
            assert_eq!(rows(&shown)[1], "RRRRBBBB");
        } else {
            assert_eq!(rows(&shown)[1], "RR????BB");
        }
    }
}

/// The edges of a turned square are smooth if the options say so, whatever the renderer does with everything else.
async fn caches_have_their_own_antialiasing(backend: Backends) {
    for antialias in [false, true] {
        let mut world = World::new(backend).await;
        let cached = world.container(world.root, 8.0, 0.0);
        let square = world.rect(cached, [0.0, 0.0, 8.0, 8.0], 0xff0000);
        world.scene.set_angle(square, 30.0).unwrap();
        let options = CacheOptions {
            antialias: Some(antialias),
            scale_mode: ScaleMode::Nearest,
            ..CacheOptions::default()
        };
        cache(&mut world.scene, cached, options);
        let shown = world.capture(16, 16).await;
        let mut alphas = shown.pixels.iter().skip(3).step_by(4);
        let is_smooth = alphas.any(|alpha| !matches!(alpha, 0 | 255));
        assert_eq!(is_smooth, antialias);
    }
}

/// Like in PixiJS, only the application knows when it is worth it.
async fn caches_keep_what_they_show(backend: Backends) {
    let mut world = World::new(backend).await;
    let cached = world.container(world.root, 1.0, 0.0);
    world.rect(cached, [0.0, 0.0, 1.0, 1.0], 0xff0000);
    cache(&mut world.scene, cached, CacheOptions::default());
    assert_eq!(rows(&world.capture(4, 1).await), [".R.."]);
    let passes = world.renderer.stats().passes;
    assert_eq!(passes, 2);

    // Neither something new nor other bounds.
    let added = world.rect(cached, [0.0, 0.0, 2.0, 1.0], 0x00ff00);
    for _ in 0..2 {
        assert_eq!(rows(&world.capture(4, 1).await), [".R.."]);
        assert_eq!(world.renderer.stats().passes, 1);
    }
    // What is outside of the texture changes at once.
    world.scene.set_position(cached, [2.0, 0.0]).unwrap();
    assert_eq!(rows(&world.capture(4, 1).await), ["..R."]);
    world.scene.set_tint(cached, [0; 3]).unwrap();
    assert_eq!(rows(&world.capture(4, 1).await), ["..K."]);
    world.scene.set_tint(cached, [255; 3]).unwrap();

    world.scene.update_cache(cached).unwrap();
    assert_eq!(rows(&world.capture(4, 1).await), ["..GG"]);
    assert_eq!(world.renderer.stats().passes, passes);
    assert_eq!(rows(&world.capture(4, 1).await), ["..GG"]);
    assert_eq!(world.renderer.stats().passes, 1);

    // Without a cache, everything is up to date, and afterwards there is a new one.
    world.scene.set_position(added, [1.0, 0.0]).unwrap();
    world.scene.set_position(cached, [0.0, 0.0]).unwrap();
    assert_eq!(rows(&world.capture(4, 1).await), ["GG.."]);
    world.scene.set_cache(cached, None).unwrap();
    assert_eq!(rows(&world.capture(4, 1).await), ["RGG."]);
    cache(&mut world.scene, cached, CacheOptions::default());
    assert_eq!(rows(&world.capture(4, 1).await), ["RGG."]);
}

/// The texture is drawn again if it gets another resolution, but not for anything else that happens to the target.
async fn caches_follow_the_resolution(backend: Backends) {
    for own in [None, Some(1.0)] {
        let mut world = World::new(backend).await;
        let cached = world.container(world.root, 0.0, 0.0);
        world.rect(cached, [0.0, 0.0, 1.7, 2.0], 0xff0000);
        let options = CacheOptions {
            resolution: own,
            scale_mode: ScaleMode::Nearest,
            ..CacheOptions::default()
        };
        cache(&mut world.scene, cached, options);
        world.capture(4, 4).await;
        world.capture(3, 3).await;
        assert_eq!(world.renderer.stats().passes, 1);
        // The second unit is not red all over, which one pixel cannot show.
        world.resolution = 2.0;
        let shown = world.capture(4, 4).await;
        let expected = if own.is_none() { "RRR." } else { "RRRR" };
        let count = 1 + u32::from(own.is_none());
        assert_eq!(world.renderer.stats().passes, count);
        assert_eq!(rows(&shown)[0], expected);
        // Something else was asked for.
        let options = CacheOptions {
            resolution: Some(2.0),
            ..options
        };
        cache(&mut world.scene, cached, options);
        assert_eq!(rows(&world.capture(4, 4).await)[0], "RRR.");
        assert_eq!(world.renderer.stats().passes, 2);
        world.capture(4, 4).await;
        assert_eq!(world.renderer.stats().passes, 1);
    }
}

/// A new inner texture shows up in those around it, like with `RenderGroup.updateCacheTexture` of PixiJS. The other way
/// round, the inner one is still good.
async fn caches_in_caches_tell_the_outer_one(backend: Backends) {
    let mut world = World::new(backend).await;
    let outer = world.container(world.root, 0.0, 0.0);
    let inner = world.container(outer, 1.0, 0.0);
    world.rect(outer, [0.0, 0.0, 1.0, 1.0], 0xff0000);
    let changing = world.rect(inner, [0.0, 0.0, 1.0, 1.0], 0x00ff00);
    for node in [outer, inner] {
        cache(&mut world.scene, node, CacheOptions::default());
    }
    assert_eq!(rows(&world.capture(2, 1).await), ["RG"]);
    assert_eq!(world.renderer.stats().passes, 3);
    world.scene.set_tint(changing, [0; 3]).unwrap();
    world.scene.update_cache(outer).unwrap();
    assert_eq!(rows(&world.capture(2, 1).await), ["RG"]);
    assert_eq!(world.renderer.stats().passes, 2);
    world.scene.update_cache(inner).unwrap();
    assert_eq!(rows(&world.capture(2, 1).await), ["RK"]);
    assert_eq!(world.renderer.stats().passes, 3);
}

/// A filter of a cached node belongs to its texture: it only runs when that is drawn, and what it adds around the content
/// is cut off.
async fn filters_are_cached_too(backend: Backends) {
    let mut world = World::new(backend).await;
    let cached = world.container(world.root, 8.0, 8.0);
    world.rect(cached, [0.0, 0.0, 16.0, 16.0], 0xffffff);
    let blur = BlurFilter::new(2.0);
    world.filter(cached, [blur.filter()]);
    cache(&mut world.scene, cached, CacheOptions::default());
    let shown = world.capture(32, 32).await;
    assert!(world.renderer.stats().passes > 2);
    assert_eq!(pixel(&shown, 7, 16), [0; 4]);
    assert_eq!(pixel(&shown, 24, 16), [0; 4]);
    let [.., edge] = pixel(&shown, 8, 16);
    assert!((100..200).contains(&edge), "{edge}");
    assert_near(pixel(&shown, 16, 16), WHITE, 1);

    blur.set_strength(0.0);
    assert_eq!(world.capture(32, 32).await.pixels, shown.pixels);
    assert_eq!(world.renderer.stats().passes, 1);
    world.scene.update_cache(cached).unwrap();
    assert_eq!(pixel(&world.capture(32, 32).await, 8, 16), WHITE);

    // Around it, a filter runs every time.
    world.filter(cached, []);
    let half = AlphaFilter::new(0.5);
    world.filter(world.root, [half.filter()]);
    world.scene.update_cache(cached).unwrap();
    let shown = world.capture(32, 32).await;
    assert_near(pixel(&shown, 16, 16), [255, 255, 255, 128], 1);
    half.set_alpha(1.0);
    assert_eq!(pixel(&world.capture(32, 32).await, 16, 16), WHITE);
}

/// A cached group has its own backdrop, which begins empty.
async fn cached_blending_stays_inside(backend: Backends) {
    let mut world = World::new(backend).await;
    world.rect(world.root, [0.0, 0.0, 4.0, 1.0], 0x0000ff);
    let cached = world.container(world.root, 1.0, 0.0);
    world.rect(cached, [0.0, 0.0, 1.0, 1.0], 0xff0000);
    let yellow = world.rect(cached, [0.0, 0.0, 2.0, 1.0], 0xffff00);
    world
        .scene
        .set_blend(yellow, BlendMode::Difference)
        .unwrap();
    cache(&mut world.scene, cached, CacheOptions::default());
    let yellow = [255, 255, 0, 255];
    for _ in 0..2 {
        let shown = world.capture(4, 1).await;
        let colors = [0, 1, 2, 3].map(|x| pixel(&shown, x, 0));
        assert_eq!(colors, [BLUE, GREEN, yellow, BLUE]);
    }
    // The other way round, the cached picture is what a filter blends.
    world.filter(world.root, []);
    world
        .scene
        .set_blend(cached, BlendMode::Difference)
        .unwrap();
    let shown = world.capture(4, 1).await;
    let cyan = [0, 255, 255, 255];
    assert_eq!(
        [0, 1, 2, 3].map(|x| pixel(&shown, x, 0)),
        [BLUE, cyan, WHITE, BLUE]
    );
}

/// A filter inside of a cached node works at the resolution that it asks for, and not with that of the screen.
async fn filters_in_caches_have_their_resolution(backend: Backends) {
    for (resolution, expected) in [(2.0, "RRR."), (1.0, "RRRR")] {
        let mut world = World::new(backend).await;
        world.resolution = 2.0;
        let cached = world.container(world.root, 0.0, 0.0);
        let rect = world.rect(cached, [0.0, 0.0, 1.7, 2.0], 0xff0000);
        let filter = rpixi_core::interface::Filter {
            resolution: FilterResolution::Fixed(resolution),
            ..AlphaFilter::new(1.0).filter()
        };
        world.filter(rect, [filter]);
        cache(&mut world.scene, cached, CacheOptions::default());
        let shown = world.capture(4, 4).await;
        assert_eq!(rows(&shown)[1], expected, "{resolution}");
    }
}

/// Textures that depend on each other in every way, and then do not exist any more.
async fn nothing_is_left_of_caches(backend: Backends) {
    let mut world = World::new(backend).await;
    world.rect(world.root, [0.0, 0.0, 1.0, 1.0], 0xffffff);
    world.capture(8, 8).await;
    let red = texture(&mut world.scene.textures, 1, &[RED]);
    let before = world.renderer.stats().live_textures;
    let mut after = Vec::new();
    for _ in 0..3 {
        let mut parent = world.root;
        for _ in 0..4 {
            parent = world.container(parent, 0.0, 0.0);
            let sprite = world.add(parent, Sprite::new(red));
            world.filter(sprite, blend_filter(BlendMode::Difference));
            world.scene.set_blend(parent, BlendMode::Exclusion).unwrap();
            cache(&mut world.scene, parent, CacheOptions::default());
        }
        world.capture(8, 8).await;
        assert!(world.renderer.stats().live_textures > before + 4);
        let root = world.root;
        let caches = world.scene.children(root)[1..].to_vec();
        for child in caches {
            world.scene.destroy(child).unwrap();
        }
        world.capture(8, 8).await;
        after.push(world.renderer.stats().live_textures);
    }
    // The pool keeps what it has for a while, and that is enough the next time.
    assert!(after.iter().all(|count| *count == after[0]), "{after:?}");
}

/// Shows each scene with and without caches, which has to look the same, and returns the draw calls with them.
async fn draws_with_caches(backend: Backends, build: impl Fn(&mut World) -> Vec<NodeId>) -> u32 {
    let mut shown = Vec::new();
    let mut draws = 0;
    for is_cached in [false, true] {
        let mut world = World::new(backend).await;
        let nodes = build(&mut world);
        for node in nodes.into_iter().filter(|_| is_cached) {
            cache(&mut world.scene, node, CacheOptions::default());
        }
        for _ in 0..4 {
            shown.push(world.capture(64, 64).await);
            draws = world.renderer.stats().draw_calls;
        }
    }
    for other in &shown[1..] {
        let pairs = shown[0].pixels.iter().zip(&other.pixels);
        let most = pairs.map(|(a, b)| a.abs_diff(*b)).max().unwrap();
        assert!(most <= 1, "differs by up to {most}");
    }
    draws
}

/// A cached group is like a sprite with its texture, as with the `BatchableSprite` of PixiJS.
async fn caches_share_batches_with_sprites(backend: Backends) {
    // Every picture covers a part of the one before, so the order matters.
    let row = |world: &mut World, parent: NodeId, count: usize| -> Vec<NodeId> {
        let place = |index: usize| ((index % 10) as f32 * 5.0, (index / 10) as f32 * 7.0);
        (0..count)
            .map(|index| {
                let (x, y) = place(index);
                world.rect(parent, [x, y, 6.0, 8.0], 0x00ff00 + index as u32 * 5);
                let cached = world.container(parent, x + 3.0, y + 1.0);
                world.rect(cached, [0.0, 0.0, 4.0, 4.0], 0xff0000 + index as u32 * 5);
                world.rect(cached, [2.0, 2.0, 4.0, 4.0], 0x0000ff);
                cached
            })
            .collect()
    };
    // One slot is for the sprites, which all have the same texture.
    // So many batches are kept in a bundle.
    for (count, expected) in [(1, 1), (15, 1), (16, 2), (40, 3), (200, 14)] {
        let draws = draws_with_caches(backend, |world| {
            let root = world.root;
            row(world, root, count)
        });
        assert_eq!(draws.await, expected, "{count} caches");
    }
    // Other equations need other batches, and the group around may look different.
    let draws = draws_with_caches(backend, |world| {
        let around = world.container(world.root, 3.0, 2.0);
        world.scene.set_render_group(around, true).unwrap();
        world.scene.set_tint(around, [200, 100, 255]).unwrap();
        world.scene.set_position(around, [60.0, 2.0]).unwrap();
        world.scene.set_rotation(around, FRAC_PI_2).unwrap();
        let nodes = row(world, around, 9);
        world.scene.set_tint(nodes[2], [255, 77, 0]).unwrap();
        world.scene.set_blend(nodes[4], BlendMode::Add).unwrap();
        nodes
    });
    assert_eq!(draws.await, 3);
}

/// Moving the group around changes no vertices, and everything within it only its own.
async fn caches_move_with_the_group_around(backend: Backends) {
    let mut world = World::new(backend).await;
    let around = world.container(world.root, 1.0, 0.0);
    world.scene.set_render_group(around, true).unwrap();
    world.rect(around, [0.0, 0.0, 1.0, 1.0], 0xff0000);
    let cached = world.container(around, 1.0, 0.0);
    world.rect(cached, [0.0, 0.0, 1.0, 1.0], 0x00ff00);
    cache(&mut world.scene, cached, CacheOptions::default());
    world.rect(around, [2.0, 0.0, 1.0, 1.0], 0x0000ff);
    assert_eq!(rows(&world.capture(6, 1).await), [".RGB.."]);
    // The first time without the pass for the texture, the uniforms are in another order.
    for _ in 0..2 {
        world.capture(6, 1).await;
    }
    assert_eq!(world.renderer.stats().buffer_uploads, 0);

    world.scene.set_position(around, [2.0, 0.0]).unwrap();
    assert_eq!(rows(&world.capture(6, 1).await), ["..RGB."]);
    assert_eq!(world.renderer.stats().draw_calls, 1);
    // The uniforms of the group, and then the corners of the quad.
    assert_eq!(world.renderer.stats().buffer_uploads, 1);
    world.scene.set_position(cached, [3.0, 0.0]).unwrap();
    assert_eq!(rows(&world.capture(6, 1).await), ["..R.BG"]);
    let stats = world.renderer.stats();
    assert!(stats.buffer_uploads == 1 && stats.uploaded_bytes <= 256);

    for (alpha, expected) in [(0.5, 64), (0.0, 0), (1.0, 128)] {
        world.scene.set_alpha(around, alpha).unwrap();
        world.scene.set_alpha(cached, 0.5).unwrap();
        let shown = world.capture(6, 1).await;
        let [.., alpha] = pixel(&shown, 5, 0);
        assert!(alpha.abs_diff(expected) <= 1, "{alpha}");
    }
}

/// Filters around layers are measured in every frame, but the cached texture stays until somebody asks for a new one.
async fn caches_with_layers_in_filters_are_not_drawn_again(backend: Backends) {
    let mut world = World::new(backend).await;
    let cached = world.container(world.root, 0.0, 0.0);
    let filtered = world.container(cached, 0.0, 0.0);
    world.filter(filtered, [AlphaFilter::new(1.0).filter()]);
    let layer = world.add(filtered, RenderLayer::new());
    let elsewhere = world.container(cached, 1.0, 0.0);
    let node = world.rect(elsewhere, [0.0, 0.0, 1.0, 1.0], 0xff0000);
    world.rect(cached, [3.0, 0.0, 1.0, 1.0], 0x0000ff);
    world.scene.attach_to_layer(layer, node).unwrap();
    cache(&mut world.scene, cached, CacheOptions::default());
    assert_eq!(rows(&world.capture(4, 1).await), [".R.B"]);
    assert!(world.renderer.stats().passes > 1);
    for _ in 0..3 {
        assert_eq!(rows(&world.capture(4, 1).await), [".R.B"]);
        assert_eq!(world.renderer.stats().passes, 1);
    }
    world.scene.set_position(elsewhere, [2.0, 0.0]).unwrap();
    assert_eq!(rows(&world.capture(4, 1).await), [".R.B"]);
    assert_eq!(world.renderer.stats().passes, 1);
    world.scene.update_cache(cached).unwrap();
    assert_eq!(rows(&world.capture(4, 1).await), ["..RB"]);
}

/// Without an extent, a group has no inverse transform.
async fn caches_survive_a_group_without_extent(backend: Backends) {
    let mut world = World::new(backend).await;
    world.rect(world.root, [0.0, 0.0, 4.0, 1.0], 0xffffff);
    let around = world.container(world.root, 1.0, 0.0);
    world.scene.set_render_group(around, true).unwrap();
    let nodes = [
        (0.0, 0xff0000, BlendMode::Normal),
        (1.0, 0xffffff, BlendMode::Difference),
    ]
    .map(|(x, color, blend)| {
        let cached = world.container(around, x, 0.0);
        world.rect(cached, [0.0, 0.0, 1.0, 1.0], color);
        cache(&mut world.scene, cached, CacheOptions::default());
        world.scene.set_blend(cached, blend).unwrap();
        cached
    });
    for (scale, expected) in [
        ([1.0, 1.0], "WRKW"),
        ([0.0, 0.0], "WWWW"),
        ([0.0, 1.0], "WWWW"),
        ([1.0, 1.0], "WRKW"),
    ] {
        world.scene.set_scale(around, scale).unwrap();
        // It also gets its content while it is not visible.
        world.scene.update_cache(nodes[0]).unwrap();
        assert_eq!(rows(&world.capture(4, 1).await), [expected], "{scale:?}");
    }
    assert_eq!(world.renderer.gpu().take_errors(), [""; 0]);
}

/// The batches around a cached group never show a texture that is gone, or one of something else.
async fn batches_follow_the_textures_of_caches(backend: Backends) {
    let mut world = World::new(backend).await;
    world.rect(world.root, [0.0, 0.0, 1.0, 1.0], 0xffffff);
    let nodes = [1.0, 2.0].map(|x| {
        let cached = world.container(world.root, x, 0.0);
        let rect = world.rect(cached, [0.0, 0.0, 1.0, 1.0], 0xff0000);
        cache(&mut world.scene, cached, CacheOptions::default());
        (cached, rect)
    });
    world.rect(world.root, [3.0, 0.0, 1.0, 1.0], 0x0000ff);
    let [(first, first_rect), (second, second_rect)] = nodes;
    assert_eq!(rows(&world.capture(8, 1).await)[0], "WRRB....");
    assert_eq!(world.renderer.stats().draw_calls, 3);

    // The same texture with new content, and then a larger one.
    world.scene.set_tint(first_rect, [0; 3]).unwrap();
    world.scene.update_cache(first).unwrap();
    assert_eq!(rows(&world.capture(8, 1).await)[0], "WKRB....");
    world.scene.set_scale(second_rect, [40.0, 40.0]).unwrap();
    world.scene.update_cache(second).unwrap();
    assert_eq!(rows(&world.capture(8, 1).await)[0], "WKRBRRRR");
    world.scene.set_scale(second_rect, [1.0, 1.0]).unwrap();
    world.scene.update_cache(second).unwrap();
    for _ in 0..2 {
        assert_eq!(rows(&world.capture(8, 1).await)[0], "WKRB....");
    }
    assert_eq!(world.renderer.stats().draw_calls, 1);

    // Nothing to show, and something again.
    world.scene.set_visible(second_rect, false).unwrap();
    world.scene.update_cache(second).unwrap();
    assert_eq!(rows(&world.capture(8, 1).await)[0], "WK.B....");
    world.scene.set_visible(second_rect, true).unwrap();
    world.scene.update_cache(second).unwrap();
    assert_eq!(rows(&world.capture(8, 1).await)[0], "WKRB....");

    // Other blend modes, with and without the backdrop.
    world.scene.set_position(second, [0.0, 0.0]).unwrap();
    for (blend, expected, draws) in [
        (BlendMode::Difference, [0, 255, 255, 255], 4),
        (BlendMode::Add, WHITE, 3),
        (BlendMode::Normal, RED, 1),
    ] {
        world.scene.set_blend(second, blend).unwrap();
        let shown = world.capture(8, 1).await;
        assert_eq!(pixel(&shown, 0, 0), expected, "{blend:?}");
        assert_eq!(pixel(&shown, 3, 0), BLUE);
        assert_eq!(world.renderer.stats().draw_calls, draws, "{blend:?}");
    }

    world.scene.destroy(first).unwrap();
    assert_eq!(rows(&world.capture(8, 1).await)[0], "R..B....");
}

/// PixiJS only rounds the corners of views to whole pixels, whatever the renderer was told.
async fn caches_are_between_pixels(backend: Backends) {
    let mut world = World::with(RendererOptions {
        round_pixels: true,
        ..options(backend)
    })
    .await;
    let cached = world.container(world.root, 0.25, 0.0);
    let halves = [
        ([0.0, 0.0, 1.0, 1.0], 0xff0000),
        ([1.0, 0.0, 1.0, 1.0], 0x0000ff),
    ];
    world.rects(cached, &halves);
    cache(&mut world.scene, cached, CacheOptions::default());
    let shown = world.capture(4, 1).await;
    assert_near(pixel(&shown, 1, 0), [64, 0, 191, 255], 2);
}

/// The root has no batches around it.
async fn roots_can_be_cached(backend: Backends) {
    let mut world = World::new(backend).await;
    world.rect(world.root, [0.0, 0.0, 1.0, 1.0], 0xff0000);
    let root = world.root;
    cache(&mut world.scene, root, CacheOptions::default());
    world.scene.set_position(root, [1.0, 0.0]).unwrap();
    for passes in [2, 1] {
        assert_eq!(rows(&world.capture(3, 1).await), [".R."]);
        assert_eq!(world.renderer.stats().passes, passes);
    }
}

on_all_backends!(
    caches_share_batches_with_sprites,
    caches_move_with_the_group_around,
    caches_survive_a_group_without_extent,
    caches_with_layers_in_filters_are_not_drawn_again,
    batches_follow_the_textures_of_caches,
    caches_are_between_pixels,
    roots_can_be_cached,
    cached_containers_can_move,
    caches_are_sampled_as_asked,
    caches_have_their_own_antialiasing,
    caches_keep_what_they_show,
    caches_follow_the_resolution,
    caches_in_caches_tell_the_outer_one,
    filters_are_cached_too,
    cached_blending_stays_inside,
    filters_in_caches_have_their_resolution,
    nothing_is_left_of_caches,
);

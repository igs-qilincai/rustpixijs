//! Blend modes that read what is behind the content.

use rpixi_core::interface::{
    AlphaMode, BlendMode, CacheOptions, ElementKey, Filter, FilterProgram, FilterResolution,
    NodeId, Payload, SectionKind, Shader, TextureDescriptor,
};
use rpixi_core::scene::Sprite;
use rpixi_core::shapes::Rectangle;
use rpixi_render::RendererOptions;
use rpixi_render::filter::{AlphaFilter, blend_filter, fragment_source};
use rpixi_render::wgpu::Backends;

use crate::harness::*;
use crate::meshes;
use crate::world::World;

const MODES: [BlendMode; 21] = [
    BlendMode::Color,
    BlendMode::ColorBurn,
    BlendMode::ColorDodge,
    BlendMode::Darken,
    BlendMode::Difference,
    BlendMode::Divide,
    BlendMode::Exclusion,
    BlendMode::HardLight,
    BlendMode::HardMix,
    BlendMode::Lighten,
    BlendMode::LinearBurn,
    BlendMode::LinearDodge,
    BlendMode::LinearLight,
    BlendMode::Luminosity,
    BlendMode::Negation,
    BlendMode::Overlay,
    BlendMode::PinLight,
    BlendMode::Saturation,
    BlendMode::SoftLight,
    BlendMode::Subtract,
    BlendMode::VividLight,
];

/// The formulas of PixiJS v8.24.0 src/advanced-blend-modes/*.ts for WebGL, line by line (MIT, see
/// THIRD_PARTY_NOTICES.md).
mod upstream {
    use super::BlendMode;

    type Rgb = [f32; 3];

    fn color_burn(base: f32, blend: f32) -> f32 {
        (1.0 - ((1.0 - base) / blend)).max(0.0)
    }

    fn overlay(base: f32, blend: f32) -> f32 {
        if base < 0.5 {
            2.0 * base * blend
        } else {
            1.0 - 2.0 * (1.0 - base) * (1.0 - blend)
        }
    }

    fn linear_burn(base: f32, blend: f32) -> f32 {
        (base + blend - 1.0).max(0.0)
    }

    fn channel(mode: BlendMode, base: f32, blend: f32) -> f32 {
        match mode {
            BlendMode::ColorBurn => color_burn(base, blend),
            BlendMode::ColorDodge => base / (1.0 - blend),
            BlendMode::Darken => base.min(blend),
            BlendMode::Difference => (blend - base).abs(),
            BlendMode::Divide if blend > 0.0 => (base / blend).clamp(0.0, 1.0),
            BlendMode::Divide => 1.0,
            BlendMode::Exclusion => base + blend - 2.0 * base * blend,
            BlendMode::HardLight => overlay(blend, base),
            BlendMode::HardMix => f32::from(u8::from(base + blend >= 1.0)),
            BlendMode::Lighten => base.max(blend),
            BlendMode::LinearBurn => linear_burn(base, blend),
            BlendMode::LinearDodge => (base + blend).min(1.0),
            BlendMode::LinearLight if blend <= 0.5 => linear_burn(base, 2.0 * blend),
            BlendMode::LinearLight => linear_burn(base, 2.0 * (blend - 0.5)),
            BlendMode::Negation => 1.0 - (1.0 - base - blend).abs(),
            BlendMode::Overlay => overlay(base, blend),
            BlendMode::PinLight if blend <= 0.5 => base.min(2.0 * blend),
            BlendMode::PinLight => base.max(2.0 * (blend - 0.5)),
            BlendMode::SoftLight if blend < 0.5 => {
                2.0 * base * blend + base * base * (1.0 - 2.0 * blend)
            }
            BlendMode::SoftLight => base.sqrt() * (2.0 * blend - 1.0) + 2.0 * base * (1.0 - blend),
            BlendMode::Subtract => (base - blend).max(0.0),
            BlendMode::VividLight if blend < 0.5 => color_burn(base, 2.0 * blend),
            BlendMode::VividLight => 1.0_f32.min(base / (1.0 - 2.0 * (blend - 0.5))),
            _ => unreachable!("{mode:?}"),
        }
    }

    fn luminosity([r, g, b]: Rgb) -> f32 {
        0.3 * r + 0.59 * g + 0.11 * b
    }

    fn extremes([r, g, b]: Rgb) -> (f32, f32) {
        (r.min(g.min(b)), r.max(g.max(b)))
    }

    fn set_luminosity(c: Rgb, lum: f32) -> Rgb {
        let change = lum - luminosity(c);
        let mut color = c.map(|channel| channel + change);
        let gray = luminosity(color);
        let (min, max) = extremes(color);
        let mix = |color: Rgb, a: f32| color.map(|channel| gray * (1.0 - a) + channel * a);
        if min < 0.0 {
            color = mix(color, gray / (gray - min));
        }
        if max > 1.0 {
            color = mix(color, (1.0 - gray) / (max - gray));
        }
        color
    }

    fn min_mid_max([x, y, z]: Rgb, s: f32) -> Rgb {
        if z > x {
            [0.0, (y - x) * s / (z - x), s]
        } else {
            [0.0; 3]
        }
    }

    fn set_saturation(c @ [r, g, b]: Rgb, s: f32) -> Rgb {
        // Like the swizzles, which take and return the channels in this order.
        let [x, y, z] = match (r <= g && r <= b, g <= r && g <= b) {
            (true, _) if g <= b => [0, 1, 2],
            (true, _) => [0, 2, 1],
            (_, true) if r <= b => [1, 0, 2],
            (_, true) => [1, 2, 0],
            _ if r <= g => [2, 0, 1],
            _ => [2, 1, 0],
        };
        let done = min_mid_max([c[x], c[y], c[z]], s);
        [done[x], done[y], done[z]]
    }

    fn blended(mode: BlendMode, base: Rgb, blend: Rgb) -> Rgb {
        let saturation = |color| {
            let (min, max) = extremes(color);
            max - min
        };
        match mode {
            BlendMode::Color => set_luminosity(blend, luminosity(base)),
            BlendMode::Luminosity => set_luminosity(base, luminosity(blend)),
            BlendMode::Saturation => {
                set_luminosity(set_saturation(base, saturation(blend)), luminosity(base))
            }
            _ => std::array::from_fn(|index| channel(mode, base[index], blend[index])),
        }
    }

    /// What is in the target afterwards. All colors are multiplied by alpha.
    pub fn result(mode: BlendMode, back: [f32; 4], front: [f32; 4]) -> [f32; 4] {
        let [r, g, b, back_alpha] = back;
        let base = [r, g, b];
        let [r, g, b, opacity] = front;
        let color = blended(mode, base, [r, g, b]);
        let alpha = opacity + back_alpha * (1.0 - opacity);
        let over = |color: f32, back: f32| {
            // Casts like a GPU does when it writes: what is no number is 0.
            let color = f32::from((color * 255.0).round() as u8) / 255.0;
            color + back * (1.0 - alpha)
        };
        let [r, g, b] = std::array::from_fn(|index| {
            let mixed = color[index] * opacity + base[index] * (1.0 - opacity);
            over(mixed, base[index])
        });
        [r, g, b, over(alpha, back_alpha)]
    }
}

/// Colors multiplied by alpha: black, white, gray, and any others.
fn samples(seed: u32) -> Vec<[u8; 4]> {
    let mut state = seed;
    let mut next = || {
        // xorshift32
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        (state >> 24) as u8
    };
    let fixed = [
        [0, 0, 0, 255],
        [255; 4],
        [120, 120, 120, 255],
        [0; 4],
        [90, 60, 0, 90],
    ];
    let random = std::iter::repeat_with(|| {
        let alpha = [255, 128, next()][usize::from(next() % 3)];
        let channel = [(); 3].map(|()| (u16::from(next()) * u16::from(alpha) / 255) as u8);
        [channel[0], channel[1], channel[2], alpha]
    });
    fixed.into_iter().chain(random).take(SIDE).collect()
}

const SIDE: usize = 32;

async fn all_modes_follow_their_formula(backend: Backends) {
    let (backs, fronts) = (samples(0x1234_5678), samples(0x9abc_def1));
    let mut world = World::new(backend).await;
    let mut image = |pixel: &dyn Fn(usize, usize) -> [u8; 4]| {
        let pixels = (0..SIDE * SIDE).flat_map(|index| pixel(index % SIDE, index / SIDE));
        let descriptor = TextureDescriptor {
            style: NEAREST,
            alpha_mode: AlphaMode::Premultiplied,
            ..TextureDescriptor::new(SIDE as u32, SIDE as u32)
        };
        let id = world.scene.textures.create(descriptor, pixels.collect());
        world.add(world.root, Sprite::new(id.unwrap()))
    };
    image(&|_, y| backs[y]);
    let front = image(&|x, _| fronts[x]);
    let float = |color: [u8; 4]| color.map(|channel| f32::from(channel) / 255.0);
    for mode in MODES {
        world.scene.set_blend(front, mode).unwrap();
        let shown = world.capture(SIDE as u32, SIDE as u32).await;
        for (y, back) in backs.iter().enumerate() {
            for (x, front) in fronts.iter().enumerate() {
                let expected = upstream::result(mode, float(*back), float(*front));
                // An image with straight alpha has no colors brighter than white.
                let expected = expected.map(|channel| channel.min(expected[3]));
                let [r, g, b, alpha] = float(pixel(&shown, x as u32, y as u32));
                let actual = [r * alpha, g * alpha, b * alpha, alpha];
                for index in 0..4 {
                    let sum = u16::from(back[index]) + u16::from(front[index]);
                    if mode == BlendMode::HardMix && sum == 255 && back[index] % 255 != 0 {
                        // Exactly on the edge, so that the last bit decides.
                        continue;
                    }
                    let difference = (actual[index] - expected[index]).abs() * 255.0;
                    assert!(
                        difference <= 2.0,
                        "{mode:?} of {front:?} on {back:?}: {actual:?} instead of {expected:?}"
                    );
                }
            }
        }
    }
}

const QUADRANTS: [([f32; 4], u32); 4] = [
    ([0.0, 0.0, 64.0, 64.0], 0xff0000),
    ([64.0, 0.0, 64.0, 64.0], 0x00ff00),
    ([0.0, 64.0, 64.0, 64.0], 0x0000ff),
    ([64.0, 64.0, 64.0, 64.0], 0xffff00),
];

fn halves(x: f32, y: f32) -> [([f32; 4], u32); 2] {
    [
        ([x, y, 40.0, 80.0], 0xff0000),
        ([x + 40.0, y, 40.0, 80.0], 0x00ff00),
    ]
}

/// A white square in a container of its own.
fn inverting(world: &mut World, parent: NodeId) -> NodeId {
    let container = world.container(parent, 30.0, 20.0);
    let child = world.rect(container, [25.0, 35.0, 40.0, 40.0], 0xffffff);
    world.scene.set_blend(child, BlendMode::Difference).unwrap();
    container
}

async fn assert_pixels(world: &mut World, expected: &[([u32; 2], [u8; 4])], what: &str) {
    let target = world.target(128, 128);
    world.render_to(target).unwrap();
    let shown = world.read(target).await;
    for ([x, y], color) in expected {
        assert_eq!(pixel(&shown, *x, *y), *color, "{what} at {x}, {y}");
    }
    assert!(world.scene.textures.destroy(target));
}

fn disabled() -> Filter {
    Filter {
        enabled: false,
        ..AlphaFilter::default().filter()
    }
}

const INVERTED_QUADRANTS: [([u32; 2], [u8; 4]); 4] = [
    ([63, 63], [0, 255, 255, 255]),
    ([64, 63], [255, 0, 255, 255]),
    ([63, 64], [255, 255, 0, 255]),
    ([64, 64], [0, 0, 255, 255]),
];

const INVERTED_HALVES: [([u32; 2], [u8; 4]); 2] = [
    ([60, 60], [0, 255, 255, 255]),
    ([90, 60], [255, 0, 255, 255]),
];

/// Ported from PixiJS v8.24.0 src/filters/__tests__/FilterSystemBlend.test.ts (MIT, see THIRD_PARTY_NOTICES.md), like
/// the next one.
async fn blending_sees_the_backdrop(backend: Backends) {
    for case in [
        "no filter",
        "a disabled filter",
        "a filter that is disabled later",
        "an empty area",
    ] {
        let mut world = World::new(backend).await;
        let root = world.root;
        world.rects(root, &QUADRANTS);
        let parent = inverting(&mut world, root);
        match case {
            "no filter" => {}
            "a disabled filter" => world.filter(parent, [disabled()]),
            "a filter that is disabled later" => {
                world.filter(parent, [AlphaFilter::default().filter()]);
                assert_pixels(&mut world, &[], case).await;
                world.filter(parent, [disabled()]);
            }
            _ => {
                world.filter(parent, [AlphaFilter::default().filter()]);
                let mut effects = world.scene.effects(parent).cloned().unwrap();
                effects.filter_area = Some(Rectangle::new(0.0, 0.0, 0.0, 0.0));
                world.scene.set_effects(parent, effects).unwrap();
            }
        }
        assert_pixels(&mut world, &INVERTED_QUADRANTS, case).await;
    }
}

async fn blending_sees_the_filter_around(backend: Backends) {
    let mut world = World::new(backend).await;
    let grand = world.container(world.root, 0.0, 0.0);
    world.rects(grand, &halves(40.0, 40.0));
    let parent = inverting(&mut world, grand);
    world.filter(grand, [AlphaFilter::default().filter()]);
    world.filter(parent, [disabled()]);
    assert_pixels(&mut world, &INVERTED_HALVES, "around a disabled one").await;

    let mut world = World::new(backend).await;
    let root = world.root;
    let parent = inverting(&mut world, root);
    let inner = world.rects(parent, &halves(10.0, 20.0));
    world.scene.add_child_at(parent, inner, 0).unwrap();
    world.filter(parent, [AlphaFilter::default().filter()]);
    assert_pixels(&mut world, &INVERTED_HALVES, "directly around").await;
}

/// Every view is blended with what the one before left, but what one view draws belongs together.
async fn views_are_blended_one_after_the_other(backend: Backends) {
    let mut world = World::new(backend).await;
    world.rect(world.root, [0.0, 0.0, 6.0, 1.0], 0xff0000);
    let white = 0xffffff;
    let parent = world.container(world.root, 0.0, 0.0);
    world
        .scene
        .set_blend(parent, BlendMode::Difference)
        .unwrap();
    world.rects(
        parent,
        &[([0.0, 0.0, 2.0, 1.0], white), ([1.0, 0.0, 2.0, 1.0], white)],
    );
    world.rect(parent, [2.0, 0.0, 2.0, 1.0], white);
    let normal = world.rect(parent, [4.0, 0.0, 1.0, 1.0], 0x00ff00);
    world.scene.set_blend(normal, BlendMode::Normal).unwrap();
    let inverse = [0, 255, 255, 255];
    let shown = world.capture(6, 1).await;
    let colors: Vec<_> = (0..6).map(|x| pixel(&shown, x, 0)).collect();
    assert_eq!(colors, [inverse, inverse, RED, inverse, GREEN, RED]);

    // Both changes are only in the instructions: the shape of one view, and the place of another.
    let moving = world.rect(parent, [0.0, 0.0, 1.0, 1.0], white);
    world.scene.set_position(moving, [5.0, 0.0]).unwrap();
    let shown = world.capture(6, 1).await;
    assert_eq!(pixel(&shown, 5, 0), inverse);
    assert_eq!(pixel(&shown, 0, 0), inverse);
    world.scene.set_position(moving, [4.0, 0.0]).unwrap();
    let shown = world.capture(6, 1).await;
    assert_eq!(pixel(&shown, 5, 0), RED);
    assert_eq!(pixel(&shown, 4, 0), [255, 0, 255, 255]);
}

async fn cached_groups_are_blended_as_a_whole(backend: Backends) {
    for cache in [None, Some(CacheOptions::default())] {
        let mut world = World::new(backend).await;
        world.rects(world.root, &QUADRANTS);
        let group = world.container(world.root, 30.0, 20.0);
        world.scene.set_render_group(group, true).unwrap();
        world.scene.set_cache(group, cache).unwrap();
        world.scene.set_blend(group, BlendMode::Difference).unwrap();
        for _ in 0..2 {
            world.rect(group, [25.0, 35.0, 40.0, 40.0], 0xffffff);
        }
        let colors: Vec<_> = match cache {
            Some(_) => INVERTED_QUADRANTS.to_vec(),
            // Each child on its own, so the second undoes what the first did.
            None => vec![([63, 63], RED), ([64, 63], GREEN)],
        };
        assert_pixels(&mut world, &colors, &format!("{cache:?}")).await;
        // The texture is kept, and the result is the same.
        assert_pixels(&mut world, &colors, &format!("{cache:?} again")).await;
    }
}

async fn sections_and_pipes_are_blended(backend: Backends) {
    let mut stage = meshes::stage(backend).await;
    let node = stage.builder.node();
    let plain = meshes::source(meshes::PLAIN);
    let mesh = |x| meshes::flat(&plain, [x, 0.0, 1.0, 1.0], 0.0, &[0.0; 2], [1.0; 4]);
    stage.write(|writer| {
        writer.begin_node(node);
        writer.element(&colored(0, [0.0, 0.0, 6.0, 1.0], [1.0, 0.0, 0.0, 1.0]))?;
        let blend = BlendMode::Difference;
        writer.begin_section(SectionKind::Isolated { blend })?;
        writer.element(&colored(1, [0.0, 0.0, 2.0, 1.0], [1.0; 4]))?;
        writer.element(&colored(2, [1.0, 0.0, 2.0, 1.0], [1.0; 4]))?;
        writer.end_section()?;
        // Nobody knows where they are, so each of them reads everything.
        for (key, x) in [(3, 4.0), (4, 4.0), (5, 5.0)] {
            let mesh = Payload::new(mesh(x));
            writer.custom(ElementKey(key), meshes::ID, blend, mesh)?;
        }
        Ok(())
    });
    let bounds = rpixi_core::bounds::Bounds::new(0.0, 0.0, 3.0, 1.0);
    let set = &mut stage.root().instructions;
    let (index, _) = set.sections_with_index().next().unwrap();
    set.set_section_bounds(index, bounds.clone(), bounds);
    let shown = stage.capture(6, 1).await;
    let inverse = [0, 255, 255, 255];
    let colors: Vec<_> = (0..6).map(|x| pixel(&shown, x, 0)).collect();
    assert_eq!(colors, [inverse, inverse, inverse, RED, RED, inverse]);
}

/// What an effect makes out of a backdrop of cells, at a point of the picture.
type Effect = (Filter, fn(f32, f32) -> [i32; 3]);

const SIZE: f32 = 200.0;
const CELL: f32 = 20.0;

fn cell(x: f32, y: f32) -> [i32; 3] {
    [x, y, -2.0 * CELL].map(|place| 40 + (place / CELL).floor() as i32 * 20)
}

fn effects() -> [Effect; 2] {
    let wgsl = "
        @group(0) @binding(3) var uBackTexture: texture_2d<f32>;
        @fragment fn mainFragment(@location(0) uv: vec2f) -> @location(0) vec4f {
            let shifted = uv + vec2f(20.0) * gfu.uInputSize.zw;
            return textureSample(uBackTexture, uSampler, clamp(shifted, gfu.uInputClamp.xy, gfu.uInputClamp.zw));
        }";
    let shift = Filter {
        blend_required: true,
        ..Filter::new(FilterProgram::Shader(Shader::new(fragment_source(
            "shift", wgsl,
        ))))
    };
    let difference = blend_filter(BlendMode::Difference).unwrap();
    [
        (difference, |x, y| cell(x, y).map(|channel| 255 - channel)),
        (shift, |x, y| cell(x + CELL, y + CELL)),
    ]
}

/// Ported from PixiJS v8.24.0 src/filters/__tests__/FilterSystemResolution.test.ts (MIT, see THIRD_PARTY_NOTICES.md).
async fn backdrops_line_up_with_the_input(backend: Backends) {
    use FilterResolution::{Fixed, Inherit};

    let centers: Vec<f32> = (0..10).map(|index| (index as f32 + 0.5) * CELL).collect();
    for (screen, resolution) in [
        (1.0, 1.0),
        (1.5, 1.5),
        (2.0, 2.0),
        (3.0, 3.0),
        (1.0, 3.0),
        (1.25, 1.25),
        (2.625, 2.625),
    ] {
        let mut world = World::with(RendererOptions {
            width: SIZE,
            height: SIZE,
            resolution: screen,
            ..options(backend)
        })
        .await;
        world.resolution = resolution;
        let cells: Vec<_> = (0..100)
            .map(|index| {
                let (x, y) = ((index % 10) as f32 * CELL, (index / 10) as f32 * CELL);
                let [r, g, _] = cell(x, y);
                ([x, y, CELL, CELL], (r << 16 | g << 8) as u32)
            })
            .collect();
        world.rects(world.root, &cells);
        // 100 fits into the power of two that both textures are rounded up to, 140 has one of them cut off at the
        // size of the screen instead.
        let usual = [(Fixed(1.0), 20.0, 100.0), (Fixed(1.0), 20.0, 140.0)];
        let sharp = usual.map(|(_, origin, size)| (Fixed(2.0), origin, size));
        let (setups, points) = match resolution {
            // A hair more than a whole number of pixels, and then a hair less.
            1.25 => (vec![(Inherit, 29.0, 102.0)], centers.clone()),
            2.625 => (vec![(Inherit, 6.0, 100.0)], vec![39.9, 40.0, 79.9, 80.0]),
            3.0 => (
                [&usual[..], &sharp, &[(Inherit, 20.0, 100.0)]].concat(),
                centers.clone(),
            ),
            _ => ([usual, sharp].concat(), centers.clone()),
        };
        for (filter_resolution, origin, size) in setups {
            // Between two pixels, the second effect would mix their colors.
            let count = if resolution == 2.625 { 1 } else { 2 };
            for (filter, expected) in effects().into_iter().take(count) {
                let square = world.rect(world.root, [origin, origin, size, size], 0xffffff);
                let filter = Filter {
                    resolution: filter_resolution,
                    ..filter
                };
                world.filter(square, [filter]);
                let side = (SIZE * resolution) as u32;
                let shown = world.capture(side, side).await;
                // Further to the right, the second effect reads what is behind the edge of the square.
                let inside = |center: f32| {
                    center > origin + CELL / 4.0 && center + CELL < origin + size - CELL / 4.0
                };
                let points = || points.iter().copied().filter(|point| inside(*point));
                let mut count = 0;
                for (x, y) in points().flat_map(|y| points().map(move |x| (x, y))) {
                    let place = |length: f32| (length * resolution).floor() as u32;
                    let actual = pixel(&shown, place(x), place(y));
                    for (actual, expected) in actual.into_iter().zip(expected(x, y)) {
                        assert!(
                            (i32::from(actual) - expected).abs() <= 1,
                            "{x}, {y} at {resolution} with {filter_resolution:?} and {size}"
                        );
                    }
                    count += 1;
                }
                assert!(count >= 9);
                world.scene.destroy(square).unwrap();
            }
        }
    }
}

/// The input would be rounded up to 4096 pixels, and the backdrop then to more than some devices can have.
async fn backdrops_fit_into_a_texture(backend: Backends) {
    let mut world = World::with(RendererOptions {
        width: 3000.0,
        height: 10.0,
        resolution: 2.5,
        ..options(backend)
    })
    .await;
    world.rect(world.root, [0.0, 0.0, 1500.0, 10.0], 0xff0000);
    let cover = world.rect(world.root, [0.0, 0.0, 3000.0, 10.0], 0xffffff);
    world.filter(cover, blend_filter(BlendMode::Difference));
    let shown = world.capture(7500, 25).await;
    assert_eq!(pixel(&shown, 3000, 12), [0, 255, 255, 255]);
    assert_eq!(pixel(&shown, 7499, 24), WHITE);
}

/// Outside of the picture, there is nothing, and not what the texture had before.
async fn backdrops_begin_outside_of_the_picture(backend: Backends) {
    for (shift, expected) in [(0, ["RRGG", "BBWW"]), (4, ["KKKK"; 2])] {
        let mut world = World::new(backend).await;
        let cells = [
            ([0.0, 0.0, 8.0, 8.0], 0xffffff),
            ([0.0, 0.0, 2.0, 2.0], 0xff0000),
            ([2.0, 0.0, 2.0, 2.0], 0x00ff00),
            ([0.0, 2.0, 2.0, 2.0], 0x0000ff),
        ];
        world.rects(world.root, &cells);
        let wgsl = format!(
            "@group(0) @binding(3) var uBackTexture: texture_2d<f32>;
            @fragment fn mainFragment(@location(0) uv: vec2f) -> @location(0) vec4f {{
                let place = uv - vec2f({shift}.0, 0.0) * gfu.uInputSize.zw;
                return vec4f(textureSample(uBackTexture, uSampler, place).rgb, 1.0);
            }}"
        );
        let source = fragment_source("backdrop", &wgsl);
        let filter = Filter {
            blend_required: true,
            clip_to_viewport: false,
            ..Filter::new(FilterProgram::Shader(Shader::new(source)))
        };
        let node = world.rect(world.root, [0.0, 0.0, 8.0, 8.0], 0xffffff);
        world.filter(node, [filter]);
        world.capture(8, 8).await;
        world.scene.set_position(node, [-4.0, -4.0]).unwrap();
        let shown = rows(&world.capture(8, 8).await);
        let shown = [&shown[1], &shown[2]].map(|row| &row[..4]);
        assert_eq!(shown, expected, "{shift}");
    }
}

on_all_backends!(
    all_modes_follow_their_formula,
    blending_sees_the_backdrop,
    blending_sees_the_filter_around,
    views_are_blended_one_after_the_other,
    cached_groups_are_blended_as_a_whole,
    sections_and_pipes_are_blended,
    backdrops_line_up_with_the_input,
    backdrops_begin_outside_of_the_picture,
    backdrops_fit_into_a_texture,
);

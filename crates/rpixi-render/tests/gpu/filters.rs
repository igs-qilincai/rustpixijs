//! Filters in scenes: where they apply, what they can read, and what they look like.

use std::cell::RefCell;
use std::rc::Rc;

use rpixi_core::graphics::Graphics;
use rpixi_core::interface::{
    Filter, FilterProgram, FilterResolution, NodeId, Payload, PipeId, RenderError, Shader,
    ShaderResource, ShaderSource, TextureDescriptor, UniformGroup, UniformValue,
};
use rpixi_core::math::Point;
use rpixi_core::scene::Sprite;
use rpixi_core::shapes::Rectangle;
use rpixi_render::filter::{
    AlphaFilter, BlurFilter, ColorMatrixFilter, DisplacementFilter, FilterUniforms, NoiseFilter,
    fragment_source,
};
use rpixi_render::registry::{FilterPass, FilterPipe, PipeContext};
use rpixi_render::wgpu::{Backends, CommandEncoder};

use crate::harness::{GREEN, NEAREST, assert_near, image, on_all_backends, pixel, texture};
use crate::world::World;

/// Draws its input and writes down what its shader got.
struct Probe {
    shader: Shader,
    seen: Rc<RefCell<Vec<FilterUniforms>>>,
}

const PROBE: PipeId = PipeId("probe");

impl Probe {
    fn add_to(world: &mut World) -> Rc<RefCell<Vec<FilterUniforms>>> {
        let seen = Rc::default();
        let copy = "@fragment fn mainFragment(@location(0) uv: vec2f) -> @location(0) vec4f {
            return textureSample(uTexture, uSampler, uv);
        }";
        let probe = Self {
            shader: Shader::new(fragment_source("probe", copy)),
            seen: Rc::clone(&seen),
        };
        world.renderer.extensions().add_filter(PROBE, probe);
        seen
    }

    fn filter() -> Filter {
        Filter::new(FilterProgram::Pipe {
            pipe: PROBE,
            parameters: Payload::new(()),
        })
    }
}

impl FilterPipe for Probe {
    fn apply(
        &mut self,
        ctx: &mut PipeContext<'_>,
        encoder: &mut CommandEncoder,
        pass: &FilterPass<'_>,
    ) -> Result<(), RenderError> {
        self.seen.borrow_mut().push(pass.uniforms);
        ctx.draw_filter(encoder, pass, &self.shader, pass.filter.blend, &[])
    }

    fn reset(&mut self) {}
}

fn at(filter: Filter, resolution: f32) -> Filter {
    Filter {
        resolution: FilterResolution::Fixed(resolution),
        ..filter
    }
}

fn disabled(filter: Filter) -> Filter {
    Filter {
        enabled: false,
        ..filter
    }
}

fn alpha(alpha: f32) -> Filter {
    AlphaFilter::new(alpha).filter()
}

/// The global frames in the order in which the filters ran.
async fn global_frames(world: &mut World, width: u32, height: u32) -> Vec<[f32; 4]> {
    let seen = Probe::add_to(world);
    world.capture(width, height).await;
    let seen = seen.borrow();
    seen.iter().map(|seen| seen.global_frame).collect()
}

// The next four are ported from PixiJS v8.24.0 src/filters/__tests__/FilterSystemStack.test.ts.

async fn nested_filters_survive_a_resize(backend: Backends) {
    let mut world = World::new(backend).await;
    world.renderer.resize(301.0, 201.0, 1.0);
    let parent = world.container(world.root, 0.0, 0.0);
    let child = world.rect(parent, [0.0, 0.0, 301.0, 201.0], 0x44aaff);
    world.filter(parent, [alpha(0.9)]);
    world.filter(child, [alpha(0.9)]);
    let grey = 34.0 / 255.0;
    let options = |width, height| rpixi_core::interface::CaptureOptions {
        clear: [grey, grey, grey, 1.0],
        ..image(width, height)
    };
    world.capture_with(&options(301, 201)).await;
    world.renderer.resize(347.0, 229.0, 1.0);
    let picture = world.capture_with(&options(347, 229)).await;
    assert_near(pixel(&picture, 150, 100), [62, 144, 213, 255], 1);
    assert_near(pixel(&picture, 340, 100), [34, 34, 34, 255], 0);
}

async fn nested_filters_know_the_closest_filter_around(backend: Backends) {
    let mut world = World::new(backend).await;
    let grandparent = world.container(world.root, 0.0, 0.0);
    let parent = world.container(grandparent, 0.0, 0.0);
    let child = world.rect(parent, [0.0, 0.0, 256.0, 256.0], 0x44aaff);
    world.filter(child, [Probe::filter()]);
    world.filter(parent, [at(alpha(1.0), 2.0)]);
    let whole = |resolution: f32| [0.0, 0.0, 256.0 * resolution, 256.0 * resolution];
    assert_eq!(global_frames(&mut world, 256, 256).await, [whole(2.0)]);

    // Disabled filters do not count.
    world.filter(parent, [disabled(at(alpha(1.0), 2.0))]);
    assert_eq!(global_frames(&mut world, 256, 256).await, [whole(1.0)]);
    world.filter(grandparent, [at(alpha(1.0), 2.0)]);
    assert_eq!(global_frames(&mut world, 256, 256).await, [whole(2.0)]);
}

async fn only_the_last_pass_is_inside_of_the_filter_around(backend: Backends) {
    let mut world = World::new(backend).await;
    let parent = world.container(world.root, 40.0, 30.0);
    let child = world.rect(parent, [0.0, 0.0, 100.0, 50.0], 0x44aaff);
    world.filter(parent, [at(alpha(1.0), 2.0)]);
    world.filter(child, [Probe::filter(), Probe::filter()]);
    let frames = global_frames(&mut world, 256, 256).await;
    assert_eq!(
        frames,
        [[0.0, 0.0, 512.0, 512.0], [80.0, 60.0, 512.0, 512.0]]
    );
}

async fn uniforms_describe_input_and_output(backend: Backends) {
    let mut world = World::new(backend).await;
    let node = world.rect(world.root, [10.0, 20.0, 100.0, 50.0], 0x44aaff);
    let filter = Filter {
        padding: 5.0,
        ..at(Probe::filter(), 2.0)
    };
    world.filter(node, [filter.clone(), filter]);
    let seen = Probe::add_to(&mut world);
    world.capture(200, 150).await;
    let seen = seen.borrow();
    // 120 by 70 units, in pixels and rounded up.
    let (width, height) = (256.0, 256.0);
    let first = FilterUniforms {
        input_size: [128.0, 128.0, 1.0 / 128.0, 1.0 / 128.0],
        input_pixel: [width, height, 1.0 / width, 1.0 / height],
        input_clamp: [
            0.5 / width,
            0.5 / height,
            120.0 / 128.0 - 0.5 / width,
            70.0 / 128.0 - 0.5 / height,
        ],
        output_frame: [0.0, 0.0, 120.0, 70.0],
        global_frame: [0.0, 0.0, 200.0, 150.0],
        output_texture: [120.0, 70.0, -1.0, 0.0],
    };
    let last = FilterUniforms {
        output_frame: [0.0, 10.0, 120.0, 70.0],
        output_texture: [200.0, 150.0, -1.0, 0.0],
        ..first
    };
    assert_eq!(*seen, [first, last]);
}

async fn shaders_of_pixi_work_as_they_are(backend: Backends) {
    // The struct is that of the filters in PixiJS. The vertex shader passes on more than the coordinates.
    let wgsl = "
        struct GlobalFilterUniforms {
          uInputSize:vec4<f32>,
          uInputPixel:vec4<f32>,
          uInputClamp:vec4<f32>,
          uOutputFrame:vec4<f32>,
          uGlobalFrame:vec4<f32>,
          uOutputTexture:vec4<f32>,
        };
        @group(0) @binding(0) var<uniform> gfu: GlobalFilterUniforms;
        @group(0) @binding(1) var uTexture: texture_2d<f32>;
        @group(0) @binding(2) var uSampler : sampler;
        struct VSOutput {
            @builtin(position) position: vec4<f32>,
            @location(0) uv : vec2<f32>,
            @location(1) local : vec2<f32>,
        };
        @vertex
        fn mainVertex(@location(0) aPosition : vec2<f32>) -> VSOutput {
            var position = aPosition * gfu.uOutputFrame.zw + gfu.uOutputFrame.xy;
            position.x = position.x * (2.0 / gfu.uOutputTexture.x) - 1.0;
            position.y = position.y * (2.0*gfu.uOutputTexture.z / gfu.uOutputTexture.y) - gfu.uOutputTexture.z;
            return VSOutput(
                vec4(position, 0.0, 1.0),
                aPosition * (gfu.uOutputFrame.zw * gfu.uInputSize.zw),
                aPosition,
            );
        }
        @fragment
        fn mainFragment(input: VSOutput) -> @location(0) vec4<f32> {
            return vec4(input.local, textureSample(uTexture, uSampler, input.uv).r, 1.0);
        }";
    let source = ShaderSource::with_entry_points("custom", wgsl, "mainVertex", "mainFragment");
    let mut world = World::new(backend).await;
    let node = world.rect(world.root, [4.0, 4.0, 10.0, 10.0], 0xff0000);
    world.filter(
        node,
        [Filter::new(FilterProgram::Shader(Shader::new(source)))],
    );
    let picture = world.capture(16, 16).await;
    assert_eq!(pixel(&picture, 3, 4), [0; 4]);
    assert_near(pixel(&picture, 4, 4), [13, 13, 255, 255], 1);
    assert_near(pixel(&picture, 13, 4), [242, 13, 255, 255], 1);
    assert_near(pixel(&picture, 4, 13), [13, 242, 255, 255], 1);
}

async fn uniforms_of_filters_can_have_any_size(backend: Backends) {
    // 4 bytes, and 24 with a gap after the first one.
    let wgsl = "
        struct Strength { uStrength: f32 }
        struct Look { uRed: f32, uShift: vec2f, uBlue: f32 }
        @group(1) @binding(0) var<uniform> strength: Strength;
        @group(1) @binding(1) var<uniform> look: Look;
        @fragment fn mainFragment(@location(0) uv: vec2f) -> @location(0) vec4f {
            let texel = textureSample(uTexture, uSampler, uv + look.uShift * gfu.uInputSize.zw);
            return vec4f(look.uRed, texel.g, look.uBlue, 1.0) * strength.uStrength;
        }";
    let strength = UniformGroup::new([("uStrength", UniformValue::F32(1.0))]);
    let look = UniformGroup::new([
        ("uRed", UniformValue::F32(0.2)),
        ("uShift", [4.0, 0.0].into()),
        ("uBlue", UniformValue::F32(0.6)),
    ]);
    let shader = Shader::new(fragment_source("any size", wgsl))
        .with("strength", ShaderResource::Uniforms(strength.clone()))
        .with("look", ShaderResource::Uniforms(look));
    let mut world = World::new(backend).await;
    let node = world.container(world.root, 0.0, 0.0);
    world.rect(node, [0.0, 0.0, 8.0, 8.0], 0x000000);
    world.rect(node, [8.0, 0.0, 8.0, 8.0], 0x00ff00);
    world.filter(node, [Filter::new(FilterProgram::Shader(shader))]);
    let picture = world.capture(16, 8).await;
    assert_near(pixel(&picture, 3, 4), [51, 0, 153, 255], 1);
    assert_near(pixel(&picture, 4, 4), [51, 255, 153, 255], 1);
    strength.set("uStrength", 0.0).unwrap();
    assert_eq!(pixel(&world.capture(16, 8).await, 4, 4), [0; 4]);
}

async fn filters_see_what_is_just_outside(backend: Backends) {
    // The square ends outside of the picture. Its blur at the border is that of the whole square, because the padding
    // is added after the square was cut off.
    let mut world = World::new(backend).await;
    let node = world.rect(world.root, [0.0, 0.0, 200.0, 40.0], 0xffffff);
    let blur = BlurFilter::new(4.0);
    world.filter(node, [blur.filter()]);
    let inside = world.capture(64, 40).await;
    assert_near(pixel(&inside, 63, 20), [255; 4], 0);
    // At the other edges it fades out.
    assert!(pixel(&inside, 0, 20)[3] < 200);
}

async fn empty_areas_leave_the_content_alone(backend: Backends) {
    let mut world = World::new(backend).await;
    let node = world.rect(world.root, [0.0, 0.0, 8.0, 8.0], 0x00ff00);
    world.filter(node, [alpha(0.0)]);
    let picture = world.capture(8, 8).await;
    assert_eq!(pixel(&picture, 4, 4), [0; 4]);
    for area in [
        Rectangle::new(0.0, 0.0, 0.0, 0.0),
        Rectangle::new(100.0, 0.0, 8.0, 8.0),
    ] {
        let mut effects = world.scene.effects(node).cloned().unwrap();
        effects.filter_area = Some(area);
        world.scene.set_effects(node, effects).unwrap();
        let picture = world.capture(8, 8).await;
        assert_eq!(pixel(&picture, 4, 4), GREEN, "{area:?}");
    }
}

fn two_circles(world: &mut World, parent: NodeId, [x, y]: [f32; 2]) -> NodeId {
    let small = world.container(parent, x, y);
    let graphics = Graphics::new();
    graphics.circle(14.0, 14.0, 14.0).fill(0x44ff88);
    graphics.circle(286.0, 286.0, 14.0).fill(0x44ff88);
    world.add(small, graphics);
    small
}

/// Ported from PixiJS v8.24.0 src/filters/defaults/blur/__tests__/BlurFilterRendering.test.ts, like the next one.
async fn blurs_do_not_read_what_others_left(backend: Backends) {
    for quality in [1, 4] {
        let mut world = World::new(backend).await;
        let root = world.root;
        let small = two_circles(&mut world, root, [600.0, 50.0]);
        let blur = BlurFilter::new(30.0);
        blur.set_quality(quality);
        world.filter(small, [blur.filter()]);
        let expected = world.capture(1000, 560).await;

        let big = world.container(world.root, 20.0, 50.0);
        world.scene.add_child_at(world.root, big, 0).unwrap();
        world.rect(big, [0.0, 0.0, 460.0, 460.0], 0xffffff);
        world.filter(big, [BlurFilter::new(8.0).filter()]);
        let actual = world.capture(1000, 560).await;
        let mut max_alpha = 0;
        for y in 0..560 {
            for x in 540..1000 {
                let color = pixel(&expected, x, y);
                max_alpha = max_alpha.max(color[3]);
                assert_near(pixel(&actual, x, y), color, 1);
            }
        }
        assert!(max_alpha > 0);
    }
}

async fn blurs_can_repeat_the_edge(backend: Backends) {
    for quality in [1, 4] {
        let mut world = World::new(backend).await;
        let node = world.rect(world.root, [0.0, 0.0, 40.0, 40.0], 0xffffff);
        let blur = BlurFilter::new(8.0);
        blur.set_quality(quality);
        world.filter(node, [blur.filter()]);
        let faded = world.capture(40, 40).await;
        assert!(pixel(&faded, 0, 0)[3] < 200);
        // The values are shared with the filter of the node.
        blur.set_repeat_edge_pixels(true);
        let picture = world.capture(40, 40).await;
        assert!(picture.pixels.iter().all(|value| *value >= 253));
    }
}

/// What is left of a line after a pass with the kernel of five pixels, computed here.
async fn blurs_add_up_the_kernel(backend: Backends) {
    const KERNEL: [f32; 5] = [0.153388, 0.221461, 0.250301, 0.221461, 0.153388];
    let mut world = World::new(backend).await;
    let node = world.rect(world.root, [20.0, 0.0, 1.0, 9.0], 0xffffff);
    let blur = BlurFilter::new(3.0);
    blur.set_strength_y(0.0);
    blur.set_quality(1);
    world.filter(node, [blur.filter()]);
    let picture = world.capture(41, 9).await;
    for x in 0..41_u32 {
        let distance = (i64::from(x) - 20) as f32 / 3.0;
        let weight = match (distance + 2.0) as usize {
            index if distance.fract() == 0.0 && distance.abs() <= 2.0 => KERNEL[index],
            _ => 0.0,
        };
        let alpha = (weight * 255.0).round() as u8;
        let [.., actual] = pixel(&picture, x, 4);
        assert!(
            actual.abs_diff(alpha) <= 1,
            "{x}: {actual} instead of {alpha}"
        );
    }
}

async fn colors_go_through_the_matrix(backend: Backends) {
    let mut world = World::new(backend).await;
    let node = world.rect(world.root, [0.0, 0.0, 4.0, 4.0], 0x3366cc);
    let filter = ColorMatrixFilter::new();
    world.filter(node, [filter.filter()]);
    let expected = |filter: &ColorMatrixFilter| {
        let matrix = filter.matrix();
        let color = [0x33, 0x66, 0xcc, 0xff].map(|channel| channel as f32 / 255.0);
        let row = |index: usize| {
            let factors = &matrix[index * 5..index * 5 + 5];
            let sum: f32 = factors.iter().zip(color).map(|(a, b)| a * b).sum();
            sum + factors[4]
        };
        let result = [row(0), row(1), row(2)];
        std::array::from_fn(|index| match index {
            3 => 255,
            _ => {
                let mixed = color[index] + (result[index] - color[index]) * filter.alpha();
                (mixed.clamp(0.0, 1.0) * 255.0).round() as u8
            }
        })
    };
    assert_near(
        pixel(&world.capture(4, 4).await, 1, 1),
        [0x33, 0x66, 0xcc, 255],
        0,
    );
    filter.hue(90.0, false);
    assert_near(
        pixel(&world.capture(4, 4).await, 1, 1),
        expected(&filter),
        1,
    );
    filter.technicolor(true);
    assert_near(
        pixel(&world.capture(4, 4).await, 1, 1),
        expected(&filter),
        1,
    );
    filter.sepia(false);
    filter.set_alpha(0.4);
    assert_near(
        pixel(&world.capture(4, 4).await, 1, 1),
        expected(&filter),
        1,
    );
    filter.set_alpha(0.0);
    assert_near(
        pixel(&world.capture(4, 4).await, 1, 1),
        [0x33, 0x66, 0xcc, 255],
        0,
    );
}

async fn noise_follows_its_formula(backend: Backends) {
    let mut world = World::new(backend).await;
    let node = world.rect(world.root, [2.0, 2.0, 12.0, 12.0], 0x808080);
    let filter = NoiseFilter::with_seed(0.5, 0.25);
    world.filter(node, [filter.filter()]);
    let picture = world.capture(16, 16).await;
    assert_eq!(pixel(&picture, 1, 1), [0; 4]);
    let values: Vec<u8> = (2..14)
        .flat_map(|y| (2..14).map(move |x| (x, y)))
        .map(|(x, y)| {
            let [r, g, b, a] = pixel(&picture, x, y);
            assert!(r == g && g == b && a == 255);
            r
        })
        .collect();
    // Half of the noise is 64 in both directions.
    assert!(values.iter().all(|value| (63..=193).contains(value)));
    let different: std::collections::HashSet<_> = values.iter().collect();
    assert!(different.len() > 30, "{}", different.len());
    assert_eq!(world.capture(16, 16).await.pixels, picture.pixels);
    filter.set_seed(0.75);
    assert_ne!(world.capture(16, 16).await.pixels, picture.pixels);
}

/// A map that says the same everywhere moves everything by a known distance, in the direction of the sprite.
async fn displacements_have_the_right_direction(backend: Backends) {
    let mut world = World::new(backend).await;
    let content = world.container(world.root, 0.0, 0.0);
    world.rect(content, [0.0, 0.0, 40.0, 40.0], 0x000000);
    world.rect(content, [20.0, 20.0, 1.0, 1.0], 0xffffff);
    // Red is at the upper end, and green in the middle.
    let map = texture(&mut world.scene.textures, 1, &[[255, 128, 0, 255]]);
    let sprite = world.add(world.root, Sprite::new(map));
    world.scene.set_scale(sprite, [40.0, 40.0]).unwrap();
    let filter = DisplacementFilter::new(&mut world.scene, sprite).unwrap();
    filter.set_scale([10.0, 10.0]);
    world.filter(content, [filter.filter()]);

    // Pixels come from half of the scale away: those at 15 from 20.
    let find = |picture: &rpixi_core::interface::CapturedImage| {
        let bright = |(x, y): &(u32, u32)| pixel(picture, *x, *y)[0] > 128;
        let all = (0..40).flat_map(|y| (0..40).map(move |x| (x, y)));
        all.filter(bright).collect::<Vec<_>>()
    };
    assert_eq!(find(&world.capture(40, 40).await), [(15, 20)]);
    // The direction turns with the sprite, and its size has no influence.
    world.scene.set_angle(sprite, 90.0).unwrap();
    world.scene.set_position(sprite, [40.0, 0.0]).unwrap();
    assert_eq!(find(&world.capture(40, 40).await), [(20, 15)]);
    filter.set_scale(Point::new(10.0, -20.0));
    assert_eq!(find(&world.capture(40, 40).await), [(20, 30)]);
    // Without the sprite, nothing moves.
    world.scene.destroy(sprite).unwrap();
    assert_eq!(find(&world.capture(40, 40).await), [(20, 20)]);
}

/// The map lies exactly where the sprite is.
async fn displacement_maps_are_where_their_sprite_is(backend: Backends) {
    let mut world = World::new(backend).await;
    let content = world.container(world.root, 0.0, 0.0);
    for column in 0..8 {
        let color = 0x200000 * column;
        world.rect(content, [column as f32 * 4.0, 0.0, 4.0, 32.0], color);
    }
    // Nothing moves on the left half of the map.
    let pixels = [[128, 128, 0, 255], [255, 128, 0, 255]];
    let descriptor = TextureDescriptor {
        style: NEAREST,
        ..TextureDescriptor::new(2, 1)
    };
    let textures = &mut world.scene.textures;
    let map = textures
        .create(descriptor, pixels.as_flattened().to_vec())
        .unwrap();
    let parent = world.container(world.root, 2.0, 0.0);
    let sprite = world.add(parent, Sprite::new(map));
    world.scene.set_position(sprite, [6.0, 0.0]).unwrap();
    world.scene.set_scale(sprite, [8.0, 32.0]).unwrap();
    let filter = DisplacementFilter::new(&mut world.scene, sprite).unwrap();
    filter.set_scale([8.0, 8.0]);
    world.filter(content, [filter.filter()]);
    let picture = world.capture(32, 32).await;
    let red = |x| pixel(&picture, x, 16)[0];
    // From 8 to 16 is the first half of the map, and the other one goes on after its end.
    assert_eq!([red(9), red(14)], [0x40, 0x60]);
    assert_eq!([red(17), red(22), red(25)], [0xa0, 0xc0, 0xe0]);
}

async fn anchors_move_the_map(backend: Backends) {
    let mut world = World::new(backend).await;
    let node = world.rect(world.root, [0.0, 0.0, 16.0, 16.0], 0xffffff);
    let map = world.scene.textures.create(
        TextureDescriptor {
            style: NEAREST,
            ..TextureDescriptor::new(2, 1)
        },
        [[255, 128, 0, 255], [128, 128, 0, 255]]
            .as_flattened()
            .to_vec(),
    );
    let sprite = world.add(world.root, {
        let mut sprite = Sprite::new(map.unwrap());
        sprite.set_anchor(Point::new(0.5, 0.5));
        sprite
    });
    world.scene.set_position(sprite, [8.0, 8.0]).unwrap();
    world.scene.set_scale(sprite, [8.0, 16.0]).unwrap();
    let filter = DisplacementFilter::new(&mut world.scene, sprite).unwrap();
    assert!(!world.scene.renderable(sprite));
    // Everything on the left comes from far to the right, where it ends with the last pixel.
    filter.set_scale([1000.0, 0.0]);
    world.filter(node, [filter.filter()]);
    world.rect(node, [12.0, 0.0, 4.0, 16.0], 0x00ff00);
    let picture = world.capture(16, 16).await;
    assert_eq!(pixel(&picture, 2, 8), GREEN);
    // Half of 255 is no whole number, so the other half moves everything by two pixels.
    assert_eq!(pixel(&picture, 9, 8), [255; 4]);
}

on_all_backends!(
    nested_filters_survive_a_resize,
    nested_filters_know_the_closest_filter_around,
    only_the_last_pass_is_inside_of_the_filter_around,
    uniforms_describe_input_and_output,
    shaders_of_pixi_work_as_they_are,
    uniforms_of_filters_can_have_any_size,
    filters_see_what_is_just_outside,
    empty_areas_leave_the_content_alone,
    blurs_do_not_read_what_others_left,
    blurs_can_repeat_the_edge,
    blurs_add_up_the_kernel,
    colors_go_through_the_matrix,
    noise_follows_its_formula,
    displacements_have_the_right_direction,
    displacement_maps_are_where_their_sprite_is,
    anchors_move_the_map,
);

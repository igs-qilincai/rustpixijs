//! Filters in scenes: where they apply, what they can read, and what they look like.

use std::cell::RefCell;
use std::rc::Rc;

use rpixi_core::graphics::Graphics;
use rpixi_core::interface::{
    BlendMode, CaptureOptions, Effects, Filter, FilterAntialias, FilterProgram, FilterResolution,
    FrameInput, NodeId, Payload, PipeId, RenderError, Shader, ShaderResource, ShaderSource,
    Texture, TextureDescriptor, TextureFrame, TextureId, UniformGroup, UniformValue,
};
use rpixi_core::math::Point;
use rpixi_core::scene::{RenderLayer, Sprite};
use rpixi_core::shapes::Rectangle;
use rpixi_render::RendererOptions;
use rpixi_render::filter::{
    AlphaFilter, BlurFilter, ColorMatrixFilter, DisplacementFilter, FilterUniforms, NoiseFilter,
    blend_filter, fragment_source,
};
use rpixi_render::registry::{FilterPass, FilterPipe, PipeContext};
use rpixi_render::shader::ShaderInput;
use rpixi_render::wgpu::{Backends, CommandEncoder, FilterMode, Sampler, SamplerDescriptor};

use crate::harness::*;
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

/// Shows the red of `uFirst` and the blue of `uSecond`. One of them is the input, and the other one a texture of the shader.
struct Pair {
    source: ShaderSource,
    other: TextureId,
}

impl FilterPipe for Pair {
    fn apply(
        &mut self,
        ctx: &mut PipeContext<'_>,
        encoder: &mut CommandEncoder,
        pass: &FilterPass<'_>,
    ) -> Result<(), RenderError> {
        let names = match pass.parameters.get() {
            Some(true) => ["uSecond", "uFirst"],
            _ => ["uFirst", "uSecond"],
        };
        let shader =
            Shader::new(self.source.clone()).with(names[1], ShaderResource::Texture(self.other));
        let inputs = [(names[0], ShaderInput::Texture(pass.input))];
        ctx.draw_filter(encoder, pass, &shader, pass.filter.blend, &inputs)
    }

    fn reset(&mut self) {}
}

/// Shows the red between two pixels, as the first of two samplers sees it, and the blue as the second one does.
struct TwoSamplers {
    shader: Shader,
    samplers: Option<[Sampler; 2]>,
}

impl FilterPipe for TwoSamplers {
    fn apply(
        &mut self,
        ctx: &mut PipeContext<'_>,
        encoder: &mut CommandEncoder,
        pass: &FilterPass<'_>,
    ) -> Result<(), RenderError> {
        let samplers = self.samplers.get_or_insert_with(|| {
            [FilterMode::Nearest, FilterMode::Linear].map(|filter| {
                ctx.gpu.device().create_sampler(&SamplerDescriptor {
                    mag_filter: filter,
                    ..SamplerDescriptor::default()
                })
            })
        });
        let [first, second] = match pass.parameters.get() {
            Some(true) => [&samplers[1], &samplers[0]],
            _ => [&samplers[0], &samplers[1]],
        };
        let inputs = [
            ("uFirst", ShaderInput::Sampler(first)),
            ("uSecond", ShaderInput::Sampler(second)),
            ("uSame", ShaderInput::Texture(pass.input)),
        ];
        ctx.draw_filter(encoder, pass, &self.shader, pass.filter.blend, &inputs)
    }

    fn reset(&mut self) {
        self.samplers = None;
    }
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

/// The same uniforms at another binding need another bind group.
async fn filters_can_share_uniforms(backend: Backends) {
    let color = UniformGroup::new([("uColor", UniformValue::Vec4([0.0, 1.0, 0.0, 1.0]))]);
    let mut world = World::new(backend).await;
    for binding in [0_u8, 1] {
        let wgsl = format!(
            "struct Look {{ uColor: vec4f }}
            @group(1) @binding({binding}) var<uniform> look: Look;
            @fragment fn mainFragment(@location(0) uv: vec2f) -> @location(0) vec4f {{
                return textureSample(uTexture, uSampler, uv) * look.uColor;
            }}"
        );
        let source = fragment_source(format!("at {binding}"), &wgsl);
        let shader = Shader::new(source).with("look", ShaderResource::Uniforms(color.clone()));
        let node = world.rect(world.root, [binding.into(), 0.0, 1.0, 1.0], 0xffffff);
        world.filter(node, [Filter::new(FilterProgram::Shader(shader))]);
    }
    assert_eq!(rows(&world.capture(3, 1).await), ["GG."]);
}

/// Gives its shader more uniforms than that has, as many bytes as the parameters say.
struct Padded(Shader);

impl FilterPipe for Padded {
    fn apply(
        &mut self,
        ctx: &mut PipeContext<'_>,
        encoder: &mut CommandEncoder,
        pass: &FilterPass<'_>,
    ) -> Result<(), RenderError> {
        let mut floats = vec![0.0_f32; pass.parameters.get::<usize>().copied().unwrap_or(4)];
        floats[1] = 1.0;
        floats[3] = 1.0;
        let inputs = [("look", ShaderInput::Uniforms(bytemuck::cast_slice(&floats)))];
        ctx.draw_filter(encoder, pass, &self.0, pass.filter.blend, &inputs)
    }

    fn reset(&mut self) {}
}

/// Uniforms of a frame share a buffer. Close to its end, there is only room for a binding that is not too large.
async fn uniforms_of_different_sizes_share_a_buffer(backend: Backends) {
    let wgsl = "struct Look { uColor: vec4f }
        @group(1) @binding(0) var<uniform> look: Look;
        @fragment fn mainFragment(@location(0) uv: vec2f) -> @location(0) vec4f {
            return textureSample(uTexture, uSampler, uv) * look.uColor;
        }";
    let pipe = PipeId("padded");
    let mut world = World::new(backend).await;
    let padded = Padded(Shader::new(fragment_source("padded", wgsl)));
    world.renderer.extensions().add_filter(pipe, padded);
    for (x, floats) in [(0.0, 4096_usize), (1.0, 4096), (2.0, 4096), (3.0, 4)] {
        let parameters = Payload::new(floats);
        let node = world.rect(world.root, [x, 0.0, 1.0, 1.0], 0xffffff);
        world.filter(
            node,
            [Filter::new(FilterProgram::Pipe { pipe, parameters })],
        );
    }
    for _ in 0..2 {
        assert_eq!(rows(&world.capture(5, 1).await), ["GGGG."]);
    }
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

/// A filter that looks elsewhere shows what is outside of the picture, even if it has a mode that reads the backdrop.
async fn filters_can_show_what_is_outside(backend: Backends) {
    let mirror = "@fragment fn mainFragment(@location(0) uv: vec2f) -> @location(0) vec4f {
        let end = gfu.uOutputFrame.z * gfu.uInputSize.z;
        return textureSample(uTexture, uSampler, vec2f(end - uv.x, uv.y));
    }";
    for blend in [BlendMode::Normal, BlendMode::Difference] {
        let mut world = World::new(backend).await;
        let parent = world.container(world.root, 0.0, 0.0);
        world.rect(parent, [0.0, 0.0, 8.0, 8.0], 0x00ff00);
        let outside = world.rect(parent, [-8.0, 0.0, 8.0, 8.0], 0xff0000);
        world.scene.set_blend(outside, blend).unwrap();
        let shader = Shader::new(fragment_source("mirror", mirror));
        let filter = Filter {
            clip_to_viewport: false,
            ..Filter::new(FilterProgram::Shader(shader))
        };
        world.filter(parent, [filter]);
        let shown = world.capture(8, 8).await;
        assert_eq!(pixel(&shown, 4, 4), RED, "{blend:?}");
    }
}

/// Like in PixiJS, nodes in a layer count where it is, and not where their parent is.
async fn filters_cover_what_layers_draw(backend: Backends) {
    let mut world = World::new(backend).await;
    let seen = Probe::add_to(&mut world);
    let frame = async |world: &mut World| {
        seen.borrow_mut().clear();
        world.capture(32, 8).await;
        let seen = seen.borrow();
        seen.iter()
            .map(|seen| seen.output_frame)
            .collect::<Vec<_>>()
    };
    let elsewhere = world.container(world.root, 8.0, 0.0);
    let node = world.rect(elsewhere, [0.0, 0.0, 4.0, 4.0], 0xff0000);
    let filtered = world.container(world.root, 0.0, 0.0);
    let inner = world.container(filtered, 0.0, 0.0);
    let [layer, outside] = [inner, world.root].map(|parent| world.add(parent, RenderLayer::new()));
    world.filter(filtered, [Probe::filter()]);
    assert!(frame(&mut world).await.is_empty());
    world.scene.attach_to_layer(layer, node).unwrap();
    assert_eq!(frame(&mut world).await, [[8.0, 0.0, 4.0, 4.0]]);

    // Nothing happens below the node with the filter.
    world.scene.set_position(elsewhere, [16.0, 0.0]).unwrap();
    assert_eq!(frame(&mut world).await, [[16.0, 0.0, 4.0, 4.0]]);

    let own = world.rect(filtered, [0.0, 0.0, 2.0, 2.0], 0x00ff00);
    assert_eq!(frame(&mut world).await, [[0.0, 0.0, 20.0, 4.0]]);
    world.scene.attach_to_layer(outside, own).unwrap();
    assert_eq!(frame(&mut world).await, [[16.0, 0.0, 4.0, 4.0]]);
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

/// Textures are often larger than what was copied into them, but the pixel next to it can count as well.
async fn backdrops_do_not_read_what_others_left(backend: Backends) {
    let with = |filter, resolution| Filter {
        resolution: FilterResolution::Fixed(resolution),
        antialias: FilterAntialias::On,
        ..filter
    };
    let keep = || AlphaFilter::new(1.0).filter();
    let difference = || blend_filter(BlendMode::Difference).unwrap();
    // The edge is within a pixel of the target, for which the shader runs as well. Or the copy is magnified for another
    // filter, which mixes two pixels.
    for (around, filters, start) in [
        (1.5, vec![with(difference(), 1.0)], 5.0),
        (1.0, vec![with(difference(), 2.0), with(keep(), 2.0)], 4.0),
    ] {
        let draw = |world: &mut World, [start, length]: [f32; 2], color| {
            let parent = world.container(world.root, 0.0, 0.0);
            world.rect(parent, [0.0, 0.0, 32.0, 32.0], color);
            let node = world.rect(parent, [start, start, length, length], 0x000000);
            world.filter(node, filters.clone());
            world.filter(parent, [with(keep(), around)]);
            parent
        };
        let mut world = World::new(backend).await;
        // Needs textures of the same size, and more of them.
        let old = draw(&mut world, [4.0, 16.0], 0xff0000);
        world.capture(32, 32).await;
        world.scene.destroy(old).unwrap();
        draw(&mut world, [start, 10.0], 0x0000ff);
        let used = world.capture(32, 32).await;
        // The difference to black is what was there.
        assert_eq!(rows(&used), [&*"B".repeat(32); 32], "{around}");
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
    // The noise fades with the content.
    world.scene.set_alpha(node, 0.25).unwrap();
    let picture = world.capture(16, 16).await;
    for (x, y) in (2..14).flat_map(|y| (2..14).map(move |x| (x, y))) {
        let [r, _, _, a] = pixel(&picture, x, y);
        assert!(
            (60..=196).contains(&r) && (63..=64).contains(&a),
            "{r}, {a}"
        );
    }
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

/// The map lies exactly where the sprite is, in render groups too, and after filters that follow nothing.
async fn displacement_maps_are_where_their_sprite_is(backend: Backends) {
    let mut world = World::new(backend).await;
    let group = world.container(world.root, 4.0, 0.0);
    world.scene.set_render_group(group, true).unwrap();
    let content = world.container(group, -4.0, 0.0);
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
    let parent = world.container(group, -2.0, 0.0);
    let sprite = world.add(parent, Sprite::new(map));
    world.scene.set_position(sprite, [6.0, 0.0]).unwrap();
    world.scene.set_scale(sprite, [8.0, 32.0]).unwrap();
    let filter = DisplacementFilter::new(&mut world.scene, sprite).unwrap();
    filter.set_scale([8.0, 8.0]);
    world.filter(content, [AlphaFilter::new(1.0).filter(), filter.filter()]);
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

/// The visible part is as large for them as for everything else.
async fn sharp_filters_do_not_cut_those_inside(backend: Backends) {
    for resolution in [0.5, 1.0, 2.0, 4.0] {
        let mut world = World::new(backend).await;
        let outer = world.container(world.root, 0.0, 0.0);
        let inner = world.rect(outer, [-8.0, -8.0, 64.0, 64.0], 0xff0000);
        world.filter(outer, [at(alpha(1.0), resolution)]);
        world.filter(inner, [alpha(1.0)]);
        let shown = world.capture(32, 32).await;
        assert!(
            shown.pixels.chunks(4).all(|pixel| pixel == RED),
            "{resolution}"
        );
    }
}

/// Ported from PixiJS v8.24.0 src/filters/__tests__/FilterEffect.test.ts.
async fn instructions_are_only_written_again_if_filters_begin_or_end(backend: Backends) {
    let mut world = World::new(backend).await;
    let rect = world.rect(world.root, [0.0, 0.0, 1.0, 1.0], 0xffffff);
    let quarter = alpha(0.25);
    for (filters, is_rebuilt) in [
        (Some(vec![]), true),
        (Some(vec![quarter.clone()]), true),
        (Some(vec![quarter.clone(), quarter.clone()]), false),
        (Some(vec![alpha(0.5)]), false),
        (Some(vec![]), true),
        (None, false),
        (Some(vec![quarter]), true),
    ] {
        let count = filters.as_ref().map_or(0, Vec::len);
        let effects = Effects {
            filters: filters.map(Rc::from),
            ..Effects::default()
        };
        world.scene.set_effects(rect, effects).unwrap();
        let report = world.scene.update(&FrameInput {
            root: world.root,
            resolution: 1.0,
            delta_ms: 0.0,
        });
        // The first frame writes everything.
        assert_eq!(!report.rebuilt_groups.is_empty(), is_rebuilt, "{count}");
        // A change inside of the list is enough to see another picture.
        let shown = pixel(&world.capture(1, 1).await, 0, 0);
        assert_eq!(shown == [255; 4], count == 0, "{count}");
    }
}

/// Ported from PixiJS v8.24.0 src/rendering/renderers/gpu/renderTarget/__tests__/GpuRenderTargetAdaptor.test.ts.
async fn antialiased_images_survive_a_filter(backend: Backends) {
    let mut world = World::new(backend).await;
    world.rect(world.root, [0.0, 0.0, 100.0, 100.0], 0x0000ff);
    let filtered = world.rect(world.root, [10.0, 10.0, 50.0, 50.0], 0xff0000);
    world.filter(filtered, [alpha(0.5)]);
    let options = CaptureOptions {
        antialias: true,
        ..image(128, 128)
    };
    let shown = world.capture_with(&options).await;
    assert_eq!(pixel(&shown, 5, 5), BLUE);
    assert_near(pixel(&shown, 30, 30), [128, 0, 128, 255], 1);
    assert_eq!(pixel(&shown, 80, 80), BLUE);
    assert_eq!(pixel(&shown, 110, 110), [0; 4]);
}

// The next ones are ported from PixiJS v8.24.0 src/filters/__tests__/FilterSystemResize.test.ts.

async fn blurs_survive_a_resize(backend: Backends) {
    let mut world = World::with(RendererOptions {
        width: 600.0,
        height: 400.0,
        resolution: 1.25,
        ..options(backend)
    })
    .await;
    let group = world.container(world.root, 200.0, 100.0);
    world.rect(group, [0.0, 0.0, 200.0, 200.0], 0xff8800);
    world.filter(group, [at(BlurFilter::new(2.0).filter(), 1.5)]);
    for (width, height) in [(600.0, 400.0), (620.0, 420.0), (600.0, 400.0)] {
        world.renderer.resize(width, height, 1.25);
        let pixels = |length: f32| (length * 1.25) as u32;
        world.capture(pixels(width), pixels(height)).await;
    }
    world.renderer.resize(620.0, 420.0, 1.25);
    world.resolution = 1.0;
    let output = world.target(620, 420);
    world.render_to(output).unwrap();
    let shown = world.read(output).await;
    assert_eq!(pixel(&shown, 300, 200), [255, 136, 0, 255]);
    let [.., above] = pixel(&shown, 300, 99);
    assert!((1..255).contains(&above), "{above}");
}

/// Like the case `should destroy both blur passes on destroy` of PixiJS v8.24.0
/// src/filters/defaults/blur/__tests__/BlurFilter.test.ts.
async fn blurs_leave_nothing_behind(backend: Backends) {
    let mut world = World::new(backend).await;
    let content = world.rect(world.root, [4.0, 4.0, 8.0, 8.0], 0xff0000);
    let mut live = Vec::new();
    for _ in 0..4 {
        world.filter(content, [BlurFilter::new(4.0).filter()]);
        let blurred = world.capture(16, 16).await;
        assert!((1..255).contains(&pixel(&blurred, 3, 8)[3]));
        world.filter(content, []);
        let sharp = world.capture(16, 16).await;
        assert_eq!(pixel(&sharp, 3, 8)[3], 0);
        let stats = world.renderer.stats();
        live.push((stats.live_buffers, stats.live_textures));
    }
    assert!(live.iter().all(|counts| *counts == live[0]), "{live:?}");
}

/// Textures in the size of the screen are of no use for a screen of another size.
async fn inputs_leave_with_the_size_of_the_screen(backend: Backends) {
    for blend_required in [false, true] {
        let mut world = World::with(RendererOptions {
            width: 301.0,
            height: 201.0,
            ..options(backend)
        })
        .await;
        world.rect(world.root, [0.0, 0.0, 301.0, 201.0], 0xff0000);
        let filter = Filter {
            blend_required,
            ..alpha(0.5)
        };
        world.filter(world.root, [filter]);
        let mut live = Vec::new();
        for (width, height, resolution) in [
            (301.0, 201.0, 1.0),
            (347.0, 229.0, 1.0),
            (347.0, 229.0, 2.0),
            (301.0, 201.0, 1.0),
            (555.0, 333.0, 1.0),
        ] {
            world.renderer.resize(width, height, resolution);
            let output = world.target(width as u32, height as u32);
            // What nobody needs any more leaves with the next frame.
            for _ in 0..2 {
                world.render_to(output).unwrap();
            }
            live.push(world.renderer.stats().live_textures);
            world.scene.textures.destroy(output);
        }
        assert!(live.iter().all(|count| *count == live[0]), "{live:?}");
        let shown = world.capture(555, 333).await;
        assert_near(pixel(&shown, 100, 100), [255, 0, 0, 128], 1);
    }
}

/// Ported from PixiJS v8.24.0 src/filters/__tests__/FilterSystemStack.test.ts and FilterSystemResize.test.ts.
async fn textures_can_be_filtered(backend: Backends) {
    let mut world = World::new(backend).await;
    world.renderer.resize(256.0, 256.0, 1.0);
    let apply = |world: &mut World, texture: &Texture, filters: &[Filter]| {
        let library = &mut world.scene.textures;
        world.renderer.filter_texture(library, texture, filters)
    };
    let size = |world: &World, id| {
        let descriptor = world.scene.textures.get(id).unwrap().descriptor();
        (descriptor.width, descriptor.height, descriptor.resolution)
    };

    let empty = Texture::from(world.target(32, 32));
    assert_eq!(apply(&mut world, &empty, &[]).unwrap(), None);
    assert_eq!(
        apply(&mut world, &empty, &[disabled(alpha(0.5))]).unwrap(),
        None
    );
    let without_area = Texture::new(
        empty.source(),
        TextureFrame {
            frame: Some(Rectangle::new(0.0, 0.0, 0.0, 0.0)),
            ..TextureFrame::default()
        },
    );
    assert_eq!(
        apply(&mut world, &without_area, &[alpha(0.5)]).unwrap(),
        None
    );

    // After something larger.
    let rect = world.rect(world.root, [0.0, 0.0, 200.0, 200.0], 0xff0000);
    world.filter(rect, [alpha(0.5)]);
    world.capture(256, 256).await;
    for (width, height) in [(200, 100), (64, 32)] {
        let input = Texture::from(world.target(width, height));
        let output = apply(&mut world, &input, &[alpha(0.5)]).unwrap().unwrap();
        assert_ne!(output, input.source());
        assert_eq!(size(&world, output), (width, height, 1.0));
    }

    // A part of a texture, which has twice as many pixels as units.
    let colors = [RED, GREEN, BLUE, WHITE].map(|color| [color; 2]);
    let strip = [colors.as_flattened(); 2].concat();
    let strip = texture(&mut world.scene.textures, 8, &strip);
    world.scene.textures.set_resolution(strip, 2.0).unwrap();
    let middle = TextureFrame {
        frame: Some(Rectangle::new(1.0, 0.0, 2.0, 1.0)),
        ..TextureFrame::default()
    };
    let middle = Texture::new(strip, middle);
    for (resolution, width) in [
        (FilterResolution::Fixed(1.0), 2),
        (FilterResolution::Inherit, 4),
    ] {
        // Padding would show the edges fading out.
        let filters = [alpha(0.5), BlurFilter::new(0.0).filter()].map(|filter| Filter {
            resolution,
            padding: 3.0,
            ..filter
        });
        let output = apply(&mut world, &middle, &filters).unwrap().unwrap();
        let expected = (width, width / 2, width as f32 / 2.0);
        assert_eq!(size(&world, output), expected);
        let shown = world.read(output).await;
        assert_near(pixel(&shown, 0, 0), [0, 255, 0, 128], 1);
        assert_near(pixel(&shown, width - 1, 0), [0, 0, 255, 128], 1);
    }

    // The edges stay as they are, because there is nothing around the texture.
    let pixels = vec![WHITE; 64 * 64];
    let white = Texture::from(texture(&mut world.scene.textures, 64, &pixels));
    let blur = BlurFilter::new(8.0);
    let output = apply(&mut world, &white, &[blur.filter()])
        .unwrap()
        .unwrap();
    assert!(blur.padding() > 0.0);
    let shown = world.read(output).await;
    assert!(shown.pixels.iter().all(|channel| *channel >= 254));
    // The scene keeps its own padding.
    let shown = world.capture(256, 256).await;
    assert_near(pixel(&shown, 199, 100), [255, 0, 0, 128], 1);
}

/// Bind groups are used again. Whether a texture is passed in or belongs to the shader must not be mixed up.
async fn textures_of_filters_can_trade_places(backend: Backends) {
    let mut world = World::new(backend).await;
    let other = texture(&mut world.scene.textures, 1, &[[0, 0, 255, 255]]);
    let show = "
        @group(1) @binding(0) var uFirst: texture_2d<f32>;
        @group(1) @binding(1) var uSecond: texture_2d<f32>;
        @fragment fn mainFragment(@location(0) uv: vec2f) -> @location(0) vec4f {
            let red = textureSample(uFirst, uSampler, uv).r;
            return vec4f(red, 0.0, textureSample(uSecond, uSampler, uv).b, 1.0);
        }";
    let pipe = PipeId("pair");
    let source = fragment_source("pair", show);
    let extensions = world.renderer.extensions();
    extensions.add_filter(pipe, Pair { source, other });
    let content = world.rect(world.root, [0.0, 0.0, 8.0, 8.0], 0xff0000);
    for _ in 0..2 {
        for (is_swapped, expected) in [(false, [255, 0, 255, 255]), (true, [0, 0, 0, 255])] {
            let parameters = Payload::new(is_swapped);
            let filter = Filter::new(FilterProgram::Pipe { pipe, parameters });
            world.filter(content, [filter]);
            let picture = world.capture(8, 8).await;
            assert_near(pixel(&picture, 4, 4), expected, 0);
        }
    }
}

async fn samplers_of_filters_can_trade_places(backend: Backends) {
    let mut world = World::new(backend).await;
    // Close to the edge between a black and a purple pixel, but still in the black one. WebGL2 has one sampler for each
    // texture.
    let show = "
        @group(1) @binding(0) var uFirst: sampler;
        @group(1) @binding(1) var uSecond: sampler;
        @group(1) @binding(2) var uSame: texture_2d<f32>;
        @fragment fn mainFragment(@location(0) uv: vec2f) -> @location(0) vec4f {
            let size = vec2f(textureDimensions(uTexture));
            let edge = vec2f(3.9, 4.5) / size;
            let red = textureSample(uTexture, uFirst, edge).r;
            return vec4f(red, 0.0, textureSample(uSame, uSecond, edge).b, 1.0);
        }";
    let pipe = PipeId("two samplers");
    let samplers = TwoSamplers {
        shader: Shader::new(fragment_source("two samplers", show)),
        samplers: None,
    };
    world.renderer.extensions().add_filter(pipe, samplers);
    let halves = [([0.0, 0.0, 4.0, 8.0], 0), ([4.0, 0.0, 4.0, 8.0], 0xff00ff)];
    let content = world.rects(world.root, &halves);
    for _ in 0..2 {
        for (is_swapped, expected) in [(false, [0, 0, 102, 255]), (true, [102, 0, 0, 255])] {
            let parameters = Payload::new(is_swapped);
            let filter = Filter::new(FilterProgram::Pipe { pipe, parameters });
            world.filter(content, [filter]);
            let picture = world.capture(8, 8).await;
            assert_near(pixel(&picture, 4, 4), expected, 2);
        }
    }
}

on_all_backends!(
    samplers_of_filters_can_trade_places,
    textures_of_filters_can_trade_places,
    antialiased_images_survive_a_filter,
    instructions_are_only_written_again_if_filters_begin_or_end,
    sharp_filters_do_not_cut_those_inside,
    blurs_survive_a_resize,
    blurs_leave_nothing_behind,
    inputs_leave_with_the_size_of_the_screen,
    textures_can_be_filtered,
    nested_filters_survive_a_resize,
    nested_filters_know_the_closest_filter_around,
    only_the_last_pass_is_inside_of_the_filter_around,
    uniforms_describe_input_and_output,
    shaders_of_pixi_work_as_they_are,
    uniforms_of_filters_can_have_any_size,
    filters_can_share_uniforms,
    uniforms_of_different_sizes_share_a_buffer,
    filters_see_what_is_just_outside,
    filters_can_show_what_is_outside,
    filters_cover_what_layers_draw,
    empty_areas_leave_the_content_alone,
    blurs_do_not_read_what_others_left,
    backdrops_do_not_read_what_others_left,
    blurs_can_repeat_the_edge,
    blurs_add_up_the_kernel,
    colors_go_through_the_matrix,
    noise_follows_its_formula,
    displacements_have_the_right_direction,
    displacement_maps_are_where_their_sprite_is,
    anchors_move_the_map,
);

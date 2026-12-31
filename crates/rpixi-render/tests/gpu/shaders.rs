//! Custom pipes and filters, and the shaders they draw with.

use std::collections::HashMap;

use rpixi_core::bounds::Bounds;
use rpixi_core::interface::{
    Attribute, BlendMode, Buffer, BufferUsage, Custom, ElementKey, Filter, FilterProgram, Geometry,
    NodeSlot, Payload, PipeId, RenderError, Renderer, SectionKind, Shader, ShaderResource,
    ShaderSource, State, StepMode, Topology, UniformGroup, UniformValue, VertexFormat,
};
use rpixi_core::math::Matrix;
use rpixi_render::registry::{
    CustomItem, CustomPipe, FilterPass, FilterPipe, PipeContext, TargetInfo,
};
use rpixi_render::shader::{
    GLOBAL_UNIFORMS_WGSL, LOCAL_UNIFORMS_WGSL, PreparedShader, ShaderCall, ShaderInput,
};
use rpixi_render::wgpu::{self, Backends};

use crate::harness::*;

const ID: PipeId = PipeId("test");

struct Mesh {
    geometry: Geometry,
    shader: Shader,
    state: State,
}

/// The smallest pipe for meshes.
#[derive(Default)]
struct MeshPipe(HashMap<(NodeSlot, ElementKey), PreparedShader>);

impl CustomPipe for MeshPipe {
    fn uses_depth(&self, custom: &Custom) -> bool {
        custom.payload.get::<Mesh>().unwrap().state.depth_test
    }

    fn begin(&mut self, _: &mut PipeContext<'_>) -> Result<(), RenderError> {
        self.0.clear();
        Ok(())
    }

    fn prepare(
        &mut self,
        ctx: &mut PipeContext<'_>,
        item: &CustomItem<'_>,
        target: &TargetInfo,
    ) -> Result<(), RenderError> {
        let mesh = item.custom.payload.get::<Mesh>().unwrap();
        let call = ShaderCall {
            state: mesh.state,
            ..ShaderCall::new(&mesh.shader, &mesh.geometry)
        };
        if let Some(prepared) = ctx.prepare_item(&call, item, target)? {
            self.0.insert((item.custom.slot, item.custom.key), prepared);
        }
        Ok(())
    }

    fn draw(
        &mut self,
        ctx: &mut PipeContext<'_>,
        pass: &mut wgpu::RenderPass<'_>,
        item: &CustomItem<'_>,
        _: &TargetInfo,
    ) -> Result<(), RenderError> {
        if let Some(prepared) = self.0.get(&(item.custom.slot, item.custom.key)) {
            prepared.draw(pass, ctx.stats);
        }
        Ok(())
    }

    fn reset(&mut self) {
        self.0.clear();
    }
}

fn floats(usage: BufferUsage, values: &[f32]) -> Buffer {
    let bytes = values.iter().flat_map(|value| value.to_ne_bytes());
    Buffer::new(usage, bytes.collect())
}

fn indices(values: &[u32]) -> Buffer {
    let bytes = values.iter().flat_map(|value| value.to_ne_bytes());
    Buffer::new(BufferUsage::Index, bytes.collect())
}

fn attribute(name: &str, buffer: &Buffer, format: VertexFormat) -> Attribute {
    Attribute {
        name: name.to_owned(),
        buffer: buffer.clone(),
        format,
        stride: 0,
        offset: 0,
        step: StepMode::Vertex,
    }
}

/// A square of 2 units with position and texture coordinates in one buffer.
fn square() -> Geometry {
    #[rustfmt::skip]
    let vertices = floats(BufferUsage::Vertex, &[
        0.0, 0.0, 0.0, 0.0,
        2.0, 0.0, 1.0, 0.0,
        2.0, 2.0, 1.0, 1.0,
        0.0, 2.0, 0.0, 1.0,
    ]);
    let part = |name, offset| Attribute {
        stride: 16,
        offset,
        ..attribute(name, &vertices, VertexFormat::Float32x2)
    };
    Geometry {
        attributes: vec![part("aPosition", 0), part("unused", 0), part("aUV", 8)],
        indices: Some(indices(&[0, 1, 2, 0, 2, 3])),
        ..Geometry::default()
    }
}

fn source(rest: &str) -> ShaderSource {
    let wgsl = format!("{GLOBAL_UNIFORMS_WGSL}{LOCAL_UNIFORMS_WGSL}{rest}");
    ShaderSource::new("test", wgsl)
}

const TEXTURED: &str = "
struct Look { uTint: vec4f, uShift: vec2f }
@group(2) @binding(2) var uTextureSampler: sampler;
@group(2) @binding(1) var uTexture: texture_2d<f32>;
@group(2) @binding(0) var<uniform> look: Look;

struct Varying { @builtin(position) position: vec4f, @location(0) uv: vec2f }

@vertex
fn vs_main(@location(0) aUV: vec2f, @location(1) aPosition: vec2f) -> Varying {
    let local = localUniforms.uTransformMatrix * vec3f(aPosition + look.uShift, 1.0);
    let world = globalUniforms.uWorldTransformMatrix * local;
    let clip = globalUniforms.uProjectionMatrix * world;
    return Varying(vec4f(clip.xy, 0.0, 1.0), aUV);
}

@fragment
fn fs_main(in: Varying) -> @location(0) vec4f {
    return textureSample(uTexture, uTextureSampler, in.uv) * look.uTint * localUniforms.uColor;
}
";

fn look() -> UniformGroup {
    UniformGroup::new([
        ("uTint", UniformValue::from([1.0; 4])),
        ("uShift", [0.0, 0.0].into()),
    ])
}

async fn stage(backend: Backends) -> Stage {
    let mut stage = Stage::new(backend).await;
    let extensions = stage.renderer.extensions();
    assert!(extensions.add_pipe(ID, MeshPipe::default()).is_none());
    stage
}

fn show(stage: &mut Stage, transform: Matrix, meshes: Vec<Mesh>) {
    let node = rpixi_core::interface::NodeState {
        transform,
        ..stage.builder.node()
    };
    stage.write(|writer| {
        writer.begin_node(node);
        for (key, mesh) in (0..).zip(meshes) {
            writer.custom(ElementKey(key), ID, BlendMode::Normal, Payload::new(mesh))?;
        }
        Ok(())
    });
}

async fn resources_are_found_by_name(backend: Backends) {
    let mut stage = stage(backend).await;
    let colors = texture(&mut stage.builder.textures, 2, &[RED, GREEN, BLUE, WHITE]);
    let look = look();
    let shader = Shader::new(source(TEXTURED))
        .with("uTexture", ShaderResource::Texture(colors))
        .with("look", ShaderResource::Uniforms(look.clone()));
    let geometry = square();
    let vertices = geometry.attributes[0].buffer.clone();
    let mesh = Mesh {
        geometry,
        shader,
        state: State::default(),
    };
    show(
        &mut stage,
        Matrix::new(1.0, 0.0, 0.0, 1.0, 1.0, 0.0),
        vec![mesh],
    );
    assert_eq!(rows(&stage.capture(4, 3).await), [".RG.", ".BW.", "...."]);
    assert_eq!(stage.renderer.stats().draw_calls, 1);

    // Nothing is uploaded twice.
    assert_eq!(rows(&stage.capture(4, 3).await), [".RG.", ".BW.", "...."]);
    let uploads = |stage: &Stage| {
        let stats = stage.renderer.stats();
        (
            stats.buffer_uploads,
            stats.uploaded_bytes,
            stats.texture_uploads,
        )
    };
    assert_eq!(uploads(&stage), (0, 0, 0));

    // Uniforms and vertices can change without anyone being told.
    look.set("uShift", [0.0, 1.0]).unwrap();
    look.set("uTint", [1.0, 0.0, 0.0, 1.0]).unwrap();
    assert_eq!(rows(&stage.capture(4, 3).await), ["....", ".RK.", ".KR."]);
    assert_eq!(uploads(&stage), (1, 32, 0));
    // Both vertices on the right side move, but not what is between them.
    vertices.write(16, bytemuck::bytes_of(&4.0_f32)).unwrap();
    vertices.write(32, bytemuck::bytes_of(&4.0_f32)).unwrap();
    look.set("uTint", [1.0; 4]).unwrap();
    assert_eq!(rows(&stage.capture(4, 3).await), ["....", ".RRG", ".BBW"]);
    assert_eq!(uploads(&stage), (3, 32 + 4 + 4, 0));
}

const PLAIN: &str = "
@group(2) @binding(0) var<uniform> color: vec4f;

@vertex
fn vs_main(@location(0) aPosition: vec3f, @location(1) aShift: vec2f) -> @builtin(position) vec4f {
    let position = vec3f(aPosition.xy + aShift, 1.0);
    let clip = globalUniforms.uProjectionMatrix * localUniforms.uTransformMatrix * position;
    return vec4f(clip.xy, aPosition.z, 1.0);
}

@fragment
fn fs_main() -> @location(0) vec4f {
    return color * localUniforms.uColor;
}
";

/// A rectangle at a depth, once for each shift.
fn flat(
    source: &ShaderSource,
    [x, y, width, height]: [f32; 4],
    z: f32,
    shifts: &[f32],
    color: [f32; 4],
) -> Mesh {
    let (right, bottom) = (x + width, y + height);
    let corners = [x, y, z, x, bottom, z, right, y, z, right, bottom, z];
    let corners = floats(BufferUsage::Vertex, &corners);
    let shifts = floats(BufferUsage::Vertex, shifts);
    let count = shifts.read(<[u8]>::len) as u32 / 8;
    let color = UniformGroup::new([("color", UniformValue::from(color))]);
    Mesh {
        geometry: Geometry {
            attributes: vec![
                attribute("aPosition", &corners, VertexFormat::Float32x3),
                Attribute {
                    step: StepMode::Instance,
                    ..attribute("aShift", &shifts, VertexFormat::Float32x2)
                },
            ],
            topology: Topology::TriangleStrip,
            instance_count: Some(count),
            ..Geometry::default()
        },
        shader: Shader::new(source.clone()).with("color", ShaderResource::Uniforms(color)),
        state: State::default(),
    }
}

const OPAQUE_RED: [f32; 4] = [1.0, 0.0, 0.0, 1.0];
const OPAQUE_GREEN: [f32; 4] = [0.0, 1.0, 0.0, 1.0];

async fn instances_have_their_own_attributes(backend: Backends) {
    let mut stage = stage(backend).await;
    let plain = source(PLAIN);
    let unit = [0.0, 0.0, 1.0, 1.0];
    let three = flat(
        &plain,
        unit,
        0.0,
        &[0.0, 0.0, 2.0, 0.0, 1.0, 1.0],
        OPAQUE_RED,
    );
    let mut strip = flat(&plain, unit, 0.0, &[3.0, 0.0], OPAQUE_GREEN);
    // Strips with indices need another pipeline than those without.
    strip.geometry.indices = Some(indices(&[0, 1, 2, 3]));
    // More than there are would be an error of the GPU.
    strip.geometry.instance_count = Some(100);
    strip.geometry.count = Some(100);
    show(&mut stage, Matrix::IDENTITY, vec![three, strip]);
    assert_eq!(rows(&stage.capture(4, 2).await), ["R.RG", ".R.."]);
}

async fn depth_and_culling_follow_the_state(backend: Backends) {
    for antialias in [false, true] {
        let mut stage = stage(backend).await;
        let plain = source(PLAIN);
        let deep = State {
            depth_test: true,
            ..State::default()
        };
        let still = [0.0, 0.0];
        let mesh = |area, z, color, state| Mesh {
            state,
            ..flat(&plain, area, z, &still, color)
        };
        let front = mesh([0.0, 0.0, 2.0, 1.0], 0.2, OPAQUE_RED, deep);
        let behind = mesh([1.0, 0.0, 2.0, 1.0], 0.6, OPAQUE_GREEN, deep);
        let without_test = mesh([3.0, 0.0, 1.0, 1.0], 0.9, [0.0, 0.0, 1.0, 1.0], deep);
        // Seen from the front, the strip goes around like a clock... unless it is told otherwise.
        let culling = |clockwise_front_face| State {
            culling: true,
            clockwise_front_face,
            ..State::default()
        };
        let one = [0.0, 1.0, 1.0, 1.0];
        let two = [1.0, 1.0, 1.0, 1.0];
        let meshes = vec![
            front,
            behind,
            without_test,
            mesh(one, 0.0, OPAQUE_RED, culling(false)),
            mesh(two, 0.0, OPAQUE_RED, culling(true)),
        ];
        show(&mut stage, Matrix::IDENTITY, meshes);
        let options = rpixi_core::interface::CaptureOptions {
            antialias,
            ..image(4, 2)
        };
        let shown = stage.capture_with(&options).await;
        assert_eq!(rows(&shown), ["RRGB", "R..."], "{antialias}");
    }
}

async fn mistakes_in_shaders_are_errors(backend: Backends) {
    let mut stage = stage(backend).await;
    let plain = source(PLAIN);
    let good = || flat(&plain, [0.0, 0.0, 1.0, 1.0], 0.0, &[0.0, 0.0], OPAQUE_RED);
    let colors = texture(&mut stage.builder.textures, 1, &[RED]);
    let missing = {
        let mut mesh = good();
        mesh.shader.resources.clear();
        mesh
    };
    let wrong_kind = {
        let mut mesh = good();
        mesh.shader.set("color", ShaderResource::Texture(colors));
        mesh
    };
    let too_small = {
        let mut mesh = good();
        let small = Buffer::new(BufferUsage::Uniform, vec![0; 8]);
        mesh.shader.set("color", ShaderResource::Buffer(small));
        mesh
    };
    let no_attribute = {
        let mut mesh = good();
        mesh.geometry.attributes.pop();
        mesh
    };
    let broken = |wgsl: &str| {
        let mut mesh = good();
        mesh.shader.source = source(wgsl);
        mesh
    };
    for (mesh, expected) in [
        (missing, "nothing was given for `color`"),
        (wrong_kind, "another type"),
        (too_small, "needs 16 bytes"),
        (no_attribute, "no attribute `aShift`"),
        (broken("@vertex fn vs_main( {"), ""),
        (broken(&PLAIN.replace("return color", "return colour")), ""),
        (broken(&PLAIN.replace("fs_main", "other")), ""),
    ] {
        show(&mut stage, Matrix::IDENTITY, vec![mesh, good()]);
        let mut frame = stage.builder.frame();
        let error = stage.renderer.capture(&mut frame, &image(1, 1)).await;
        let error = error.unwrap_err().to_string();
        assert!(error.contains(expected), "{error}");
    }
    show(&mut stage, Matrix::IDENTITY, vec![good()]);
    assert_eq!(rows(&stage.capture(2, 1).await), ["R."]);
}

/// Swaps red and green, and moves everything by some pixels of the input.
struct Swap(ShaderSource);

impl Swap {
    fn new() -> Self {
        Self(ShaderSource::new(
            "swap",
            "
            struct Place { area: vec4f, uvs: vec4f, projection: mat3x3f, shift: vec2f }
            @group(0) @binding(0) var<uniform> place: Place;
            @group(0) @binding(1) var uTexture: texture_2d<f32>;
            @group(0) @binding(2) var uSampler: sampler;

            struct Varying { @builtin(position) position: vec4f, @location(0) uv: vec2f }

            @vertex
            fn vs_main(@builtin(vertex_index) index: u32) -> Varying {
                let corner = vec2f(f32(index & 1u), f32(index >> 1u));
                let position = place.projection * vec3f(place.area.xy + corner * place.area.zw, 1.0);
                let uv = place.uvs.xy + corner * place.uvs.zw - place.shift;
                return Varying(vec4f(position.xy, 0.0, 1.0), uv);
            }

            @fragment
            fn fs_main(in: Varying) -> @location(0) vec4f {
                return textureSample(uTexture, uSampler, in.uv).grba;
            }",
        ))
    }
}

impl FilterPipe for Swap {
    fn apply(
        &mut self,
        ctx: &mut PipeContext<'_>,
        encoder: &mut wgpu::CommandEncoder,
        pass: &FilterPass<'_>,
    ) -> Result<(), RenderError> {
        let shift = pass.parameters.get::<f32>().copied().unwrap_or(0.0);
        let area = &pass.area;
        let [u, v, width, height] = pass.input_uvs();
        let Matrix { a, b, c, d, tx, ty } = pass.target.projection;
        let pixel = 1.0 / pass.input.texture().width() as f32;
        #[rustfmt::skip]
        let place = [
            area.x, area.y, area.width, area.height,
            u, v, width, height,
            a, b, 0.0, 0.0,
            c, d, 0.0, 0.0,
            tx, ty, 1.0, 0.0,
            shift * pixel, 0.0, 0.0, 0.0,
        ];
        let geometry = Geometry {
            topology: Topology::TriangleStrip,
            count: Some(4),
            ..Geometry::default()
        };
        let inputs = [
            ("place", ShaderInput::Uniforms(bytemuck::cast_slice(&place))),
            ("uTexture", ShaderInput::Texture(pass.input)),
        ];
        let shader = Shader::new(self.0.clone()).with("uSampler", ShaderResource::Sampler(NEAREST));
        let call = ShaderCall {
            inputs: &inputs,
            ..ShaderCall::new(&shader, &geometry)
        };
        let prepared = ctx.prepare_shader(&call, &pass.target)?.unwrap();
        prepared.draw(&mut pass.begin(encoder), ctx.stats);
        Ok(())
    }

    fn reset(&mut self) {}
}

async fn filters_get_the_content_of_their_section(backend: Backends) {
    let mut stage = Stage::new(backend).await;
    let extensions = stage.renderer.extensions();
    assert!(extensions.add_filter(ID, Swap::new()).is_none());
    let filter = |shift: f32| {
        Filter::new(FilterProgram::Pipe {
            pipe: ID,
            parameters: Payload::new(shift),
        })
    };
    let node = stage.builder.node();
    let draw_with = |stage: &mut Stage, filters: Vec<Filter>| {
        stage.write(|writer| {
            writer.begin_node(node);
            writer.element(&colored(0, [0.0, 0.0, 5.0, 1.0], [0.0, 0.0, 1.0, 1.0]))?;
            let filters = filters.into();
            writer.begin_section(SectionKind::Filter { filters })?;
            writer.element(&colored(1, [1.0, 0.0, 1.0, 1.0], OPAQUE_RED))?;
            writer.element(&colored(2, [2.0, 0.0, 1.0, 1.0], OPAQUE_GREEN))?;
            writer.end_section()?;
            writer.element(&colored(3, [4.0, 0.0, 1.0, 1.0], [1.0; 4]))?;
            Ok(())
        });
        let bounds = Bounds::new(1.0, 0.0, 4.0, 1.0);
        let set = &mut stage.root().instructions;
        let (index, _) = set.sections_with_index().next().unwrap();
        set.set_section_bounds(index, bounds, Bounds::default());
    };
    draw_with(&mut stage, vec![filter(0.0)]);
    assert_eq!(rows(&stage.capture(5, 1).await), ["BGRBW"]);
    // The second one undoes the swap, but not the movement. Left of the input is its first column again.
    draw_with(&mut stage, vec![filter(1.0), filter(0.0)]);
    assert_eq!(rows(&stage.capture(5, 1).await), ["BRRGW"]);
}

on_all_backends!(
    resources_are_found_by_name,
    instances_have_their_own_attributes,
    depth_and_culling_follow_the_state,
    mistakes_in_shaders_are_errors,
    filters_get_the_content_of_their_section,
);

//! The smallest pipe for meshes, and some meshes.

use std::collections::HashMap;

use rpixi_core::interface::{
    Attribute, BlendMode, Buffer, BufferUsage, Custom, ElementKey, Geometry, NodeId, Payload,
    PipeId, RenderError, Shader, ShaderResource, ShaderSource, State, StepMode, Topology,
    UniformGroup, UniformValue, VertexFormat,
};
use rpixi_core::math::Matrix;
use rpixi_render::registry::{CustomItem, CustomPipe, DrawPass, PipeContext, TargetInfo};
use rpixi_render::shader::{
    GLOBAL_UNIFORMS_WGSL, LOCAL_UNIFORMS_WGSL, PreparedShader, ShaderCall, ShaderInput,
};
use rpixi_render::wgpu::Backends;

use crate::harness::*;

pub const ID: PipeId = PipeId("test");

/// A part of a buffer.
#[derive(Clone)]
pub struct Range {
    pub buffer: Buffer,
    pub offset: usize,
    pub size: Option<usize>,
}

#[derive(Clone)]
pub struct Mesh {
    pub geometry: Geometry,
    pub shader: Shader,
    pub state: State,
    pub ranges: Vec<(&'static str, Range)>,
    pub start: u32,
    pub count: Option<u32>,
}

impl Mesh {
    pub fn new(geometry: Geometry, shader: Shader) -> Self {
        Self {
            geometry,
            shader,
            state: State::default(),
            ranges: Vec::new(),
            start: 0,
            count: None,
        }
    }
}

#[derive(Default)]
pub struct MeshPipe(HashMap<(NodeId, ElementKey), PreparedShader>);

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
        let ranges = mesh.ranges.iter().map(|(name, range)| {
            let input = ShaderInput::Buffer {
                buffer: &range.buffer,
                offset: range.offset,
                size: range.size,
            };
            (*name, input)
        });
        let inputs: Vec<_> = ranges.collect();
        let call = ShaderCall {
            state: mesh.state,
            inputs: &inputs,
            start: mesh.start,
            count: mesh.count,
            ..ShaderCall::new(&mesh.shader, &mesh.geometry)
        };
        if let Some(prepared) = ctx.prepare_item(&call, item, target)? {
            self.0.insert((item.node.node, item.custom.key), prepared);
        }
        Ok(())
    }

    fn draw(
        &mut self,
        ctx: &mut PipeContext<'_>,
        pass: &mut DrawPass<'_>,
        item: &CustomItem<'_>,
        _: &TargetInfo,
    ) -> Result<(), RenderError> {
        if let Some(prepared) = self.0.get(&(item.node.node, item.custom.key)) {
            prepared.draw(pass, ctx.stats);
        }
        Ok(())
    }

    fn reset(&mut self) {
        self.0.clear();
    }
}

pub fn floats(usage: BufferUsage, values: &[f32]) -> Buffer {
    let bytes = values.iter().flat_map(|value| value.to_ne_bytes());
    Buffer::new(usage, bytes.collect())
}

pub fn indices(values: &[u32]) -> Buffer {
    let bytes = values.iter().flat_map(|value| value.to_ne_bytes());
    Buffer::new(BufferUsage::Index, bytes.collect())
}

pub fn attribute(name: &str, buffer: &Buffer, format: VertexFormat) -> Attribute {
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
pub fn square() -> Geometry {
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

pub fn source(rest: &str) -> ShaderSource {
    let wgsl = format!("{GLOBAL_UNIFORMS_WGSL}{LOCAL_UNIFORMS_WGSL}{rest}");
    ShaderSource::new("test", wgsl)
}

pub async fn stage(backend: Backends) -> Stage {
    stage_with(options(backend)).await
}

pub async fn stage_with(options: rpixi_render::RendererOptions<'_>) -> Stage {
    let mut stage = Stage::with(options).await;
    let extensions = stage.renderer.extensions();
    assert!(extensions.add_pipe(ID, MeshPipe::default()).is_none());
    stage
}

pub fn show(stage: &mut Stage, transform: Matrix, meshes: Vec<Mesh>) {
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

pub const PLAIN: &str = "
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

/// Shows the texture coordinates of the corner that flat values come from: black if it is the first one of a triangle.
pub fn first_corner() -> Mesh {
    let shader = Shader::new(source(
        "struct Varying { @builtin(position) position: vec4f, @location(0) @interpolate(flat) corner: vec2f }

        @vertex
        fn vs_main(@location(0) aUV: vec2f, @location(1) aPosition: vec2f) -> Varying {
            let place = localUniforms.uTransformMatrix * vec3f(aPosition, 1.0);
            let clip = globalUniforms.uProjectionMatrix * place;
            return Varying(vec4f(clip.xy, 0.0, 1.0), aUV);
        }

        @fragment
        fn fs_main(in: Varying) -> @location(0) vec4f {
            return vec4f(in.corner, 0.0, 1.0);
        }",
    ));
    Mesh::new(square(), shader)
}

/// A rectangle at a depth, once for each shift.
pub fn flat(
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
    let shader = Shader::new(source.clone()).with("color", ShaderResource::Uniforms(color));
    Mesh::new(
        Geometry {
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
        shader,
    )
}

pub const OPAQUE_RED: [f32; 4] = [1.0, 0.0, 0.0, 1.0];
pub const OPAQUE_GREEN: [f32; 4] = [0.0, 1.0, 0.0, 1.0];

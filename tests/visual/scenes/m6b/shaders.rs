// Ported from PixiJS v8.24.0 tests/visual/scenes/mesh/{triangle,custom-mesh,
// custom-mesh-instanced,fully-custom-mesh}.scene.ts (MIT, see THIRD_PARTY_NOTICES.md).

use rpixi::{
    Attribute, Buffer, BufferUsage, GLOBAL_UNIFORMS_WGSL, Geometry, LOCAL_UNIFORMS_WGSL, Mesh,
    Shader, ShaderResource, ShaderSource, StepMode, UniformGroup, UniformValue, VertexFormat,
    mesh_geometry,
};
use rpixi_core::interface::Texture;

use super::{Scene, SceneContext, SceneError, add};

pub const TRIANGLE: Scene = Scene::new("triangle", |cx| Box::pin(triangle(cx)));
pub const CUSTOM: Scene = Scene::new("custom-mesh", |cx| Box::pin(waves(cx, false)));
pub const INSTANCED: Scene = Scene::new("custom-mesh-instanced", |cx| Box::pin(waves(cx, true)));
pub const FULLY_CUSTOM: Scene = Scene::new("fully-custom-mesh", |cx| Box::pin(fully_custom(cx)));

pub(super) fn attribute(name: &str, pairs: &[[f32; 2]], step: StepMode) -> Attribute {
    let bytes = pairs
        .as_flattened()
        .iter()
        .flat_map(|value| value.to_ne_bytes())
        .collect();
    Attribute {
        name: name.into(),
        buffer: Buffer::new(BufferUsage::Vertex, bytes),
        format: VertexFormat::Float32x2,
        stride: 0,
        offset: 0,
        step,
    }
}

fn centered(cx: &mut SceneContext, geometry: Geometry, shader: Shader) -> Result<(), SceneError> {
    let node = add(cx, Mesh::with_shader(geometry, shader))?;
    cx.stage.scene().set_position(node, [64., 64.])?;
    Ok(())
}

async fn triangle(cx: &mut SceneContext) -> Result<(), SceneError> {
    let geometry = Geometry {
        attributes: vec![attribute(
            "aPosition",
            &[[-50., -50.], [50., -50.], [0., 50.]],
            StepMode::Vertex,
        )],
        ..Geometry::default()
    };
    let code="
        @vertex
        fn vs_main(@location(0) aPosition: vec2f) -> @builtin(position) vec4f {
            let mvp = globalUniforms.uProjectionMatrix * globalUniforms.uWorldTransformMatrix * localUniforms.uTransformMatrix;
            return vec4f(mvp * vec3f(aPosition, 1.0), 1.0);
        }
        @fragment
        fn fs_main() -> @location(0) vec4f {
            return vec4f(1.0, 0.0, 0.0, 1.0);
        }
    ";
    let shader = Shader::new(ShaderSource::new(
        "triangle",
        format!("{GLOBAL_UNIFORMS_WGSL}{LOCAL_UNIFORMS_WGSL}{code}"),
    ));
    centered(cx, geometry, shader)
}

fn wave_geometry(instanced: bool) -> Geometry {
    let uv = [[0., 0.], [1., 0.], [1., 1.], [0., 1.]];
    if !instanced {
        return mesh_geometry(
            &[[-100., -100.], [100., -200.], [100., 100.], [-200., 100.]],
            &uv,
            Some(&[0, 1, 2, 0, 2, 3]),
        );
    }
    let offsets = [
        [-50., -50.],
        [0., -50.],
        [-50., 0.],
        [0., 0.],
        [50., 0.],
        [50., 50.],
        [0., 50.],
        [-50., 50.],
        [50., -50.],
    ];
    // Three positions and four UV pairs deliberately exercise the shortest attribute.
    let mut geometry = mesh_geometry(&[[-10., -10.], [10., -20.], [10., 10.]], &uv, None);
    geometry
        .attributes
        .push(attribute("aPositionOffset", &offsets, StepMode::Instance));
    geometry.instance_count = Some(9);
    geometry
}

async fn waves(cx: &mut SceneContext, instanced: bool) -> Result<(), SceneError> {
    let image: Texture = cx.stage.load("bg_scene_rotate.jpg").await?;
    let (input, position) = if instanced {
        (
            ", @location(2) aPositionOffset: vec2f",
            "aPosition + aPositionOffset",
        )
    } else {
        ("", "aPosition")
    };
    let code=format!("{GLOBAL_UNIFORMS_WGSL}{LOCAL_UNIFORMS_WGSL}
        struct VertexOutput {{
            @builtin(position) position: vec4f,
            @location(0) vUV: vec2f,
        }}
        @vertex
        fn vs_main(@location(0) aPosition: vec2f, @location(1) aUV: vec2f{input}) -> VertexOutput {{
            let mvp = globalUniforms.uProjectionMatrix * globalUniforms.uWorldTransformMatrix * localUniforms.uTransformMatrix;
            return VertexOutput(vec4f(mvp * vec3f({position}, 1.0), 1.0), aUV);
        }}
        struct WaveUniforms {{ time: f32 }}
        @group(2) @binding(1) var uTexture: texture_2d<f32>;
        @group(2) @binding(2) var uTextureSampler: sampler;
        @group(2) @binding(3) var<uniform> waveUniforms: WaveUniforms;
        @fragment
        fn fs_main(@location(0) vUV: vec2f) -> @location(0) vec4f {{
            let shift = sin(waveUniforms.time + vUV.x * 14.0) * 0.1;
            return textureSample(uTexture, uTextureSampler, vUV + vec2f(shift));
        }}
    ");
    let wave = UniformGroup::new([("time", UniformValue::F32(1.))]);
    let shader = Shader::new(ShaderSource::new("waves", code))
        .with("uTexture", ShaderResource::Texture(image.source()))
        .with("waveUniforms", ShaderResource::Uniforms(wave));
    centered(cx, wave_geometry(instanced), shader)
}

async fn fully_custom(cx: &mut SceneContext) -> Result<(), SceneError> {
    let code = "
        struct MyUniforms { uTint: vec4f }
        @group(0) @binding(0) var<uniform> myUniforms: MyUniforms;
        @vertex
        fn vsMain(@location(0) aPosition: vec2f) -> @builtin(position) vec4f {
            return vec4f(aPosition, 0.0, 1.0);
        }
        @fragment
        fn fsMain() -> @location(0) vec4f { return myUniforms.uTint; }
    ";
    let uniforms = UniformGroup::new([("uTint", UniformValue::Vec4([1., 1., 0., 1.]))]);
    let shader = Shader::new(ShaderSource::with_entry_points(
        "my-shader",
        code,
        "vsMain",
        "fsMain",
    ))
    .with("myUniforms", ShaderResource::Uniforms(uniforms));
    let positions = [[-1., -1.], [-1., 1.], [1., 1.], [1., -1.]];
    let indices = [0_u32, 1, 2, 0, 2, 3]
        .into_iter()
        .flat_map(u32::to_ne_bytes)
        .collect();
    let geometry = Geometry {
        attributes: vec![attribute("aPosition", &positions, StepMode::Vertex)],
        indices: Some(Buffer::new(BufferUsage::Index, indices)),
        ..Geometry::default()
    };
    add(cx, Mesh::with_shader(geometry, shader))?;
    Ok(())
}

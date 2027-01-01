// Ported from PixiJS v8.24.0 tests/visual/scenes/textures/cube-texture.scene.ts
// (MIT, see THIRD_PARTY_NOTICES.md).

use rpixi::{
    Attribute, Buffer, BufferUsage, Geometry, Mesh, Shader, ShaderResource, ShaderSource, State,
    StepMode, UniformGroup, UniformValue, VertexFormat,
};
use rpixi_core::interface::{BlendMode, TextureDescriptor, TextureFormat, TextureShape};

use super::{Scene, SceneContext, SceneError, add};
use crate::engine::Setup;

pub const CUBE: Scene =
    Scene::new("cube-texture", |cx| Box::pin(async { build(cx) })).setup(Setup {
        depth: true,
        ..Setup::DEFAULT
    });

fn geometry() -> Geometry {
    let mut positions = Vec::new();
    let mut normals = Vec::new();
    let mut face = |normal: [f32; 3], corners: [[f32; 3]; 4]| {
        for i in [0, 1, 2, 0, 2, 3] {
            positions.push(corners[i]);
            normals.push(normal);
        }
    };
    let s = 0.6;
    face(
        [1., 0., 0.],
        [[s, -s, -s], [s, -s, s], [s, s, s], [s, s, -s]],
    );
    face(
        [-1., 0., 0.],
        [[-s, -s, s], [-s, -s, -s], [-s, s, -s], [-s, s, s]],
    );
    face(
        [0., 1., 0.],
        [[-s, s, -s], [s, s, -s], [s, s, s], [-s, s, s]],
    );
    face(
        [0., -1., 0.],
        [[-s, -s, s], [s, -s, s], [s, -s, -s], [-s, -s, -s]],
    );
    face(
        [0., 0., 1.],
        [[-s, -s, s], [-s, s, s], [s, s, s], [s, -s, s]],
    );
    face(
        [0., 0., -1.],
        [[s, -s, -s], [s, s, -s], [-s, s, -s], [-s, -s, -s]],
    );
    let attribute = |name: &str, data: &[[f32; 3]]| Attribute {
        name: name.into(),
        buffer: Buffer::new(
            BufferUsage::Vertex,
            data.as_flattened()
                .iter()
                .flat_map(|v| v.to_ne_bytes())
                .collect(),
        ),
        format: VertexFormat::Float32x3,
        stride: 0,
        offset: 0,
        step: StepMode::Vertex,
    };
    Geometry {
        attributes: vec![
            attribute("aPosition", &positions),
            attribute("aNormal", &normals),
        ],
        ..Geometry::default()
    }
}

// The upstream scene stores each matrix in a Float32Array and multiplies in double precision.
fn camera() -> [[f32; 4]; 4] {
    let f = 1. / std::f64::consts::FRAC_PI_6.tan();
    let (near, far) = (0.1, 100.);
    let inverse = 1. / (near - far);
    let projection = [
        [f as f32, 0., 0., 0.],
        [0., f as f32, 0., 0.],
        [0., 0., ((far + near) * inverse) as f32, -1.],
        [0., 0., (2. * far * near * inverse) as f32, 0.],
    ];
    let (s, c) = (0.55_f64.sin() as f32, 0.55_f64.cos() as f32);
    let model_view = [
        [c, 0., -s, 0.],
        [0., 1., 0., 0.],
        [s, 0., c, 0.],
        [0., 0., -2.2, 1.],
    ];
    model_view.map(|column| {
        std::array::from_fn(|row| {
            (0..4)
                .map(|k| f64::from(projection[k][row]) * f64::from(column[k]))
                .sum::<f64>() as f32
        })
    })
}

fn build(cx: &mut SceneContext) -> Result<(), SceneError> {
    // Solid RGBA bytes in +X, -X, +Y, -Y, +Z, -Z order.
    let faces = [
        [255, 0, 0, 255],
        [0, 255, 255, 255],
        [0, 255, 0, 255],
        [255, 0, 255, 255],
        [0, 0, 255, 255],
        [255, 255, 0, 255],
    ];
    let id = cx.stage.scene().textures.create(
        TextureDescriptor {
            shape: TextureShape::Cube,
            format: TextureFormat::Rgba8Unorm,
            ..TextureDescriptor::new(1, 1)
        },
        faces.concat(),
    )?;
    let source = ShaderSource::new(
        "cube",
        "
        struct VertexOutput {
            @builtin(position) position: vec4f,
            @location(0) vDir: vec3f,
        }
        struct CubeUniforms { uMVP: mat4x4<f32> }
        @group(0) @binding(0) var uCube: texture_cube<f32>;
        @group(0) @binding(1) var uSampler: sampler;
        @group(0) @binding(2) var<uniform> cubeUniforms: CubeUniforms;

        @vertex
        fn vs_main(@location(0) aPosition: vec3f, @location(1) aNormal: vec3f) -> VertexOutput {
            return VertexOutput(cubeUniforms.uMVP * vec4f(aPosition, 1.0), aNormal);
        }
        @fragment
        fn fs_main(@location(0) vDir: vec3f) -> @location(0) vec4f {
            return textureSample(uCube, uSampler, normalize(vDir));
        }
    ",
    );
    let uniforms = UniformGroup::new([("uMVP", UniformValue::Mat4x4(camera()))]);
    let shader = Shader::new(source)
        .with("uCube", ShaderResource::Texture(id))
        .with("uSampler", ShaderResource::Texture(id))
        .with("cubeUniforms", ShaderResource::Uniforms(uniforms));
    let mut mesh = Mesh::with_shader(geometry(), shader);
    mesh.state = State {
        blend: BlendMode::None,
        depth_test: true,
        depth_write: true,
        culling: true,
        // Deliberately reverse the upstream front face on every backend. The outside
        // of these triangles winds clockwise in the shader's clip space.
        clockwise_front_face: true,
        ..State::default()
    };
    let node = add(cx, mesh)?;
    cx.stage.scene().set_position(node, [64., 64.])?;
    Ok(())
}

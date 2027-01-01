// Ported from PixiJS v8.24.0 tests/visual/scenes/textures/{render-to-{array-layer,cube-face,cube-face-depth},
// cube-texture-rg11b10ufloat}.scene.ts
// (MIT, see THIRD_PARTY_NOTICES.md).

use rpixi::{
    Geometry, Mesh, Shader, ShaderResource, ShaderSource, State, UniformGroup, UniformValue,
};
use rpixi_core::interface::{
    BlendMode, NodeId, NodeKind, RenderOptions, RenderTarget, TextureDescriptor, TextureFormat,
    TextureId, TextureShape,
};

use super::quad::{UV_VERTEX, quad, screen};
use super::{Scene, SceneContext, SceneError, add};

pub const ARRAY: Scene = Scene::new("render-to-array-layer", |cx| {
    Box::pin(async { pair(cx, false) })
});
pub const CUBE: Scene = Scene::new("render-to-cube-face", |cx| {
    Box::pin(async { pair(cx, true) })
});
pub const CUBE_DEPTH: Scene = Scene::new("render-to-cube-face-depth", |cx| {
    Box::pin(async { depth(cx) })
});
pub const PACKED: Scene = Scene::new("cube-texture-rg11b10ufloat", |cx| {
    Box::pin(async { packed(cx) })
});

const COLORS: [[f32; 4]; 6] = [
    [1., 0., 0., 1.],
    [0., 1., 0., 1.],
    [0., 0., 1., 1.],
    [1., 1., 0., 1.],
    [1., 0., 1., 1.],
    [0., 1., 1., 1.],
];

fn render(
    cx: &mut SceneContext,
    node: NodeId,
    id: TextureId,
    layer: u32,
) -> Result<(), SceneError> {
    let options = RenderOptions {
        target: RenderTarget::Texture {
            id,
            mip_level: 0,
            layer,
            frame: None,
        },
        clear: Some([0., 0., 0., 1.]),
        transform: None,
    };
    Ok(cx.stage.app.context().render(node, &options)?)
}

fn show(cx: &mut SceneContext, id: TextureId, kind: &str, body: &str) -> Result<(), SceneError> {
    let code = format!(
        "
        {UV_VERTEX}
        @group(0) @binding(0) var uTexture: texture_{kind}<f32>;
        @group(0) @binding(1) var uTextureSampler: sampler;
        @fragment
        fn fs_main(@location(0) uv: vec2f) -> @location(0) vec4f {{ {body} }}
    "
    );
    let shader = Shader::new(ShaderSource::new("read layers", code))
        .with("uTexture", ShaderResource::Texture(id));
    add(cx, Mesh::with_shader(screen(false), shader))?;
    Ok(())
}

fn packed(cx: &mut SceneContext) -> Result<(), SceneError> {
    let descriptor = TextureDescriptor {
        shape: TextureShape::Cube,
        format: TextureFormat::Rg11b10Ufloat,
        mip_level_count: 5,
        ..TextureDescriptor::new(16, 16)
    };
    let mut levels = Vec::new();
    for level in 0..descriptor.mip_level_count {
        // Exact powers of two. 4 on the first mip, 2 on the others, with a bias of 15.
        let exponent: u32 = if level == 0 { 17 } else { 16 };
        let (r, g, b) = (exponent << 6, exponent << 17, exponent << 27);
        let edge = 16 >> level;
        let mut bytes = Vec::new();
        for face in [r, g, b, r | g, g | b, r | b] {
            for _ in 0..edge * edge {
                bytes.extend_from_slice(&face.to_le_bytes());
            }
        }
        levels.push(bytes);
    }
    let id = cx
        .stage
        .scene()
        .textures
        .create_with_mipmaps(descriptor, levels)?;
    show(cx, id, "cube", "
        var directions = array<vec3f, 6>(
            vec3f(1.0, 0.0, 0.0), vec3f(-1.0, 0.0, 0.0),
            vec3f(0.0, 1.0, 0.0), vec3f(0.0, -1.0, 0.0),
            vec3f(0.0, 0.0, 1.0), vec3f(0.0, 0.0, -1.0),
        );
        let grid = uv * vec2f(3.0, 2.0);
        let column = min(u32(grid.x), 2u);
        let row = select(1u, 0u, uv.y >= 0.5);
        let level = select(0.0, 4.0, fract(grid.x) >= 0.5);
        let light = textureSampleLevel(uTexture, uTextureSampler, directions[(row * 3u) + column], level).rgb;
        return vec4f(light * 0.25, 1.0);
    ")
}

fn pair(cx: &mut SceneContext, cube: bool) -> Result<(), SceneError> {
    let descriptor = TextureDescriptor {
        shape: if cube {
            TextureShape::Cube
        } else {
            TextureShape::D2Array { layers: 2 }
        },
        ..TextureDescriptor::new(64, 64)
    };
    let id = cx.stage.scene().textures.create_target(descriptor)?;
    let source = ShaderSource::new(
        "fill a layer",
        "
        struct Uniforms { uTintColor: vec4f }
        @group(0) @binding(0) var<uniform> uniforms: Uniforms;
        @vertex
        fn vs_main(@location(0) aPosition: vec2f) -> @builtin(position) vec4f {
            return vec4f(aPosition, 0.0, 1.0);
        }
        @fragment
        fn fs_main() -> @location(0) vec4f { return uniforms.uTintColor; }
    ",
    );
    let geometry = quad(1.);
    for layer in 0..2 {
        let color = UniformGroup::new([("uTintColor", UniformValue::Vec4(COLORS[layer as usize]))]);
        let shader = Shader::new(source.clone()).with("uniforms", ShaderResource::Uniforms(color));
        let mesh = Mesh::with_shader(geometry.clone(), shader);
        let node = cx.stage.scene().create_view(mesh);
        render(cx, node, id, layer)?;
    }
    if cube {
        show(
            cx,
            id,
            "cube",
            "
            let dir = select(vec3f(-1.0, 0.0, 0.0), vec3f(1.0, 0.0, 0.0), uv.x < 0.5);
            return textureSample(uTexture, uTextureSampler, dir);
        ",
        )
    } else {
        show(
            cx,
            id,
            "2d_array",
            "
            let left = uv.x < 0.5;
            let x = select((uv.x - 0.5) * 2.0, uv.x * 2.0, left);
            return textureSample(uTexture, uTextureSampler, vec2f(x, uv.y), select(1, 0, left));
        ",
        )
    }
}

fn solid(geometry: Geometry, source: &ShaderSource, color: [f32; 4], depth: f32) -> Mesh {
    let uniforms = UniformGroup::new([
        ("uFaceColor", UniformValue::Vec4(color)),
        ("uDepth", UniformValue::F32(depth)),
    ]);
    let shader =
        Shader::new(source.clone()).with("faceUniforms", ShaderResource::Uniforms(uniforms));
    let mut mesh = Mesh::with_shader(geometry, shader);
    mesh.state = State {
        blend: BlendMode::None,
        depth_test: true,
        depth_write: true,
        ..State::default()
    };
    mesh
}

fn depth(cx: &mut SceneContext) -> Result<(), SceneError> {
    let descriptor = TextureDescriptor {
        shape: TextureShape::Cube,
        ..TextureDescriptor::new(32, 32)
    };
    let id = cx.stage.scene().textures.create_target(descriptor)?;
    let source = ShaderSource::new(
        "depth on a face",
        "
        struct FaceUniforms { uFaceColor: vec4f, uDepth: f32 }
        @group(0) @binding(0) var<uniform> faceUniforms: FaceUniforms;
        @vertex
        fn vs_main(@location(0) aPosition: vec2f) -> @builtin(position) vec4f {
            return vec4f(aPosition, faceUniforms.uDepth, 1.0);
        }
        @fragment
        fn fs_main() -> @location(0) vec4f { return faceUniforms.uFaceColor; }
    ",
    );
    for (layer, color) in (0..).zip(COLORS) {
        let scene = cx.stage.scene();
        let face = scene.create(NodeKind::Container);
        // The near white square must stay in front when the full-sized quad is drawn after it.
        let near = scene.create_view(solid(quad(0.5), &source, [1.; 4], 0.2));
        let far = scene.create_view(solid(quad(1.), &source, color, 0.8));
        scene.add_child(face, near)?;
        scene.add_child(face, far)?;
        render(cx, face, id, layer)?;
    }
    show(
        cx,
        id,
        "cube",
        "
        let cell = uv * vec2f(3.0, 2.0);
        let face = i32(floor(cell.x)) + 3 * i32(floor(cell.y));
        let st = fract(cell) * 2.0 - 1.0;
        var dir = vec3f(-st.x, -st.y, -1.0);
        switch face {
            case 0: { dir = vec3f(1.0, -st.y, -st.x); }
            case 1: { dir = vec3f(-1.0, -st.y, st.x); }
            case 2: { dir = vec3f(st.x, 1.0, st.y); }
            case 3: { dir = vec3f(st.x, -1.0, -st.y); }
            case 4: { dir = vec3f(st.x, -st.y, 1.0); }
            default: {}
        }
        return textureSampleLevel(uTexture, uTextureSampler, dir, 0.0);
    ",
    )
}

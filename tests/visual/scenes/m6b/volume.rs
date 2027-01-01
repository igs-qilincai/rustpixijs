// Ported from PixiJS v8.24.0 tests/visual/scenes/textures/texture-{2d-array,3d,3d-mipmaps,ranged-update}.scene.ts
// and render-to-3d-slice.scene.ts
// (MIT, see THIRD_PARTY_NOTICES.md).

use rpixi::{Mesh, Shader, ShaderResource, ShaderSource, UniformGroup, UniformValue};
use rpixi_core::interface::{
    RenderOptions, RenderTarget, SamplerStyle, ScaleMode, TextureDescriptor, TextureId,
    TextureShape, WrapMode,
};

use super::quad::{UV_VERTEX, quad, screen};
use super::{Scene, SceneContext, SceneError, add};

pub const SLICES: Scene = Scene::new("render-to-3d-slice", |cx| Box::pin(async { slices(cx) }));
pub const MIPMAPS: Scene = Scene::new("texture-3d-mipmaps", |cx| {
    Box::pin(async { columns(cx, TextureShape::D3 { depth: 4 }, true) })
});
pub const ARRAY: Scene = Scene::new("texture-2d-array", |cx| {
    Box::pin(async { columns(cx, TextureShape::D2Array { layers: 4 }, false) })
});
pub const VOLUME: Scene = Scene::new("texture-3d", |cx| {
    Box::pin(async { columns(cx, TextureShape::D3 { depth: 4 }, false) })
});
pub const RANGED: Scene = Scene::new("texture-ranged-update", |cx| Box::pin(async { ranged(cx) }));

fn texel(layer: usize, shade: u8) -> [u8; 4] {
    match layer {
        0 => [shade, 0, 0, 255],
        1 => [0, shade, 0, 255],
        2 => [0, 0, shade, 255],
        _ => [shade, shade, 0, 255],
    }
}

fn ranged(cx: &mut SceneContext) -> Result<(), SceneError> {
    let mut white = |shape| {
        let descriptor = TextureDescriptor {
            shape,
            ..TextureDescriptor::new(4, 2)
        };
        cx.stage
            .scene()
            .textures
            .create(descriptor, vec![255; 32 * 4])
    };
    let array = white(TextureShape::D2Array { layers: 4 })?;
    let volume = white(TextureShape::D3 { depth: 4 })?;
    let source = ShaderSource::new(
        "ranged texture updates",
        "
        @group(0) @binding(0) var uArray: texture_2d_array<f32>;
        @group(0) @binding(1) var uVolume: texture_3d<f32>;
        @vertex
        fn vs_main(@location(0) aPosition: vec2f) -> @builtin(position) vec4f {
            return vec4f(aPosition, 0.0, 1.0);
        }
        @fragment
        fn fs_main(@builtin(position) position: vec4f) -> @location(0) vec4f {
            let pixel = vec2i(position.xy);
            let texel = vec3i((pixel.x / 8) % 4, (pixel.y / 32) % 2, pixel.x / 32);
            if pixel.y < 64 {
                return textureLoad(uArray, texel.xy, texel.z, 0);
            }
            return textureLoad(uVolume, texel, 0);
        }
    ",
    );
    let shader = Shader::new(source)
        .with("uArray", ShaderResource::Texture(array))
        .with("uVolume", ShaderResource::Texture(volume));
    add(cx, Mesh::with_shader(quad(1.), shader))?;
    // Upload the white pixels before changing the buffers. Otherwise the first draw would
    // use a full upload and never exercise a ranged one.
    cx.stage.render()?;
    let data: Vec<_> = (0..32)
        .flat_map(|i| texel(i / 8, if (i + i / 4) % 2 == 0 { 255 } else { 76 }))
        .collect();
    for id in [array, volume] {
        cx.stage
            .scene()
            .textures
            .write_texels(id, 0, 3..30, &data[3 * 4..30 * 4])?;
    }
    Ok(())
}

fn slices(cx: &mut SceneContext) -> Result<(), SceneError> {
    let shape = TextureShape::D3 { depth: 4 };
    let descriptor = TextureDescriptor {
        shape,
        style: SamplerStyle::new(WrapMode::ClampToEdge, ScaleMode::Nearest),
        ..TextureDescriptor::new(64, 64)
    };
    let id = cx.stage.scene().textures.create_target(descriptor)?;
    let source = ShaderSource::new(
        "fill depth slices",
        "
        struct Uniforms { uSliceColor: vec4f }
        @group(0) @binding(0) var<uniform> uniforms: Uniforms;
        @vertex
        fn vs_main(@location(0) aPosition: vec2f) -> @builtin(position) vec4f {
            return vec4f(aPosition, 0.0, 1.0);
        }
        @fragment
        fn fs_main() -> @location(0) vec4f { return uniforms.uSliceColor; }
    ",
    );
    let uniforms = UniformGroup::new([("uSliceColor", UniformValue::Vec4([0., 0., 0., 1.]))]);
    let shader = Shader::new(source).with("uniforms", ShaderResource::Uniforms(uniforms.clone()));
    let node = cx
        .stage
        .scene()
        .create_view(Mesh::with_shader(quad(1.), shader));
    for layer in 0..4 {
        let color = texel(layer as usize, 255).map(|channel| f32::from(channel) / 255.);
        uniforms
            .set("uSliceColor", color)
            .map_err(|error| SceneError::Engine(error.to_string()))?;
        let options = RenderOptions {
            target: RenderTarget::Texture {
                id,
                mip_level: 0,
                layer,
                frame: None,
            },
            ..RenderOptions::default()
        };
        cx.stage.app.context().render(node, &options)?;
    }
    sample(cx, id, shape, false)
}

fn columns(cx: &mut SceneContext, shape: TextureShape, mipmaps: bool) -> Result<(), SceneError> {
    let data = (0..64).flat_map(|i| texel(i / 16, if i % 2 == 0 { 255 } else { 102 }));
    let id = cx.stage.scene().textures.create(
        TextureDescriptor {
            shape,
            style: SamplerStyle::new(WrapMode::ClampToEdge, ScaleMode::Nearest),
            mip_level_count: if mipmaps { 3 } else { 1 },
            generate_mipmaps: mipmaps,
            ..TextureDescriptor::new(4, 4)
        },
        data.collect(),
    )?;
    sample(cx, id, shape, mipmaps)
}

fn sample(
    cx: &mut SceneContext,
    id: TextureId,
    shape: TextureShape,
    mipmaps: bool,
) -> Result<(), SceneError> {
    let (kind, count, sample) = if mipmaps {
        (
            "3d",
            2,
            "textureSampleLevel(uVolume, uVolumeSampler, vec3f(fract(uv.x * 2.0), uv.y, (slice + 0.5) / 2.0), 1.0)",
        )
    } else if matches!(shape, TextureShape::D2Array { .. }) {
        (
            "2d_array",
            4,
            "textureSample(uVolume, uVolumeSampler, vec2f(fract(uv.x * 4.0), uv.y), i32(slice))",
        )
    } else {
        (
            "3d",
            4,
            "textureSample(uVolume, uVolumeSampler, vec3f(fract(uv.x * 4.0), uv.y, (slice + 0.5) / 4.0))",
        )
    };
    let code = format!(
        "
        {UV_VERTEX}
        @group(0) @binding(0) var uVolume: texture_{kind}<f32>;
        @group(0) @binding(1) var uVolumeSampler: sampler;
        @fragment
        fn fs_main(@location(0) uv: vec2f) -> @location(0) vec4f {{
            let slice = floor(uv.x * {count}.0);
            return {sample};
        }}
    "
    );
    let shader = Shader::new(ShaderSource::new("sample layers", code))
        .with("uVolume", ShaderResource::Texture(id));
    add(cx, Mesh::with_shader(screen(true), shader))?;
    Ok(())
}

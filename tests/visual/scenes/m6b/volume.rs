// Ported from PixiJS v8.24.0 tests/visual/scenes/textures/texture-{2d-array,3d,ranged-update}.scene.ts
// (MIT, see THIRD_PARTY_NOTICES.md).

use rpixi::{Mesh, Shader, ShaderResource, ShaderSource};
use rpixi_core::interface::{SamplerStyle, ScaleMode, TextureDescriptor, TextureShape, WrapMode};

use super::quad::{UV_VERTEX, quad, screen};
use super::{Scene, SceneContext, SceneError, add};

pub const ARRAY: Scene = Scene::new("texture-2d-array", |cx| {
    Box::pin(async { columns(cx, true) })
});
pub const VOLUME: Scene = Scene::new("texture-3d", |cx| Box::pin(async { columns(cx, false) }));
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

fn columns(cx: &mut SceneContext, array: bool) -> Result<(), SceneError> {
    let (shape, kind, coordinates) = if array {
        (
            TextureShape::D2Array { layers: 4 },
            "2d_array",
            "vec2f(fract(uv.x * 4.0), uv.y), i32(slice)",
        )
    } else {
        (
            TextureShape::D3 { depth: 4 },
            "3d",
            "vec3f(fract(uv.x * 4.0), uv.y, (slice + 0.5) / 4.0)",
        )
    };
    let data = (0..64).flat_map(|i| texel(i / 16, if i % 2 == 0 { 255 } else { 102 }));
    let id = cx.stage.scene().textures.create(
        TextureDescriptor {
            shape,
            style: SamplerStyle::new(WrapMode::ClampToEdge, ScaleMode::Nearest),
            ..TextureDescriptor::new(4, 4)
        },
        data.collect(),
    )?;
    let code = format!(
        "
        {UV_VERTEX}
        @group(0) @binding(0) var uVolume: texture_{kind}<f32>;
        @group(0) @binding(1) var uVolumeSampler: sampler;
        @fragment
        fn fs_main(@location(0) uv: vec2f) -> @location(0) vec4f {{
            let slice = floor(uv.x * 4.0);
            return textureSample(uVolume, uVolumeSampler, {coordinates});
        }}
    "
    );
    let shader = Shader::new(ShaderSource::new("four layers", code))
        .with("uVolume", ShaderResource::Texture(id));
    add(cx, Mesh::with_shader(screen(true), shader))?;
    Ok(())
}

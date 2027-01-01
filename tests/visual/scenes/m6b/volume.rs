// Ported from PixiJS v8.24.0 tests/visual/scenes/textures/texture-{2d-array,3d}.scene.ts
// (MIT, see THIRD_PARTY_NOTICES.md).

use rpixi::{Mesh, Shader, ShaderResource, ShaderSource};
use rpixi_core::interface::{SamplerStyle, ScaleMode, TextureDescriptor, TextureShape, WrapMode};

use super::quad::{UV_VERTEX, screen};
use super::{Scene, SceneContext, SceneError, add};

pub const ARRAY: Scene = Scene::new("texture-2d-array", |cx| {
    Box::pin(async { columns(cx, true) })
});
pub const VOLUME: Scene = Scene::new("texture-3d", |cx| Box::pin(async { columns(cx, false) }));

fn texel(layer: usize, shade: u8) -> [u8; 4] {
    match layer {
        0 => [shade, 0, 0, 255],
        1 => [0, shade, 0, 255],
        2 => [0, 0, shade, 255],
        _ => [shade, shade, 0, 255],
    }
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

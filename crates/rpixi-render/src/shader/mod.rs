//! Shaders, and how data gets to them.
//!
//! Values with `@interpolate(flat)` come from the first corner of a triangle, as WebGPU demands. Native OpenGL and
//! browsers without the WebGL2 extension `WEBGL_provoking_vertex` take them from the last one. A shader that has to look
//! the same there gives all corners of a triangle the same value, as the batcher does.

mod bindings;
mod blend;
mod draw;
mod geometry;
mod program;
mod uniforms;
mod wgsl;

use std::fmt::Write;

pub use blend::Blend;
pub use draw::{
    LOCAL_UNIFORMS_WGSL, LocalUniforms, PreparedShader, ShaderCall, ShaderInput, Shaders,
};
pub use geometry::{geometry_bounds, vertex_count};
use rpixi_core::math::Matrix;

/// What all shaders can read in `@group(0) @binding(0)`, laid out like the struct of the same name in PixiJS.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct GlobalUniforms {
    projection: [[f32; 4]; 3],
    world_transform: [[f32; 4]; 3],
    world_color_alpha: [f32; 4],
    resolution: [f32; 2],
    padding: [f32; 2],
}

/// The declaration of [`GlobalUniforms`] in WGSL, bound as `globalUniforms`.
pub const GLOBAL_UNIFORMS_WGSL: &str = "\
struct GlobalUniforms {
    uProjectionMatrix: mat3x3f,
    uWorldTransformMatrix: mat3x3f,
    uWorldColorAlpha: vec4f,
    uResolution: vec2f,
}
@group(0) @binding(0) var<uniform> globalUniforms: GlobalUniforms;
";

const fn columns(matrix: &Matrix) -> [[f32; 4]; 3] {
    [
        [matrix.a, matrix.b, 0.0, 0.0],
        [matrix.c, matrix.d, 0.0, 0.0],
        [matrix.tx, matrix.ty, 1.0, 0.0],
    ]
}

/// Red, green and blue multiplied by alpha, and alpha.
pub fn premultiplied(tint: [u8; 3], alpha: f32) -> [f32; 4] {
    let [red, green, blue] = tint.map(|channel| f32::from(channel) / 255.0 * alpha);
    [red, green, blue, alpha]
}

impl GlobalUniforms {
    /// `world_transform` leads from the coordinates of the vertices to those in which `projection` starts. The size
    /// of the target is in pixels.
    pub fn new(
        projection: &Matrix,
        world_transform: &Matrix,
        tint: [u8; 3],
        alpha: f32,
        (width, height): (u32, u32),
    ) -> Self {
        Self {
            projection: columns(projection),
            world_transform: columns(world_transform),
            world_color_alpha: premultiplied(tint, alpha),
            resolution: [width as f32, height as f32],
            padding: [0.0; 2],
        }
    }
}

/// With a single texture, the shader only has to use the slot for this reason: otherwise, Apple GPUs shade pixels with
/// samples on both sides of the diagonal of a quad only once. It makes filling areas 12 % slower there, so targets with
/// one sample per pixel go without it.
pub(crate) const USE_OF_SLOT: &str = "        case 1u: { return vec4f(0.0); }\n";

/// WGSL that the shader of a [`BatchMaterial`](rpixi_core::interface::BatchMaterial) starts with. It declares
/// [`GLOBAL_UNIFORMS_WGSL`], the textures of the batch and these functions:
///
/// - `sampleTexture(slot: u32, uv: vec2f, dx: vec2f, dy: vec2f) -> vec4f` reads the texture with the number that
///   [`BatchPlacement::texture_slot`](rpixi_core::interface::BatchPlacement) has. That has to get here through the
///   vertices, even if there is only one texture: other numbers may show nothing. The derivatives of `uv` have to be
///   taken before any branch.
/// - `toClipSpace(position: vec2f, roundPixels: bool) -> vec4f` applies the transform of the render group and the
///   projection.
///
/// Colors are multiplied by `globalUniforms.uWorldColorAlpha`, the tint and alpha of the render group. The result has to
/// be premultiplied.
pub fn batch_prelude(max_textures: usize) -> String {
    let mut wgsl = String::from(GLOBAL_UNIFORMS_WGSL);
    let mut cases = String::new();
    for slot in 0..max_textures {
        let (texture, sampler) = (slot * 2, slot * 2 + 1);
        let label = if max_textures == 1 {
            cases.push_str(USE_OF_SLOT);
            "default".to_owned()
        } else if slot + 1 == max_textures {
            "default".to_owned()
        } else {
            format!("case {slot}u")
        };
        // Writing to a string cannot fail.
        _ = writeln!(
            wgsl,
            "@group(1) @binding({texture}) var textureSource{slot}: texture_2d<f32>;\n\
             @group(1) @binding({sampler}) var textureSampler{slot}: sampler;"
        );
        _ = writeln!(
            cases,
            "        {label}: {{ return textureSampleGrad(textureSource{slot}, textureSampler{slot}, uv, dx, dy); }}"
        );
    }
    _ = write!(
        wgsl,
        "
fn sampleTexture(slot: u32, uv: vec2f, dx: vec2f, dy: vec2f) -> vec4f {{
    switch slot {{
{cases}    }}
}}

fn toClipSpace(position: vec2f, roundPixels: bool) -> vec4f {{
    let world = globalUniforms.uWorldTransformMatrix * vec3f(position, 1.0);
    var clip = (globalUniforms.uProjectionMatrix * world).xy;
    if roundPixels {{
        let size = globalUniforms.uResolution;
        clip = floor((clip * 0.5 + 0.5) * size + 0.5) / size * 2.0 - 1.0;
    }}
    return vec4f(clip, 0.0, 1.0);
}}
"
    );
    wgsl
}

/// The shader of [`MaterialId::DEFAULT`](rpixi_core::interface::MaterialId::DEFAULT).
pub(crate) fn default_batch_shader(max_textures: usize) -> String {
    let mut wgsl = batch_prelude(max_textures);
    wgsl.push_str(
        "
struct Varying {
    @builtin(position) position: vec4f,
    @location(0) uv: vec2f,
    @location(1) color: vec4f,
    @location(2) @interpolate(flat) slot: u32,
}

@vertex
fn vs_main(
    @location(0) position: vec2f,
    @location(1) uv: vec2f,
    @location(2) color: vec4f,
    @location(3) roundAndSlot: vec2u,
) -> Varying {
    var out: Varying;
    out.position = toClipSpace(position, roundAndSlot.x != 0u);
    out.uv = uv;
    out.color = vec4f(color.rgb * color.a, color.a) * globalUniforms.uWorldColorAlpha;
    out.slot = roundAndSlot.y;
    return out;
}

@fragment
fn fs_main(in: Varying) -> @location(0) vec4f {
    let dx = dpdx(in.uv);
    let dy = dpdy(in.uv);
    return sampleTexture(in.slot, in.uv, dx, dy) * in.color;
}
",
    );
    wgsl
}

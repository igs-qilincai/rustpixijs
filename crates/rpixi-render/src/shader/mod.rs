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

use crate::gpu::Gpu;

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

pub(crate) const fn columns(matrix: &Matrix) -> [[f32; 4]; 3] {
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
const USE_OF_SLOT: &str = "        case 1u: { return vec4f(0.0); }\n";

/// One branch of `sampleTexture` for each texture of a batch.
fn sampling_cases(max_textures: usize) -> String {
    let mut cases = String::new();
    if max_textures == 1 {
        cases.push_str(USE_OF_SLOT);
    }
    for slot in 0..max_textures {
        let label = if slot + 1 == max_textures {
            "default".to_owned()
        } else {
            format!("case {slot}u")
        };
        // Writing to a string cannot fail.
        _ = writeln!(
            cases,
            "        {label}: {{ return textureSampleGrad(textureSource{slot}, textureSampler{slot}, uv, dx, dy); }}"
        );
    }
    cases
}

/// In WGSL, derivatives are only defined where all pixels of a draw call get to, so they are taken before the branches.
/// PixiJS does the same with WebGPU.
const SAMPLE_IMPLICIT: &str = "\
fn sampleTextureImplicit(slot: u32, uv: vec2f) -> vec4f {
    return sampleTexture(slot, uv, dpdx(uv), dpdy(uv));
}
";

/// Takes the place of [`SAMPLE_IMPLICIT`] on WebGL2, where `textureGrad` is much slower than `texture`.
///
/// In GLSL ES 3.00 (section 6.4), it is enough for derivatives that all pixels of a triangle take the same branch, and
/// they do, because they have the same slot. PixiJS depends on this, too.
///
/// There must not be a `switch`: naga makes a loop of one with a single case, and in a loop that returns, ANGLE before
/// commit a8b99447d3 (Chrome before 147) only reads the largest mipmap level with Direct3D.
fn sample_implicit_webgl(max_textures: usize, needs_slot: bool) -> String {
    // The same as [`USE_OF_SLOT`].
    let first = if max_textures == 1 && needs_slot {
        "if slot == 1u { return vec4f(0.0); }\n    "
    } else {
        ""
    };
    let tree = sampling_tree(0, max_textures);
    format!(
        "\
@diagnostic(off, derivative_uniformity)
fn sampleTextureImplicit(slot: u32, uv: vec2f) -> vec4f {{
    {first}{tree}
}}
"
    )
}

/// Finds one of the slots from `first` up to `end` by comparing, which takes less time than a `switch` on WebGL2.
///
/// What fills the background is drawn first and has the first slot. With many textures, that one has a branch of its own,
/// and is as fast as in PixiJS, which compares with one slot after the other. Slots 1 to 3 pay for it: they are 10 to
/// 25 % slower than there. Comparing like PixiJS would make the last slots take twice as long. The README of this crate
/// has the numbers.
fn sampling_tree(first: usize, end: usize) -> String {
    if end - first <= 1 {
        return format!("return textureSample(textureSource{first}, textureSampler{first}, uv);");
    }
    let middle = if first == 0 && end > 4 {
        1
    } else {
        usize::midpoint(first, end)
    };
    let [lower, upper] = [(first, middle), (middle, end)].map(|(a, b)| sampling_tree(a, b));
    format!("if slot < {middle}u {{ {lower} }} else {{ {upper} }}")
}

/// What a shader that starts with [`batch_prelude`] has to be on this backend.
fn adapted(mut wgsl: String, max_textures: usize, samples: u32, is_webgl2: bool) -> String {
    let needs_slot = needs_slot(max_textures, samples);
    if is_webgl2 {
        let function = sample_implicit_webgl(max_textures, needs_slot);
        wgsl = wgsl.replacen(SAMPLE_IMPLICIT, &function, 1);
    }
    if !needs_slot {
        wgsl = wgsl.replace(USE_OF_SLOT, "");
    }
    wgsl
}

/// Whether the shader has to contain [`USE_OF_SLOT`].
pub(crate) const fn needs_slot(max_textures: usize, samples: u32) -> bool {
    samples > 1 || max_textures > 1
}

/// Compiles a shader that starts with [`batch_prelude`], for targets with this many samples per pixel. Those for which
/// [`needs_slot`] is the same can share it.
pub(crate) fn batch_module(
    gpu: &Gpu,
    label: &str,
    wgsl: String,
    max_textures: usize,
    samples: u32,
) -> wgpu::ShaderModule {
    let wgsl = adapted(wgsl, max_textures, samples, gpu.is_webgl2());
    gpu.device()
        .create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some(label),
            source: wgpu::ShaderSource::Wgsl(wgsl.into()),
        })
}

/// WGSL that the shader of a [`BatchMaterial`](rpixi_core::interface::BatchMaterial) starts with. It declares
/// [`GLOBAL_UNIFORMS_WGSL`], the textures of the batch and these functions:
///
/// - `sampleTextureImplicit(slot: u32, uv: vec2f) -> vec4f` reads the texture with the number that
///   [`BatchPlacement::texture_slot`](rpixi_core::interface::BatchPlacement) has. That has to get here through the
///   vertices, even if there is only one texture: other numbers may show nothing. It takes the derivatives of `uv`
///   itself, so it has to be called outside of all branches.
/// - `sampleTexture(slot: u32, uv: vec2f, dx: vec2f, dy: vec2f) -> vec4f` does the same with other derivatives.
/// - `toClipSpace(position: vec2f, roundPixels: bool) -> vec4f` applies the transform of the render group and the
///   projection.
///
/// `sampleTextureImplicit` is the one to use, because filling areas takes less time with it on WebGL2.
/// `sampleTexture` is only for `uv` whose own derivatives are wrong, for example because they jump where a pattern
/// starts again. There, `sampleTextureImplicit` would show a line from a smaller mipmap level:
///
/// ```wgsl
/// let usual = sampleTextureImplicit(in.slot, in.uv);
/// let repeated = sampleTexture(in.slot, fract(in.uv), dpdx(in.uv), dpdy(in.uv));
/// ```
///
/// Colors are multiplied by `globalUniforms.uWorldColorAlpha`, the tint and alpha of the render group. The result has to
/// be premultiplied.
pub fn batch_prelude(max_textures: usize) -> String {
    let mut wgsl = String::from(GLOBAL_UNIFORMS_WGSL);
    for slot in 0..max_textures {
        let (texture, sampler) = (slot * 2, slot * 2 + 1);
        // Writing to a string cannot fail.
        _ = writeln!(
            wgsl,
            "@group(1) @binding({texture}) var textureSource{slot}: texture_2d<f32>;\n\
             @group(1) @binding({sampler}) var textureSampler{slot}: sampler;"
        );
    }
    let cases = sampling_cases(max_textures);
    _ = write!(
        wgsl,
        "
fn sampleTexture(slot: u32, uv: vec2f, dx: vec2f, dy: vec2f) -> vec4f {{
    switch slot {{
{cases}    }}
}}

{SAMPLE_IMPLICIT}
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
    return sampleTextureImplicit(in.slot, in.uv) * in.color;
}
",
    );
    wgsl
}

#[cfg(test)]
mod tests {
    use naga::valid::{Capabilities, ValidationFlags, Validator};

    use super::*;

    #[test]
    fn only_webgl_takes_derivatives_in_branches() {
        for max_textures in [1, 2, 16] {
            let counts = [false, true].map(|is_webgl2| {
                let wgsl = default_batch_shader(max_textures);
                let wgsl = adapted(wgsl, max_textures, 1, is_webgl2);
                let module = naga::front::wgsl::parse_str(&wgsl).unwrap();
                let (flags, capabilities) = (ValidationFlags::all(), Capabilities::all());
                let mut validator = Validator::new(flags, capabilities);
                validator.validate(&module).unwrap();
                wgsl.matches("textureSample(").count()
            });
            assert_eq!(counts, [0, max_textures]);
        }
    }

    /// See [`sample_implicit_webgl`].
    #[test]
    fn webgl_takes_no_derivatives_in_a_switch() {
        for (max_textures, samples) in [(1, 1), (1, 4), (2, 1), (16, 1)] {
            let needs_slot = needs_slot(max_textures, samples);
            let function = sample_implicit_webgl(max_textures, needs_slot);
            assert!(!function.contains("switch"), "{function}");
        }
    }

    #[test]
    fn a_single_texture_needs_no_branch_without_multisampling() {
        for is_webgl2 in [false, true] {
            let branches = [1, 4].map(|samples| {
                let wgsl = adapted(default_batch_shader(1), 1, samples, is_webgl2);
                // What the shader calls.
                let name = if is_webgl2 {
                    "fn sampleTextureImplicit("
                } else {
                    "fn sampleTexture("
                };
                let (_, function) = wgsl.split_once(name).unwrap();
                let (function, _) = function.split_once("\n}").unwrap();
                function.contains("case ") || function.contains("if slot")
            });
            assert_eq!(branches, [false, true], "{is_webgl2}");
        }
    }
}

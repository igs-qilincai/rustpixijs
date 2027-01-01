//! What every shader of a filter can read.

use rpixi_core::interface::ShaderSource;

/// Sizes and places for the shader of a filter, laid out like the struct `GlobalFilterUniforms` of PixiJS. Sizes come
/// with their inverse.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct FilterUniforms {
    /// Size of the input texture in logical units. Multiply distances with the inverse to get texture coordinates.
    pub input_size: [f32; 4],
    /// Size of the input texture in pixels.
    pub input_pixel: [f32; 4],
    /// The texture coordinates that are allowed: left, top, right and bottom. The texture is often larger than what is
    /// in it, and everything outside is left over from something else.
    pub input_clamp: [f32; 4],
    /// Where to draw in the output, in logical units: x, y, width and height.
    pub output_frame: [f32; 4],
    /// Where the output is in the whole picture, and the size of that, in pixels of the texture around the filter.
    pub global_frame: [f32; 4],
    /// Width and height of the output in logical units, and a factor for the direction of y.
    pub output_texture: [f32; 4],
}

/// Declares [`FilterUniforms`] as `gfu`, `uTexture` and `uSampler`, and has the functions of PixiJS to work with them.
/// `mainVertex` is its vertex shader for filters, which gives texture coordinates to the fragment shader at the location
/// 0.
///
/// Ported from PixiJS v8.24.0 src/filters/defaults/alpha/alpha.wgsl (MIT, see THIRD_PARTY_NOTICES.md).
pub const FILTER_WGSL: &str = "\
struct GlobalFilterUniforms {
    uInputSize: vec4f,
    uInputPixel: vec4f,
    uInputClamp: vec4f,
    uOutputFrame: vec4f,
    uGlobalFrame: vec4f,
    uOutputTexture: vec4f,
}
@group(0) @binding(0) var<uniform> gfu: GlobalFilterUniforms;
@group(0) @binding(1) var uTexture: texture_2d<f32>;
@group(0) @binding(2) var uSampler: sampler;

struct VSOutput {
    @builtin(position) position: vec4f,
    @location(0) uv: vec2f,
}

fn filterVertexPosition(aPosition: vec2f) -> vec4f {
    var position = aPosition * gfu.uOutputFrame.zw + gfu.uOutputFrame.xy;
    position.x = position.x * (2.0 / gfu.uOutputTexture.x) - 1.0;
    position.y = position.y * (2.0 * gfu.uOutputTexture.z / gfu.uOutputTexture.y) - gfu.uOutputTexture.z;
    return vec4f(position, 0.0, 1.0);
}

fn filterTextureCoord(aPosition: vec2f) -> vec2f {
    return aPosition * (gfu.uOutputFrame.zw * gfu.uInputSize.zw);
}

fn globalTextureCoord(aPosition: vec2f) -> vec2f {
    return (aPosition.xy / gfu.uGlobalFrame.zw) + (gfu.uGlobalFrame.xy / gfu.uGlobalFrame.zw);
}

fn getSize() -> vec2f {
    return gfu.uGlobalFrame.zw;
}

@vertex
fn mainVertex(@location(0) aPosition: vec2f) -> VSOutput {
    return VSOutput(filterVertexPosition(aPosition), filterTextureCoord(aPosition));
}
";

/// A shader for filters out of its fragment shader, which has to be called `mainFragment`. [`FILTER_WGSL`] is added to
/// it. Own variables begin with `@group(1)`, and `uBackTexture` can be declared at `@group(0) @binding(3)`.
///
/// WebGL2 only takes uniform structs whose size is a multiple of 16 bytes. An attribute of the last member fills up the
/// rest: `struct Strength { @size(16) uStrength: f32 }`. It also reads matrices with two rows from the wrong places, so
/// `vec4f` is better than `mat2x2f`.
///
/// Whole shaders, such as those that were written for PixiJS, work with [`ShaderSource::with_entry_points`]. What they
/// declare as `gfu`, `uTexture`, `uSampler` and `uBackTexture` is filled in.
pub fn fragment_source(label: impl Into<String>, wgsl: &str) -> ShaderSource {
    // At the end, so that errors have the right line.
    let wgsl = [wgsl, "\n", FILTER_WGSL].concat();
    ShaderSource::with_entry_points(label, wgsl, "mainVertex", "mainFragment")
}

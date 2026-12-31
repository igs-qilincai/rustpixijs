//! WGSL shaders and their resource bindings.

use std::fmt::Write;

/// WGSL of the batch shader, which picks one of `textures` texture and sampler pairs per vertex.
///
/// The gradients are taken before the switch because WebGPU rejects implicit derivatives in
/// non-uniform control flow.
pub(crate) fn batch_shader(textures: usize) -> String {
    let mut bindings = String::new();
    let mut cases = String::new();
    for i in 0..textures {
        let (texture, sampler) = (i * 2, i * 2 + 1);
        let label = if i + 1 == textures {
            "default".to_owned()
        } else {
            format!("case {i}u")
        };
        // Writing to a string cannot fail.
        _ = writeln!(
            bindings,
            "@group(1) @binding({texture}) var texture{i}: texture_2d<f32>;\n\
             @group(1) @binding({sampler}) var sampler{i}: sampler;"
        );
        _ = writeln!(
            cases,
            "        {label}: {{ color = textureSampleGrad(texture{i}, sampler{i}, in.uv, dx, dy); }}"
        );
    }
    format!(
        "\
struct Projection {{
    scale: vec2f,
    offset: vec2f,
}}
@group(0) @binding(0) var<uniform> projection: Projection;
{bindings}
struct VertexOutput {{
    @builtin(position) position: vec4f,
    @location(0) uv: vec2f,
    @location(1) color: vec4f,
    @location(2) @interpolate(flat) texture_index: u32,
}}

@vertex
fn vs_main(
    @location(0) position: vec2f,
    @location(1) uv: vec2f,
    @location(2) color: vec4f,
    @location(3) flags_and_texture: vec2u,
) -> VertexOutput {{
    var out: VertexOutput;
    out.position = vec4f(position * projection.scale + projection.offset, 0.0, 1.0);
    out.uv = uv;
    out.color = vec4f(color.rgb * color.a, color.a);
    out.texture_index = flags_and_texture.y;
    return out;
}}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4f {{
    let dx = dpdx(in.uv);
    let dy = dpdy(in.uv);
    var color: vec4f;
    switch in.texture_index {{
{cases}    }}
    return color * in.color;
}}
"
    )
}

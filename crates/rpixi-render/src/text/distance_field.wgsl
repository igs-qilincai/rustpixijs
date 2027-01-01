// Ported from PixiJS v8.24.0 src/scene/text/sdfShader/shader-bits/mSDFBit.ts (MIT, see THIRD_PARTY_NOTICES.md).

struct Varying {
    @builtin(position) position: vec4f,
    @location(0) uv: vec2f,
    @location(1) color: vec4f,
    @location(2) @interpolate(flat) slot: u32,
    @location(3) @interpolate(flat) distance: f32,
}

@vertex
fn vs_main(
    @location(0) position: vec2f,
    @location(1) uv: vec2f,
    @location(2) color: vec4f,
    @location(3) roundAndSlot: vec2u,
    @location(4) distance: f32,
) -> Varying {
    var out: Varying;
    out.position = toClipSpace(position, roundAndSlot.x != 0u);
    out.uv = uv;
    out.color = vec4f(color.rgb * color.a, color.a) * globalUniforms.uWorldColorAlpha;
    out.slot = roundAndSlot.y;
    out.distance = distance;
    return out;
}

@fragment
fn fs_main(in: Varying) -> @location(0) vec4f {
    let dx = dpdx(in.uv);
    let dy = dpdy(in.uv);
    let field = sampleTexture(in.slot, in.uv, dx, dy);

    // The median of three channels, which are equal if there is only one distance.
    var median = field.r + field.g + field.b - min(field.r, min(field.g, field.b)) -
        max(field.r, max(field.g, field.b));
    median = min(median, field.a);

    var alpha = clamp(in.distance * (median - 0.5) + 0.5, 0.0, 1.0);
    if median < 0.01 {
        alpha = 0.0;
    } else if median > 0.99 {
        alpha = 1.0;
    }

    // Gamma correction. As upstream, the alpha of the text counts here, and once more below.
    let luma = dot(in.color.rgb, vec3f(0.299, 0.587, 0.114));
    let gamma = mix(1.0, 1.0 / 2.2, luma);
    let coverage = pow(in.color.a * alpha, gamma);
    return in.color * coverage;
}

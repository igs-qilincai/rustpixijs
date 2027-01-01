// Ported from PixiJS v8.24.0 src/scene/sprite-tiling/shader/tilingBit.ts
// (MIT, see THIRD_PARTY_NOTICES.md).

struct Varying {
    @builtin(position) position: vec4f,
    @location(0) uv: vec2f,
    @location(1) color: vec4f,
    @location(2) @interpolate(flat) slot: u32,
    @location(3) @interpolate(flat) basis: vec4f,
    @location(4) @interpolate(flat) offsets: vec4f,
    @location(5) @interpolate(flat) frame: vec4f,
}

@vertex
fn vs_main(
    @location(0) position: vec2f,
    @location(1) uv: vec2f,
    @location(2) color: vec4f,
    @location(3) roundAndSlot: vec2u,
    @location(4) basis: vec4f,
    @location(5) offsets: vec4f,
    @location(6) frame: vec4f,
) -> Varying {
    var out: Varying;
    out.position = toClipSpace(position, roundAndSlot.x != 0u);
    out.uv = uv;
    out.color = vec4f(color.rgb * color.a, color.a) * globalUniforms.uWorldColorAlpha;
    out.slot = roundAndSlot.y;
    out.basis = basis;
    out.offsets = offsets;
    out.frame = frame;
    return out;
}

@fragment
fn fs_main(in: Varying) -> @location(0) vec4f {
    let repeat = in.uv + ceil(in.offsets.zw - in.uv);
    let source = mat2x2f(in.basis.xy, in.basis.zw) * repeat + in.offsets.xy;
    let uv = clamp(source, in.frame.xy, in.frame.zw);
    // Scale gradients by 2^-32 for the upstream -32 mip bias. Derivatives must be
    // taken before selecting a texture from the batch.
    let scale = select(1.0, 1.0 / 4294967296.0, all(source == uv) == biasInside);
    return sampleTexture(in.slot, uv, dpdx(uv) * scale, dpdy(uv) * scale) * in.color;
}

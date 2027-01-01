// Ported from the Spine Runtimes 4.3.17 spine-ts/spine-pixi-v8/src/darktint/darkTintBit.ts (see LICENSE).

struct Varying {
    @builtin(position) position: vec4f,
    @location(0) uv: vec2f,
    @location(1) light: vec4f,
    @location(2) dark: vec3f,
    @location(3) @interpolate(flat) slot: u32,
}

@vertex
fn vs_main(
    @location(0) position: vec2f,
    @location(1) uv: vec2f,
    @location(2) light: vec4f,
    @location(3) dark: vec4f,
    @location(4) roundAndSlot: vec2u,
) -> Varying {
    var out: Varying;
    out.position = toClipSpace(position, roundAndSlot.x != 0u);
    out.uv = uv;
    out.light = vec4f(light.rgb * light.a, light.a) * globalUniforms.uWorldColorAlpha;
    // Fades with everything else, but no tint applies to it. Upstream forgets the alpha of the render group.
    out.dark = dark.rgb * out.light.a;
    out.slot = roundAndSlot.y;
    return out;
}

@fragment
fn fs_main(in: Varying) -> @location(0) vec4f {
    let texel = sampleTextureImplicit(in.slot, in.uv);
    // Texels are premultiplied, so `a - rgb` is how far they are from white.
    let color = (texel.a - texel.rgb) * in.dark + texel.rgb * in.light.rgb;
    return vec4f(color, texel.a * in.light.a);
}

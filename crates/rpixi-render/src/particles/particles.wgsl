// Ported from PixiJS v8.24.0 src/scene/particle-container/shared/shader/particles.wgsl
// (MIT, see THIRD_PARTY_NOTICES.md).

@group(2) @binding(0) var uTexture: texture_2d<f32>;
@group(2) @binding(1) var uSampler: sampler;

struct VertexOut {
    @builtin(position) position: vec4f,
    @location(0) uv: vec2f,
    @location(1) color: vec4f,
}

@vertex
fn vs_main(
    @location(0) aCorner: vec2f,
    @location(1) aFrame: vec4f,
    @location(2) aPosition: vec2f,
    @location(3) aRotation: f32,
    @location(4) aTop: vec4f,
    @location(5) aBottom: vec4f,
    @location(6) aColor: vec4f,
) -> VertexOut {
    let point = select(aFrame.xy, aFrame.zw, aCorner > vec2f(0.5));
    let c = cos(aRotation);
    let s = sin(aRotation);
    let rotated = mat2x2f(c, s, -s, c) * point + aPosition;
    let world = localUniforms.uTransformMatrix * vec3f(rotated, 1.0);
    var clip = (globalUniforms.uProjectionMatrix * world).xy;
    if localUniforms.uRound != 0.0 {
        let resolution = globalUniforms.uResolution;
        clip = floor((clip * 0.5 + 0.5) * resolution + 0.5) / resolution * 2.0 - 1.0;
    }
    // Atlas corners run clockwise from the top left.
    let row = select(aTop, aBottom.zwxy, aCorner.y > 0.5);
    let uv = select(row.xy, row.zw, aCorner.x > 0.5);
    let color = vec4f(aColor.rgb * aColor.a, aColor.a) * localUniforms.uColor;
    return VertexOut(vec4f(clip, 0.0, 1.0), uv, color);
}

@fragment
fn fs_main(in: VertexOut) -> @location(0) vec4f {
    return textureSample(uTexture, uSampler, in.uv) * in.color;
}

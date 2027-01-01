@group(2) @binding(0) var<uniform> uMap: mat3x3f;
@group(2) @binding(1) var uTexture: texture_2d<f32>;
@group(2) @binding(2) var uTextureSampler: sampler;

struct Varying {
    @builtin(position) position: vec4f,
    @location(0) uv: vec2f,
}

@vertex
fn vs_main(@location(0) aPosition: vec2f, @location(1) aUV: vec2f) -> Varying {
    let local = localUniforms.uTransformMatrix * vec3f(aPosition, 1.0);
    let world = globalUniforms.uWorldTransformMatrix * local;
    var clip = (globalUniforms.uProjectionMatrix * world).xy;
    if localUniforms.uRound != 0.0 {
        let size = globalUniforms.uResolution;
        clip = floor((clip * 0.5 + 0.5) * size + 0.5) / size * 2.0 - 1.0;
    }
    let uv = uMap * vec3f(aUV, 1.0);
    return Varying(vec4f(clip, 0.0, 1.0), uv.xy);
}

@fragment
fn fs_main(in: Varying) -> @location(0) vec4f {
    return textureSample(uTexture, uTextureSampler, in.uv) * localUniforms.uColor;
}

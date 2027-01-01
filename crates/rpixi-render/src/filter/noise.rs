//! Makes every pixel a little brighter or darker.
//!
//! Ported from PixiJS v8.24.0 src/filters/defaults/noise/NoiseFilter.ts and noise.wgsl (MIT, see
//! THIRD_PARTY_NOTICES.md), which are based on glfx.js.

use rpixi_core::interface::{
    Filter, FilterProgram, Shader, ShaderResource, UniformGroup, UniformValue,
};

use super::shared_source;

const WGSL: &str = "\
struct NoiseUniforms {
    uNoise: f32,
    @size(12) uSeed: f32,
}
@group(1) @binding(0) var<uniform> noiseUniforms: NoiseUniforms;

fn rand(co: vec2f) -> f32 {
    return fract(sin(dot(co, vec2f(12.9898, 78.233))) * 43758.5453);
}

@fragment
fn mainFragment(
    @location(0) uv: vec2f,
    @builtin(position) position: vec4f,
) -> @location(0) vec4f {
    var color = textureSample(uTexture, uSampler, uv);
    let random = rand(globalTextureCoord(position.xy) * noiseUniforms.uSeed);
    let diff = (random - 0.5) * noiseUniforms.uNoise;
    if (color.a > 0.0) {
        color = vec4f(color.rgb / color.a, color.a);
    }
    return vec4f((color.rgb + diff) * color.a, color.a);
}
";

/// Adds random shades of grey. Clones are the same filter.
#[derive(Clone, Debug)]
pub struct NoiseFilter(UniformGroup);

impl Default for NoiseFilter {
    fn default() -> Self {
        Self::new(0.5)
    }
}

/// From 0 to 1, and different for every filter.
fn random() -> f32 {
    #[cfg(target_arch = "wasm32")]
    {
        js_sys::Math::random() as f32
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        use std::hash::BuildHasher;
        let bits = std::hash::RandomState::new().hash_one(0);
        (bits >> 40) as f32 / (1_u32 << 24) as f32
    }
}

impl NoiseFilter {
    /// `noise` goes from 0 for none to 1. The pattern is a random one.
    pub fn new(noise: f32) -> Self {
        Self::with_seed(noise, random())
    }

    /// Always has the same pattern for the same `seed`, usually a number from 0 to 1.
    pub fn with_seed(noise: f32, seed: f32) -> Self {
        Self(UniformGroup::new([
            ("uNoise", UniformValue::F32(noise)),
            ("uSeed", UniformValue::F32(seed)),
        ]))
    }

    /// For [`Effects::filters`](rpixi_core::interface::Effects::filters). Changes of this filter apply to all that it
    /// returned.
    pub fn filter(&self) -> Filter {
        let source = shared_source!("noise", WGSL);
        let uniforms = ShaderResource::Uniforms(self.0.clone());
        let shader = Shader::new(source).with("noiseUniforms", uniforms);
        Filter::new(FilterProgram::Shader(shader))
    }

    pub fn noise(&self) -> f32 {
        super::get(&self.0, "uNoise")
    }

    pub fn set_noise(&self, noise: f32) {
        super::set(&self.0, "uNoise", noise);
    }

    pub fn seed(&self) -> f32 {
        super::get(&self.0, "uSeed")
    }

    /// Another seed in every frame makes the noise move.
    pub fn set_seed(&self, seed: f32) {
        super::set(&self.0, "uSeed", seed);
    }
}

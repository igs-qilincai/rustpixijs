//! Changes the opacity of a picture as a whole.
//!
//! Ported from PixiJS v8.24.0 src/filters/defaults/alpha/AlphaFilter.ts and alpha.wgsl (MIT, see
//! THIRD_PARTY_NOTICES.md).

use rpixi_core::interface::{
    Filter, FilterProgram, Shader, ShaderResource, UniformGroup, UniformValue,
};

use super::shared_source;

const WGSL: &str = "\
struct AlphaUniforms {
    uAlpha: f32,
}
@group(1) @binding(0) var<uniform> alphaUniforms: AlphaUniforms;

@fragment
fn mainFragment(@location(0) uv: vec2f) -> @location(0) vec4f {
    return textureSample(uTexture, uSampler, uv) * alphaUniforms.uAlpha;
}
";

/// Multiplies everything with an alpha. Different from the alpha of a node, things that overlap do not show through each
/// other. Clones are the same filter.
#[derive(Clone, Debug)]
pub struct AlphaFilter(UniformGroup);

impl Default for AlphaFilter {
    fn default() -> Self {
        Self::new(1.0)
    }
}

impl AlphaFilter {
    pub fn new(alpha: f32) -> Self {
        Self(UniformGroup::new([("uAlpha", UniformValue::F32(alpha))]))
    }

    /// For [`Effects::filters`](rpixi_core::interface::Effects::filters). Changes of this filter apply to all that it
    /// returned.
    pub fn filter(&self) -> Filter {
        let source = shared_source!("alpha", WGSL);
        let uniforms = ShaderResource::Uniforms(self.0.clone());
        let shader = Shader::new(source).with("alphaUniforms", uniforms);
        Filter::new(FilterProgram::Shader(shader))
    }

    pub fn alpha(&self) -> f32 {
        super::get(&self.0, "uAlpha")
    }

    pub fn set_alpha(&self, alpha: f32) {
        super::set(&self.0, "uAlpha", alpha);
    }
}

/// Ported from PixiJS v8.24.0 src/filters/defaults/alpha/__tests__/AlphaFilter.test.ts.
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alpha_can_be_set() {
        let filter = AlphaFilter::default();
        assert_eq!(filter.alpha(), 1.0);
        filter.set_alpha(0.5);
        assert_eq!(filter.alpha(), 0.5);
    }
}

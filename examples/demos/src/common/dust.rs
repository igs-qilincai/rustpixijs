// Ported from PixiJS v8.24.0 examples/shared/DustMotesFilter.ts (MIT, see THIRD_PARTY_NOTICES.md).

use rpixi_core::interface::{
    Filter, FilterProgram, Shader, ShaderResource, ShaderSource, UniformError, UniformGroup,
    UniformValue,
};
use rpixi_render::filter::fragment_source;

/// A field of floating lights. The shader draws at most 200 motes.
#[derive(Clone, Copy, Debug)]
pub struct DustMotesOptions {
    pub count: u32,
    pub speed: f32,
    pub size: f32,
    pub alpha: f32,
    pub color: [u8; 3],
}

impl Default for DustMotesOptions {
    fn default() -> Self {
        Self {
            count: 60,
            speed: 1.,
            size: 0.008,
            alpha: 0.6,
            color: [255; 3],
        }
    }
}

#[derive(Clone, Debug)]
pub struct DustMotesFilter(UniformGroup);

impl Default for DustMotesFilter {
    fn default() -> Self {
        Self::new(DustMotesOptions::default())
    }
}

impl DustMotesFilter {
    pub fn new(options: DustMotesOptions) -> Self {
        let color = options.color.map(|v| f32::from(v) / 255.);
        Self(UniformGroup::new([
            ("uColor", UniformValue::Vec3(color)),
            ("uTime", UniformValue::F32(0.)),
            ("uCount", UniformValue::F32(options.count.min(200) as f32)),
            ("uSpeed", UniformValue::F32(options.speed)),
            ("uSize", UniformValue::F32(options.size)),
            ("uAlpha", UniformValue::F32(options.alpha)),
        ]))
    }

    /// Time in seconds since creation, from the demo clock. Updates all
    /// copies of the filter, including those already on a sprite.
    pub fn set_time(&self, seconds: f64) -> Result<(), UniformError> {
        self.0.set("uTime", seconds as f32)
    }

    pub fn filter(&self) -> Filter {
        thread_local! {
            static SOURCE: ShaderSource = fragment_source("dust motes", WGSL);
        }
        let shader = Shader::new(SOURCE.with(Clone::clone)).with(
            "dustMotesUniforms",
            ShaderResource::Uniforms(self.0.clone()),
        );
        Filter::new(FilterProgram::Shader(shader))
    }
}

// Use the same uniform name as the binding, as in the WebGPU correction
// in tests/demos.toml. Leave the hash on the GPU like the original.
const WGSL: &str = "
struct DustMotesUniforms {
    uColor: vec3f,
    uTime: f32,
    uCount: f32,
    uSpeed: f32,
    uSize: f32,
    uAlpha: f32,
}
@group(1) @binding(0) var<uniform> dustMotesUniforms: DustMotesUniforms;

fn hash(p: vec2f) -> f32 {
    return fract(sin(dot(p, vec2f(127.1, 311.7))) * 43758.5453);
}

@fragment
fn mainFragment(@location(0) uv: vec2f) -> @location(0) vec4f {
    let original = textureSample(uTexture, uSampler, uv);
    if dustMotesUniforms.uSize <= 0.0 {
        return original;
    }
    let aspect = gfu.uInputSize.x / gfu.uInputSize.y;
    let count = min(i32(dustMotesUniforms.uCount), 200);
    var total = 0.0;
    for (var i = 0; i < count; i++) {
        let id = f32(i) + 0.5;
        let rx = hash(vec2f(id, 0.0));
        let ry = hash(vec2f(id, 1.0));
        let rs = hash(vec2f(id, 2.0));
        let speed = hash(vec2f(id, 3.0));
        let phase = hash(vec2f(id, 4.0));
        let brightness = hash(vec2f(id, 5.0));

        let t = dustMotesUniforms.uTime * dustMotesUniforms.uSpeed * (0.3 + speed * 0.7);
        let px = fract(rx + sin(t * 0.7 + phase * 6.283) * 0.08 + cos(t * 0.3 + phase * 3.0) * 0.04);
        let py = fract(ry + cos(t * 0.5 + phase * 4.0) * 0.06 - t * 0.015);

        let diff = (uv - vec2f(px, py)) * vec2f(aspect, 1.0);
        let size = dustMotesUniforms.uSize * (0.3 + rs * 0.7);
        // Negate all three arguments to keep the edges in increasing order on GL.
        let mote = smoothstep(-size, -size * 0.2, -length(diff));
        let twinkle = 0.5 + 0.5 * sin(t * 2.0 + phase * 6.283);
        total += mote * (0.3 + brightness * 0.7) * twinkle;
    }
    let color = original.rgb + dustMotesUniforms.uColor * (total * dustMotesUniforms.uAlpha) * original.a;
    return vec4f(color, original.a);
}
";

#[cfg(all(test, not(target_arch = "wasm32")))]
#[test]
fn motes_use_valid_wgsl() {
    super::check_filter_shader(WGSL);
}

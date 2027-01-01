//! Blend modes that the GPU cannot do by itself: a filter reads what is behind the content.
//!
//! Ported from PixiJS v8.24.0 src/advanced-blend-modes/*.ts, src/filters/blend-modes/BlendModeFilter.ts and
//! src/filters/blend-modes/hls/GLhls.ts (MIT, see THIRD_PARTY_NOTICES.md). Where its shaders for WebGL and WebGPU are
//! different, this is the one for WebGL.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use rpixi_core::interface::{BlendMode, Filter, FilterProgram, Shader};

use super::fragment_source;

/// The colors are multiplied by alpha, and that of the content says how much of the result is used.
const MAIN: &str = "
@group(0) @binding(3) var uBackTexture: texture_2d<f32>;

@fragment
fn mainFragment(@location(0) uv: vec2f) -> @location(0) vec4f {
    let back = textureSample(uBackTexture, uSampler, uv);
    let front = textureSample(uTexture, uSampler, uv);
    let color = blendColors(back.rgb, front.rgb) * front.a + back.rgb * (1.0 - front.a);
    return vec4f(color, front.a + back.a * (1.0 - front.a));
}
";

/// The swizzles that are not their own inverse change the hue. That is how the pictures of PixiJS look.
const HSL: &str = "
fn getLuminosity(c: vec3f) -> f32 {
    return 0.3 * c.r + 0.59 * c.g + 0.11 * c.b;
}

fn setLuminosity(c: vec3f, lum: f32) -> vec3f {
    var color = c + lum - getLuminosity(c);
    // Back into the range of colors.
    let gray = getLuminosity(color);
    let least = min(color.r, min(color.g, color.b));
    let most = max(color.r, max(color.g, color.b));
    if least < 0.0 {
        color = mix(vec3f(gray), color, gray / (gray - least));
    }
    if most > 1.0 {
        color = mix(vec3f(gray), color, (1.0 - gray) / (most - gray));
    }
    return color;
}

fn getSaturation(c: vec3f) -> f32 {
    return max(c.r, max(c.g, c.b)) - min(c.r, min(c.g, c.b));
}

fn setSaturationMinMidMax(c: vec3f, s: f32) -> vec3f {
    if c.z > c.x {
        return vec3f(0.0, (c.y - c.x) * s / (c.z - c.x), s);
    }
    return vec3f(0.0);
}

fn setSaturation(c: vec3f, s: f32) -> vec3f {
    if c.r <= c.g && c.r <= c.b {
        if c.g <= c.b {
            return setSaturationMinMidMax(c.rgb, s).rgb;
        }
        return setSaturationMinMidMax(c.rbg, s).rbg;
    }
    if c.g <= c.r && c.g <= c.b {
        if c.r <= c.b {
            return setSaturationMinMidMax(c.grb, s).grb;
        }
        return setSaturationMinMidMax(c.gbr, s).gbr;
    }
    if c.r <= c.g {
        return setSaturationMinMidMax(c.brg, s).brg;
    }
    return setSaturationMinMidMax(c.bgr, s).bgr;
}
";

/// The body of `blendColors(base: vec3f, blend: vec3f) -> vec3f`. `None` if the GPU can do it by itself.
///
/// Upstream divides by zero in some of them. What is here gives the color that its pictures have there, but does not
/// depend on how a GPU treats numbers that are none.
const fn formula(mode: BlendMode) -> Option<&'static str> {
    Some(match mode {
        BlendMode::Color => "return setLuminosity(blend, getLuminosity(base));",
        BlendMode::ColorBurn => {
            "let burned = 1.0 - (1.0 - base) / max(blend, vec3f(1e-6));
            return select(max(burned, vec3f(0.0)), vec3f(0.0), blend <= vec3f(0.0));"
        }
        BlendMode::ColorDodge => "return base / max(1.0 - blend, vec3f(1e-6));",
        BlendMode::Darken => "return min(base, blend);",
        BlendMode::Difference => "return abs(blend - base);",
        BlendMode::Divide => {
            "let divided = clamp(base / max(blend, vec3f(1e-6)), vec3f(0.0), vec3f(1.0));
            return select(vec3f(1.0), divided, blend > vec3f(0.0));"
        }
        BlendMode::Exclusion => "return base + blend - 2.0 * base * blend;",
        BlendMode::HardLight => {
            "let light = 1.0 - 2.0 * (1.0 - base) * (1.0 - blend);
            return select(light, 2.0 * base * blend, blend < vec3f(0.5));"
        }
        BlendMode::HardMix => "return select(vec3f(0.0), vec3f(1.0), base + blend >= vec3f(1.0));",
        BlendMode::Lighten => "return max(base, blend);",
        BlendMode::LinearBurn => "return max(base + blend - 1.0, vec3f(0.0));",
        BlendMode::LinearDodge => "return min(base + blend, vec3f(1.0));",
        // Upstream burns in both cases.
        BlendMode::LinearLight => {
            "let light = select(2.0 * (blend - 0.5), 2.0 * blend, blend <= vec3f(0.5));
            return max(base + light - 1.0, vec3f(0.0));"
        }
        BlendMode::Luminosity => "return setLuminosity(base, getLuminosity(blend));",
        BlendMode::Negation => "return 1.0 - abs(1.0 - base - blend);",
        BlendMode::Overlay => {
            "let light = 1.0 - 2.0 * (1.0 - base) * (1.0 - blend);
            return select(light, 2.0 * base * blend, base < vec3f(0.5));"
        }
        BlendMode::PinLight => {
            "return select(max(base, 2.0 * (blend - 0.5)), min(base, 2.0 * blend), blend <= vec3f(0.5));"
        }
        BlendMode::Saturation => {
            "return setLuminosity(setSaturation(base, getSaturation(blend)), getLuminosity(base));"
        }
        BlendMode::SoftLight => {
            "let dark = 2.0 * base * blend + base * base * (1.0 - 2.0 * blend);
            let light = sqrt(base) * (2.0 * blend - 1.0) + 2.0 * base * (1.0 - blend);
            return select(light, dark, blend < vec3f(0.5));"
        }
        BlendMode::Subtract => "return max(base - blend, vec3f(0.0));",
        BlendMode::VividLight => {
            "let burned = max(1.0 - (1.0 - base) / max(2.0 * blend, vec3f(1e-6)), vec3f(0.0));
            let dodged = min(base / max(2.0 - 2.0 * blend, vec3f(1e-6)), vec3f(1.0));
            let dark = select(burned, vec3f(0.0), blend <= vec3f(0.0));
            let light = select(dodged, vec3f(1.0), blend >= vec3f(1.0));
            return select(light, dark, blend < vec3f(0.5));"
        }
        _ => return None,
    })
}

fn create(mode: BlendMode) -> Option<Rc<[Filter]>> {
    let formula = formula(mode)?;
    let helpers = match mode {
        BlendMode::Color | BlendMode::Luminosity | BlendMode::Saturation => HSL,
        _ => "",
    };
    let wgsl = format!(
        "fn blendColors(base: vec3f, blend: vec3f) -> vec3f {{\n{formula}\n}}\n{helpers}{MAIN}"
    );
    let source = fragment_source(format!("{mode:?}"), &wgsl);
    let filter = Filter {
        blend_required: true,
        ..Filter::new(FilterProgram::Shader(Shader::new(source)))
    };
    Some([filter].into())
}

/// The filter with which a blend mode that reads the backdrop is drawn, such as `DifferenceBlend` of PixiJS. Applied to
/// a node, it blends the node and its children as one picture. `None` if the GPU can blend by itself.
pub fn blend_filter(mode: BlendMode) -> Option<Filter> {
    blend_filters(mode)?.first().cloned()
}

/// The same filter in a list, as nodes have them. Every call returns the same one.
pub(crate) fn blend_filters(mode: BlendMode) -> Option<Rc<[Filter]>> {
    thread_local! {
        static FILTERS: RefCell<HashMap<BlendMode, Rc<[Filter]>>> = RefCell::default();
    }
    FILTERS.with_borrow_mut(|filters| {
        if let Some(filter) = filters.get(&mode) {
            return Some(Rc::clone(filter));
        }
        let filter = create(mode)?;
        filters.insert(mode, Rc::clone(&filter));
        Some(filter)
    })
}

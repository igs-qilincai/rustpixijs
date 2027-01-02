// Ported from PixiJS v8.24.0 examples/text_filters_cartoon/index.ts (MIT, see THIRD_PARTY_NOTICES.md).

use std::rc::Rc;

use rpixi::app::Context;
use rpixi::assets::FontAsset;
use rpixi_core::interface::{
    FillStyle, Filter, FilterProgram, Shader, ShaderResource, UniformGroup, UniformValue,
};
use rpixi_core::math::Point;
use rpixi_render::filter::fragment_source;
use rpixi_text::style::TextStyle;
use rpixi_text::text::Text;

use crate::demo::{Demo, DemoApp, DemoResult, Setup};

pub const DEMO: Demo = Demo::new("text_filters_cartoon", start).with_setup(Setup {
    background: "#1099bb",
    antialias: true,
    ..Setup::DEFAULT
});

// Sample the three concentric outlines in one pass around the glyph. This
// shader uses the same fixed palette for the entire title on both backends.
const CARTOON: &str = r#"
struct Outline {
    width: f32,
}
@group(1) @binding(0) var<uniform> outline: Outline;

fn coverage(uv: vec2f) -> f32 {
    let p = clamp(uv, gfu.uInputClamp.xy, gfu.uInputClamp.zw);
    return textureSample(uTexture, uSampler, p).a;
}

@fragment
fn mainFragment(@location(0) uv: vec2f) -> @location(0) vec4f {
    let ink = textureSample(uTexture, uSampler, uv).a;
    let radius = vec2f(outline.width) / gfu.uInputSize.xy;
    let down = vec2f(0., radius.y * 0.6);
    var edges = vec3f(0.);
    for (var a = 0.; a <= 6.28318530718; a += 0.0628319) {
        let point = uv + vec2f(cos(a), sin(a)) * radius;
        edges = max(edges, vec3f(coverage(point), coverage(point - down), coverage(point - 2. * down)));
    }

    let white = edges.x * (1. - ink);
    let visible = (1. - white) * (1. - ink);
    let bevel = vec4f(0.65, 0.65, 0.65, 1.) * (edges.y * visible);
    let shadow = vec4f(0., 0., 0., 0.3 * edges.z * visible);

    let local = uv * gfu.uInputSize.xy / gfu.uOutputFrame.zw;
    let bend = 0.54 - 0.05 * sin(3.14159 * local.x);
    let ratio = smoothstep(bend - 0.005, bend + 0.005, local.y);
    let pink = mix(vec3f(237.,66.,124.), vec3f(233.,30.,99.), ratio) / 255.;
    let above = textureSample(uTexture, uSampler, uv - vec2f(0., radius.y * 0.35)).a;
    let inside = 0.3 * ink * (1. - above);
    let face = mix(vec4f(pink, 1.) * ink, vec4f(0., 0., 0., inside), inside);
    return face + vec4f(white) + bevel + shadow;
}"#;

fn outline(width: f32) -> Filter {
    let values = UniformGroup::new([("width", UniformValue::F32(width))]);
    let shader = Shader::new(fragment_source("cartoon title", CARTOON))
        .with("outline", ShaderResource::Uniforms(values));
    Filter {
        padding: width * 2.1,
        ..Filter::new(FilterProgram::Shader(shader))
    }
}

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    let url = "https://pixijs.com/assets/webfont-loader/Grandstander-ExtraBold.ttf";
    let font = cx.app.assets.load::<Rc<FontAsset>>(url);
    let screen = demo.screen();
    demo.wait_for(cx, font, move |cx, _| {
        let style = TextStyle {
            font_family: vec!["Grandstander ExtraBold".into()],
            font_size: 70.,
            font_weight: 800,
            fill: FillStyle::new(0xffffff, 1.),
            filters: Some(Rc::new([outline(7.)])),
            ..TextStyle::default()
        };
        let title = Text::new("Hello World!", style).with_anchor(Point::splat(0.5));
        let node = cx.scene.create_view(title);
        cx.scene
            .set_position(node, [screen.width * 0.5, screen.height * 0.5])?;
        cx.scene.add_child(cx.app.stage(), node)?;
        Ok(())
    });
    Ok(())
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[test]
fn cartoon_filter_validates_against_the_shared_vertex_stage() {
    use rpixi_render::filter::FILTER_WGSL;
    use rpixi_render::wgpu::naga::{
        front::wgsl,
        valid::{Capabilities, ValidationFlags, Validator},
    };
    let source = format!("{CARTOON}\n{FILTER_WGSL}");
    let module = wgsl::parse_str(&source).unwrap();
    Validator::new(ValidationFlags::all(), Capabilities::empty())
        .validate(&module)
        .unwrap();
}

// Ported from PixiJS v8.24.0 examples/filters_custom_interactive_blending.

use rpixi::app::Context;
use rpixi::events::EventType;
use rpixi_core::interface::{
    Effects, EventMode, Filter, FilterProgram, HitArea, NodeKind, Shader, ShaderResource, Texture,
    UniformGroup, UniformValue,
};
use rpixi_core::scene::Sprite;
use rpixi_core::shapes::Rectangle;
use rpixi_render::filter::fragment_source;

use crate::demo::{Demo, DemoApp, DemoResult};

pub const DEMO: Demo = Demo::new("filters_custom_interactive_blending", start);

/// Without `uTime` of the original, which is always 0.
const WGSL: &str = "
struct LocalUniforms {
    uMouse: vec2f,
}
@group(1) @binding(0) var<uniform> localUniforms: LocalUniforms;

@fragment
fn mainFragment(@location(0) uv: vec2f) -> @location(0) vec4f {
    let mouse = localUniforms.uMouse;
    let place = uv * gfu.uInputSize.xy + gfu.uOutputFrame.xy;
    if (length(mouse - place) < 25.0) {
        return vec4f(1.0, 1.0, 0.0, 1.0) * 0.7;
    }
    return vec4f(0.0, (mouse - gfu.uOutputFrame.xy) / gfu.uOutputFrame.zw, 1.0) * 0.5;
}
";

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    let grass = cx.app.assets.load("https://pixijs.com/assets/bg_grass.jpg");
    let app = demo.clone();
    demo.wait_for(cx, grass, move |cx, grass: Texture| {
        let (scene, stage, screen) = (&mut *cx.scene, app.stage(), app.screen());
        let background = scene.create(Sprite::new(grass));
        scene.set_width(background, screen.width)?;
        scene.set_height(background, screen.height)?;
        scene.add_child(stage, background)?;

        let uniforms = UniformGroup::new([("uMouse", UniformValue::Vec2([0.0; 2]))]);
        let resource = ShaderResource::Uniforms(uniforms.clone());
        let shader = Shader::new(fragment_source("blending", WGSL)).with("localUniforms", resource);
        // Nothing is in it, so the filter makes the whole picture.
        let container = scene.create(NodeKind::Container);
        scene.add_child(stage, container)?;
        let (width, height) = (screen.width - 200.0, screen.height - 200.0);
        let effects = Effects {
            filters: Some([Filter::new(FilterProgram::Shader(shader))].into()),
            filter_area: Some(Rectangle::new(100.0, 100.0, width, height)),
            ..Effects::default()
        };
        scene.set_effects(container, effects)?;

        scene.set_hit_area(stage, Some(HitArea::Rectangle(screen)))?;
        scene.set_event_mode(stage, EventMode::Static)?;
        app.on_event(cx, stage, EventType::PointerMove, move |_, event| {
            let mouse = event.global;
            uniforms.set("uMouse", UniformValue::Vec2([mouse.x, mouse.y]))?;
            Ok(())
        })?;
        Ok(())
    });
    Ok(())
}

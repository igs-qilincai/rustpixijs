// Ported from PixiJS v8.24.0 examples/filters_custom-shader_glsl.

use rpixi::app::Context;
use rpixi_core::interface::{
    Effects, Filter, FilterProgram, Shader, ShaderResource, Texture, UniformGroup, UniformValue,
};
use rpixi_core::scene::Sprite;
use rpixi_render::filter::fragment_source;

use crate::demo::{Demo, DemoApp, DemoResult};

pub const DEMO: Demo = Demo::new("filters_custom-shader_glsl", start);

const WGSL: &str = "
struct TimeUniforms {
    uTime: f32,
}
@group(1) @binding(0) var<uniform> timeUniforms: TimeUniforms;

@fragment
fn mainFragment(@location(0) uv: vec2f) -> @location(0) vec4f {
    var color = textureSample(uTexture, uSampler, uv);
    color.r = uv.y + sin(timeUniforms.uTime);
    return color;
}
";

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    let grass = cx.app.assets.load("https://pixijs.com/assets/bg_grass.jpg");
    let app = demo.clone();
    demo.wait_for(cx, grass, move |cx, grass: Texture| {
        let (scene, screen) = (&mut *cx.scene, app.screen());
        let background = scene.create(Sprite::new(grass));
        scene.set_width(background, screen.width)?;
        scene.set_height(background, screen.height)?;
        scene.add_child(app.stage(), background)?;

        let uniforms = UniformGroup::new([("uTime", UniformValue::F32(0.0))]);
        let resource = ShaderResource::Uniforms(uniforms.clone());
        let shader = Shader::new(fragment_source("custom", WGSL)).with("timeUniforms", resource);
        let effects = Effects {
            filters: Some([Filter::new(FilterProgram::Shader(shader))].into()),
            ..Effects::default()
        };
        scene.set_effects(background, effects)?;

        let mut time = 0.0;
        app.on_tick(cx, move |_, tick| {
            time += 0.04 * tick.delta_time;
            uniforms.set("uTime", time as f32)?;
            Ok(())
        });
        Ok(())
    });
    Ok(())
}

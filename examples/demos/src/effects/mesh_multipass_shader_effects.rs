// Ported from PixiJS v8.24.0 examples/mesh_multipass_shader_effects/index.ts and its GLSL shaders (MIT, see THIRD_PARTY_NOTICES.md).
use rpixi::app::Context;
use rpixi::{Geometry, Mesh, Shader, ShaderResource, UniformGroup, UniformValue, mesh_geometry};
use rpixi_core::interface::{
    NodeId, NodeKind, RenderOptions, RenderTarget, Texture, TextureDescriptor, TextureId,
};

use super::mesh_custom_texture_uv::program;
use super::mesh_shared_geometry::VERTEX;
use crate::demo::{Demo, DemoApp, DemoResult};

pub const DEMO: Demo = Demo::new("mesh_multipass_shader_effects", start);

const GRID: &str = "
struct Grid { zoom: f32 }
@group(2) @binding(0) var<uniform> params: Grid;
@fragment
fn fs_main(@location(0) uv: vec2f) -> @location(0) vec4f {
    let cell = floor((uv - 0.5) * 2. * params.zoom);
    let even = (i32(cell.x + cell.y) & 1) == 0;
    return vec4f(vec3f(select(0.4, 0.8, even)), 1.);
}
";

const RIPPLE: &str = "
struct Ripple { amount: f32, phase: f32 }
@group(2) @binding(0) var<uniform> params: Ripple;
@group(2) @binding(1) var grid: texture_2d<f32>;
@group(2) @binding(2) var gridSampler: sampler;
@fragment
fn fs_main(@location(0) uv: vec2f) -> @location(0) vec4f {
    let ring = length(uv - 0.5);
    let gain = 1. + params.amount * sin(25. * ring + params.phase);
    let sample = textureSample(grid, gridSampler, uv);
    return vec4f(sample.rgb * gain, sample.a);
}
";

const NOISE: &str = "
struct Noise { limit: f32 }
@group(2) @binding(0) var<uniform> params: Noise;
@group(2) @binding(1) var noise: texture_2d<f32>;
@group(2) @binding(2) var noiseSampler: sampler;
@fragment
fn fs_main(@location(0) uv: vec2f) -> @location(0) vec4f {
    let value = textureSample(noise, noiseSampler, uv).r;
    return vec4f(step(params.limit, value));
}
";

const WAVE: &str = "
struct Wave { amplitude: f32, time: f32 }
@group(2) @binding(0) var<uniform> params: Wave;
@fragment
fn fs_main(@location(0) uv: vec2f) -> @location(0) vec4f {
    let p = (uv - 0.5) * 2.;
    let harmonics = vec4f(0.25, 0.5, 0.75, 1.);
    let wave = sin(p.x * harmonics + params.time * harmonics);
    let height = vec4f(50., 100., 150., 200.) * wave * params.amplitude * vec4f(1., 1.2, 1.4, 1.6);
    let distanceToCurve = abs(p.y * vec4f(200., 300., 400., 500.) - height);
    let light = vec4f(5., 4., 3., 2.) / distanceToCurve;
    return vec4f(vec3f(light.x + light.y + light.z + light.w), 1.);
}
";

const COMBINE: &str = "
@group(2) @binding(0) var ripple: texture_2d<f32>;
@group(2) @binding(1) var rippleSampler: sampler;
@group(2) @binding(2) var noise: texture_2d<f32>;
@group(2) @binding(3) var noiseSampler: sampler;
@group(2) @binding(4) var wave: texture_2d<f32>;
@group(2) @binding(5) var waveSampler: sampler;
@fragment
fn fs_main(@location(0) uv: vec2f) -> @location(0) vec4f {
    let a = textureSample(ripple, rippleSampler, uv);
    let b = textureSample(wave, waveSampler, uv);
    let weight = textureSample(noise, noiseSampler, uv).r;
    return mix(a, b, weight);
}
";

fn pass(shader: &str, params: &UniformGroup) -> Shader {
    Shader::new(program("pass", VERTEX, shader))
        .with("params", ShaderResource::Uniforms(params.clone()))
}

fn sample(shader: Shader, name: &str, texture: TextureId) -> Shader {
    shader
        .with(name, ShaderResource::Texture(texture))
        .with(format!("{name}Sampler"), ShaderResource::Texture(texture))
}

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    let perlin = cx.app.assets.load("https://pixijs.com/assets/perlin.jpg");
    let app = demo.clone();
    demo.wait_for(cx, perlin, move |cx, image: Texture| {
        compose(cx, &app, image.source())
    });
    Ok(())
}

// Drawing the child into a texture leaves the parent's translation out.
fn intermediate(
    cx: &mut Context<'_>,
    geometry: &Geometry,
    shader: Shader,
    place: [f32; 2],
) -> Result<(NodeId, TextureId), Box<dyn std::error::Error>> {
    let target = cx
        .scene
        .textures
        .create_target(TextureDescriptor::new(200, 200))?;
    let node = cx
        .scene
        .create_view(Mesh::with_shader(geometry.clone(), shader));
    let group = cx.scene.create(NodeKind::Container);
    cx.scene.set_position(group, place)?;
    cx.scene.add_child(group, node)?;
    cx.scene.add_child(cx.app.stage(), group)?;
    Ok((node, target))
}

fn compose(cx: &mut Context<'_>, app: &DemoApp, perlin: TextureId) -> DemoResult {
    let quad = mesh_geometry(
        &[[0., 0.], [200., 0.], [200., 200.], [0., 200.]],
        &[[0., 0.], [1., 0.], [1., 1.], [0., 1.]],
        Some(&[0, 1, 2, 0, 2, 3]),
    );
    let zoom = UniformGroup::new([("zoom", UniformValue::F32(10.))]);
    let grid = intermediate(cx, &quad, pass(GRID, &zoom), [10., 10.])?;

    // PixiJS's example assigns phase on the group, outside its uniform values.
    // The shader therefore keeps the initial phase throughout the animation.
    let ring = UniformGroup::new([
        ("amount", UniformValue::F32(0.5)),
        ("phase", UniformValue::F32(0.)),
    ]);
    let ripple = intermediate(
        cx,
        &quad,
        sample(pass(RIPPLE, &ring), "grid", grid.1),
        [220., 10.],
    )?;

    let threshold = UniformGroup::new([("limit", UniformValue::F32(0.5))]);
    let noise = intermediate(
        cx,
        &quad,
        sample(pass(NOISE, &threshold), "noise", perlin),
        [10., 220.],
    )?;
    let waves = UniformGroup::new([
        ("amplitude", UniformValue::F32(0.75)),
        ("time", UniformValue::F32(0.)),
    ]);
    let wave = intermediate(cx, &quad, pass(WAVE, &waves), [10., 430.])?;

    let mut mix = Shader::new(program("combine", VERTEX, COMBINE));
    for (name, texture) in [("ripple", ripple.1), ("noise", noise.1), ("wave", wave.1)] {
        mix = sample(mix, name, texture);
    }
    let combined = cx.scene.create_view(Mesh::with_shader(quad, mix));
    cx.scene.set_position(combined, [430., 220.])?;
    cx.scene.add_child(app.stage(), combined)?;

    let mut time = 0.0_f64;
    app.on_tick(cx, move |cx, _| {
        time += 1. / 60.;
        zoom.set("zoom", (time.sin() * 5. + 10.) as f32)?;
        waves.set("time", time as f32)?;
        threshold.set("limit", ((time * 0.5).sin() * 0.35 + 0.5) as f32)?;
        for (node, target) in [grid, ripple, noise, wave] {
            cx.render(
                node,
                &RenderOptions {
                    target: RenderTarget::texture(target),
                    ..RenderOptions::default()
                },
            )?;
        }
        Ok(())
    });
    Ok(())
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[test]
fn all_five_programs_validate() {
    for code in [GRID, RIPPLE, NOISE, WAVE, COMBINE] {
        super::mesh_custom_texture_uv::check(&program("pass", VERTEX, code));
    }
}

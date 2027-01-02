// Ported from PixiJS v8.24.0 examples/mesh_custom_texture_uv/index.ts and triangleTextured.{vert,frag} (MIT, see THIRD_PARTY_NOTICES.md).
use rpixi::app::Context;
use rpixi::{
    GLOBAL_UNIFORMS_WGSL, Geometry, LOCAL_UNIFORMS_WGSL, Mesh, Shader, ShaderResource,
    ShaderSource, VertexFormat, mesh_geometry,
};
use rpixi_core::interface::Texture;

use super::mesh_custom_shader_geometry::attribute;
use crate::demo::{Demo, DemoApp, DemoResult};

pub const DEMO: Demo = Demo::new("mesh_custom_texture_uv", start);

pub(super) fn triangle() -> Geometry {
    mesh_geometry(
        &[[-100., -100.], [100., -100.], [100., 100.]],
        &[[0., 0.], [1., 0.], [1., 1.]],
        None,
    )
}

pub(super) fn quad() -> Geometry {
    mesh_geometry(
        &[[-100., -100.], [100., -100.], [100., 100.], [-100., 100.]],
        &[[0., 0.], [1., 0.], [1., 1.], [0., 1.]],
        Some(&[0, 1, 2, 0, 2, 3]),
    )
}

pub(super) fn program(name: &str, vertex: &str, fragment: &str) -> ShaderSource {
    ShaderSource::new(
        name,
        format!("{GLOBAL_UNIFORMS_WGSL}{LOCAL_UNIFORMS_WGSL}{vertex}\n{fragment}"),
    )
}

pub(super) fn textured(source: ShaderSource, texture: &Texture) -> Shader {
    Shader::new(source)
        .with("image", ShaderResource::Texture(texture.source()))
        .with("imageSampler", ShaderResource::Texture(texture.source()))
}

const VERTEX: &str = "
struct Vertex {
    @builtin(position) position: vec4f,
    @location(0) uv: vec2f,
    @location(1) color: vec3f,
}
@vertex
fn vs_main(@location(0) aPosition: vec2f, @location(1) aUV: vec2f, @location(2) aColor: vec3f) -> Vertex {
    let mvp = globalUniforms.uProjectionMatrix * globalUniforms.uWorldTransformMatrix
        * localUniforms.uTransformMatrix;
    return Vertex(vec4f(mvp * vec3f(aPosition, 1.), 1.), aUV, aColor);
}
";

const FRAGMENT: &str = "
@group(2) @binding(0) var image: texture_2d<f32>;
@group(2) @binding(1) var imageSampler: sampler;
@fragment
fn fs_main(vertex: Vertex) -> @location(0) vec4f {
    return textureSample(image, imageSampler, vertex.uv) * vec4f(vertex.color, 1.);
}
";

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    let photo = cx
        .app
        .assets
        .load("https://pixijs.com/assets/bg_scene_rotate.jpg");
    let app = demo.clone();
    demo.wait_for(cx, photo, move |cx, photo: Texture| {
        let mut geometry = triangle();
        geometry.attributes.push(attribute(
            "aColor",
            VertexFormat::Float32x3,
            &[1., 0., 0., 0., 1., 0., 0., 0., 1.],
        ));
        let shader = textured(program("colored texture", VERTEX, FRAGMENT), &photo);
        let node = cx.scene.create_view(Mesh::with_shader(geometry, shader));
        cx.scene.set_position(node, [400., 300.])?;
        cx.scene.add_child(app.stage(), node)?;
        let mut angle = 0.0_f64;
        app.on_tick(cx, move |cx, _| {
            angle += 0.01;
            cx.scene.set_rotation(node, angle as f32)?;
            Ok(())
        });
        Ok(())
    });
    Ok(())
}

#[cfg(all(test, not(target_arch = "wasm32")))]
pub(super) fn check(source: &ShaderSource) {
    use rpixi_render::wgpu::naga::{
        front::wgsl,
        valid::{Capabilities, ValidationFlags, Validator},
    };
    let module = wgsl::parse_str(source.wgsl()).unwrap();
    Validator::new(ValidationFlags::all(), Capabilities::empty())
        .validate(&module)
        .unwrap();
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[test]
fn the_colored_texture_shader_is_valid() {
    check(&program("colored texture", VERTEX, FRAGMENT));
}

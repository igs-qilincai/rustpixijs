// Ported from PixiJS v8.24.0 examples/mesh_shared-shader/index.ts and sharedShader.{vert,frag} (MIT, see THIRD_PARTY_NOTICES.md).
use rpixi::Mesh;
use rpixi::app::Context;
use rpixi_core::interface::Texture;

use super::mesh_custom_texture_uv::{program, quad, textured, triangle};
use super::mesh_shared_geometry::VERTEX;
use crate::demo::{Demo, DemoApp, DemoResult};

pub const DEMO: Demo = Demo::new("mesh_shared-shader", start);

const FRAGMENT: &str = "
@group(2) @binding(0) var image: texture_2d<f32>;
@group(2) @binding(1) var imageSampler: sampler;
@fragment
fn fs_main(@location(0) uv: vec2f) -> @location(0) vec4f {
    return textureSample(image, imageSampler, uv).bgra;
}
";

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    let photo = cx
        .app
        .assets
        .load("https://pixijs.com/assets/bg_rotate.jpg");
    let app = demo.clone();
    demo.wait_for(cx, photo, move |cx, photo: Texture| {
        let shader = textured(program("shared shader", VERTEX, FRAGMENT), &photo);
        let square = cx
            .scene
            .create_view(Mesh::with_shader(quad(), shader.clone()));
        let triangle = cx.scene.create_view(Mesh::with_shader(triangle(), shader));
        cx.scene.set_scale(triangle, [2.; 2])?;
        for node in [square, triangle] {
            cx.scene.set_position(node, [400., 300.])?;
            cx.scene.add_child(app.stage(), node)?;
        }
        let mut angle = 0.0_f64;
        app.on_tick(cx, move |cx, _| {
            angle += 0.01;
            cx.scene.set_rotation(square, -angle as f32)?;
            cx.scene.set_rotation(triangle, angle as f32)?;
            Ok(())
        });
        Ok(())
    });
    Ok(())
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[test]
fn the_shared_shader_is_valid() {
    super::mesh_custom_texture_uv::check(&program("shared shader", VERTEX, FRAGMENT));
}

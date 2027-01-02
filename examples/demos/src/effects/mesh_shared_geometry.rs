// Ported from PixiJS v8.24.0 examples/mesh_shared-geometry/index.ts and sharedGeometry.{vert,frag} (MIT, see THIRD_PARTY_NOTICES.md).
use rpixi::Mesh;
use rpixi::app::Context;

use super::mesh_custom_texture_uv::{program, textured, triangle};
use crate::demo::{Demo, DemoApp, DemoResult};

pub const DEMO: Demo = Demo::new("mesh_shared-geometry", start);

const SCENE: &str = "https://pixijs.com/assets/bg_scene_rotate.jpg";
const LIGHT: &str = "https://pixijs.com/assets/bg_rotate.jpg";
const MAP: &str = "https://pixijs.com/assets/bg_displacement.jpg";

pub(super) const VERTEX: &str = "
struct Vertex {
    @builtin(position) position: vec4f,
    @location(0) uv: vec2f,
}
@vertex
fn vs_main(@location(0) aPosition: vec2f, @location(1) aUV: vec2f) -> Vertex {
    let mvp = globalUniforms.uProjectionMatrix * globalUniforms.uWorldTransformMatrix
        * localUniforms.uTransformMatrix;
    return Vertex(vec4f(mvp * vec3f(aPosition, 1.), 1.), aUV);
}
";

const FRAGMENT: &str = "
@group(2) @binding(0) var image: texture_2d<f32>;
@group(2) @binding(1) var imageSampler: sampler;
@fragment
fn fs_main(@location(0) uv: vec2f) -> @location(0) vec4f {
    return textureSample(image, imageSampler, uv);
}
";

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    let images = cx
        .app
        .assets
        .load_all([SCENE, LIGHT, MAP], Default::default());
    let app = demo.clone();
    demo.wait_for(cx, images, move |cx, images| {
        let geometry = triangle();
        let source = program("shared geometry", VERTEX, FRAGMENT);
        let mut nodes = Vec::with_capacity(3);
        for (image, position, scale, speed) in [
            (MAP, [500., 400.], 3., -0.005),
            (LIGHT, [200., 100.], 1., -0.01),
            (SCENE, [400., 300.], 2., 0.01),
        ] {
            let shader = textured(source.clone(), &images.get(image)?);
            // Geometry clones share the vertex buffers across all three materials.
            let node = cx
                .scene
                .create_view(Mesh::with_shader(geometry.clone(), shader));
            cx.scene.set_position(node, position)?;
            cx.scene.set_scale(node, [scale; 2])?;
            cx.scene.add_child(app.stage(), node)?;
            nodes.push((node, speed, 0.0_f64));
        }
        app.on_tick(cx, move |cx, _| {
            for (node, speed, angle) in &mut nodes {
                *angle += *speed;
                cx.scene.set_rotation(*node, *angle as f32)?;
            }
            Ok(())
        });
        Ok(())
    });
    Ok(())
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[test]
fn the_shared_geometry_shader_is_valid() {
    super::mesh_custom_texture_uv::check(&program("shared geometry", VERTEX, FRAGMENT));
}

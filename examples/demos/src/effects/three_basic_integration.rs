// Ported from PixiJS v8.24.0 examples/three_basic-integration.ts (MIT, see THIRD_PARTY_NOTICES.md).
use rpixi::app::Context;
use rpixi::{
    Buffer, BufferUsage, Geometry, Mesh, Shader, ShaderResource, ShaderSource, UniformGroup,
    UniformValue, VertexFormat,
};
use rpixi_core::graphics::Graphics;
use rpixi_core::interface::{FillStyle, NodeKind};
use rpixi_text::style::TextStyle;
use rpixi_text::text::Text;

use super::mesh_custom_shader_geometry::attribute;
use crate::demo::{Demo, DemoApp, DemoResult, Setup};

pub const DEMO: Demo = Demo::new("three_basic-integration", start).with_setup(Setup {
    background: "#dddddd",
    antialias: true,
    ..Setup::DEFAULT
});

const CUBE: &str = "
struct View { projection: vec2f, rotation: vec2f }
@group(2) @binding(0) var<uniform> view: View;
@vertex
fn vs_main(@location(0) aPosition: vec3f) -> @builtin(position) vec4f {
    let s = view.rotation.x;
    let c = view.rotation.y;
    let x = c * aPosition.x + s * aPosition.z;
    let z = c * aPosition.z - s * aPosition.x;
    let y = c * aPosition.y - s * z;
    let distanceFromCamera = 50. - (s * aPosition.y + c * z);
    let depth = (distanceFromCamera - 0.1) * (2000. / 1999.9);
    return vec4f(vec2f(x, y) * view.projection, depth, distanceFromCamera);
}
@fragment
fn fs_main() -> @location(0) vec4f {
    return vec4f(0., 149. / 255., 221. / 255., 1.);
}
";

// Six faces of a 30-unit cube. The unlit material needs only positions.
fn cube() -> Geometry {
    let positions = [
        [-15., -15., 15.],
        [15., -15., 15.],
        [15., 15., 15.],
        [-15., 15., 15.],
        [-15., -15., -15.],
        [15., -15., -15.],
        [15., 15., -15.],
        [-15., 15., -15.],
    ];
    let faces = [
        [0_u32, 1, 2, 3],
        [5, 4, 7, 6],
        [4, 0, 3, 7],
        [1, 5, 6, 2],
        [3, 2, 6, 7],
        [4, 5, 1, 0],
    ];
    let bytes = faces
        .into_iter()
        .flat_map(|[a, b, c, d]| [a, b, c, a, c, d])
        .flat_map(u32::to_ne_bytes)
        .collect();
    Geometry {
        attributes: vec![attribute(
            "aPosition",
            VertexFormat::Float32x3,
            positions.as_flattened(),
        )],
        indices: Some(Buffer::new(BufferUsage::Index, bytes)),
        ..Geometry::default()
    }
}

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    let screen = demo.screen();
    let f = 1. / 35_f64.to_radians().tan();
    let aspect = f64::from(screen.width) / f64::from(screen.height);
    let view = UniformGroup::new([
        (
            "projection",
            UniformValue::Vec2([(f / aspect) as f32, f as f32]),
        ),
        ("rotation", UniformValue::Vec2([0., 1.])),
    ]);
    let shader = Shader::new(ShaderSource::new("cube", CUBE))
        .with("view", ShaderResource::Uniforms(view.clone()));
    let mut mesh = Mesh::with_shader(cube(), shader);
    mesh.state.depth_test = true;
    mesh.state.depth_write = true;
    mesh.state.culling = true;
    let mesh = cx.scene.create_view(mesh);
    cx.scene.add_child(demo.stage(), mesh)?;

    let layer = cx.scene.create(NodeKind::Container);
    let rectangle = Graphics::new();
    rectangle
        .round_rect(20., 80., 300., 300., 20.)
        .fill(0xffff00);
    let rectangle = cx.scene.create(rectangle);
    let style = TextStyle {
        font_size: 24.,
        fill: FillStyle::new(0, 1.),
        ..TextStyle::default()
    };
    let label = cx.scene.create_view(Text::new("Pixi and Three.js", style));
    cx.scene.add_child(layer, rectangle)?;
    cx.scene.add_child(layer, label)?;
    cx.scene.add_child(demo.stage(), layer)?;

    let mut angle = 0.0_f64;
    demo.on_tick(cx, move |cx, _| {
        angle += 0.01;
        let (s, c) = angle.sin_cos();
        view.set("rotation", [s as f32, c as f32])?;
        // The example uses the width for vertical travel.
        let y = ((cx.app.now_ms() * 0.001).sin() + 1.) * 0.25 * f64::from(screen.width);
        cx.scene.set_position(layer, [0., y as f32])?;
        Ok(())
    });
    Ok(())
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[test]
fn the_depth_shader_is_valid() {
    super::mesh_custom_texture_uv::check(&ShaderSource::new("cube", CUBE));
}

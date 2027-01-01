// Ported from PixiJS v8.24.0 examples/mesh_custom_shader_geometry/index.ts and triangle.wgsl.

use rpixi::app::Context;
use rpixi::{
    Attribute, Buffer, BufferUsage, GLOBAL_UNIFORMS_WGSL, Geometry, LOCAL_UNIFORMS_WGSL, Mesh,
    Shader, ShaderSource, StepMode, VertexFormat,
};

use crate::demo::{Demo, DemoApp, DemoResult};

pub const DEMO: Demo = Demo::new("mesh_custom_shader_geometry", start);

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    // Give the two stages separate entry points as in the patch of the website demo.
    let code = "
        @vertex
        fn vs_main(@location(0) aPosition: vec2f) -> @builtin(position) vec4f {
            let mvp = globalUniforms.uProjectionMatrix * globalUniforms.uWorldTransformMatrix
                * localUniforms.uTransformMatrix;
            return vec4f(mvp * vec3f(aPosition, 1.0), 1.0);
        }
        @fragment
        fn fs_main() -> @location(0) vec4f {
            return vec4f(1.0, 0.0, 0.0, 1.0);
        }
    ";
    triangle(cx, demo, code, None)
}

pub(super) fn attribute(name: &str, format: VertexFormat, data: &[f32]) -> Attribute {
    let bytes = data.iter().flat_map(|value| value.to_ne_bytes()).collect();
    Attribute {
        name: name.into(),
        buffer: Buffer::new(BufferUsage::Vertex, bytes),
        format,
        stride: 0,
        offset: 0,
        step: StepMode::Vertex,
    }
}

pub(super) fn triangle(
    cx: &mut Context<'_>,
    demo: &DemoApp,
    code: &str,
    colors: Option<Attribute>,
) -> DemoResult {
    let position = attribute(
        "aPosition",
        VertexFormat::Float32x2,
        &[-100., -50., 100., -50., 0., 100.],
    );
    let mut geometry = Geometry {
        attributes: vec![position],
        ..Geometry::default()
    };
    geometry.attributes.extend(colors);
    let source = ShaderSource::new(
        "triangle",
        format!("{GLOBAL_UNIFORMS_WGSL}{LOCAL_UNIFORMS_WGSL}{code}"),
    );
    let mesh = Mesh::with_shader(geometry, Shader::new(source));
    let node = cx.scene.create_view(mesh);
    cx.scene.set_position(node, [400., 300.])?;
    cx.scene.add_child(demo.stage(), node)?;
    let mut rotation = 0_f64;
    demo.on_tick(cx, move |cx, _| {
        rotation += 0.01;
        cx.scene.set_rotation(node, rotation as f32)?;
        Ok(())
    });
    Ok(())
}

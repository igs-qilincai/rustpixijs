// Ported from PixiJS v8.24.0 examples/mesh_custom_color_attributes/index.ts and triangleColor.wgsl.

use rpixi::VertexFormat;
use rpixi::app::Context;

use super::mesh_custom_shader_geometry::{attribute, triangle};
use crate::demo::{Demo, DemoApp, DemoResult};

pub const DEMO: Demo = Demo::new("mesh_custom_color_attributes", start);

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    let colors = attribute(
        "aColor",
        VertexFormat::Float32x3,
        &[1., 0., 0., 0., 1., 0., 0., 0., 1.],
    );
    let code = "
        struct VertexOutput {
            @builtin(position) position: vec4f,
            @location(0) vColor: vec3f,
        }
        @vertex
        fn vs_main(@location(0) aPosition: vec2f, @location(1) aColor: vec3f) -> VertexOutput {
            let mvp = globalUniforms.uProjectionMatrix * globalUniforms.uWorldTransformMatrix
                * localUniforms.uTransformMatrix;
            return VertexOutput(vec4f(mvp * vec3f(aPosition, 1.0), 1.0), aColor);
        }
        @fragment
        fn fs_main(@location(0) vColor: vec3f) -> @location(0) vec4f {
            return vec4f(vColor, 1.0);
        }
    ";
    triangle(cx, demo, code, Some(colors))
}

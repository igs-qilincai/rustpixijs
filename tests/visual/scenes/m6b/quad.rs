// The clip-space quad used by PixiJS v8.24.0 tests/visual/scenes/textures
// (MIT, see THIRD_PARTY_NOTICES.md).

use rpixi::{Geometry, StepMode};

use super::shaders::attribute;

pub fn quad(h: f32) -> Geometry {
    let positions = [[-h, -h], [h, -h], [h, h], [-h, -h], [h, h], [-h, h]];
    Geometry {
        attributes: vec![attribute("aPosition", &positions, StepMode::Vertex)],
        ..Geometry::default()
    }
}

pub fn screen(flip_v: bool) -> Geometry {
    let mut geometry = quad(1.);
    let (a, b) = if flip_v { (1., 0.) } else { (0., 1.) };
    let uv = [[0., a], [1., a], [1., b], [0., a], [1., b], [0., b]];
    geometry
        .attributes
        .push(attribute("aUV", &uv, StepMode::Vertex));
    geometry
}

pub const UV_VERTEX: &str = "
    struct VertexOutput { @builtin(position) position: vec4f, @location(0) uv: vec2f }
    @vertex
    fn vs_main(@location(0) aPosition: vec2f, @location(1) aUV: vec2f) -> VertexOutput {
        return VertexOutput(vec4f(aPosition, 0.0, 1.0), aUV);
    }
";

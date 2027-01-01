// Ported from PixiJS v8.24.0 tests/visual/scenes/mesh/{culling-texture,front-facing-winding}.scene.ts
// (MIT, see THIRD_PARTY_NOTICES.md).

use rpixi::{
    Buffer, BufferUsage, GLOBAL_UNIFORMS_WGSL, Geometry, LOCAL_UNIFORMS_WGSL, Mesh, Shader,
    ShaderSource, State, StepMode, mesh_geometry,
};
use rpixi_core::interface::Effects;
use rpixi_render::filter::ColorMatrixFilter;

use super::{Scene, SceneContext, SceneError, add, shaders::attribute};

pub const CULLING: Scene = Scene::new("culling-texture", |cx| Box::pin(culling(cx)));
pub const WINDING: Scene = Scene::new("front-facing-winding", |cx| Box::pin(winding(cx)));

async fn culling(cx: &mut SceneContext) -> Result<(), SceneError> {
    let uv = [[0., 0.], [1., 0.], [0., 1.], [1., 1.]];
    let geometry = mesh_geometry(
        &uv.map(|[x, y]| [x * 100., y * 100.]),
        &uv,
        Some(&[2, 1, 0, 2, 1, 3]),
    );
    for filtered in [false, true] {
        let mut mesh = Mesh::new(geometry.clone(), cx.stage.white()?);
        mesh.state = State {
            culling: true,
            ..State::default()
        };
        let node = add(cx, mesh)?;
        let scene = cx.stage.scene();
        scene.set_tint(node, [255, 0, 0])?;
        if filtered {
            scene.set_position(node, [10., 10.])?;
            let filter = ColorMatrixFilter::new();
            filter.brightness(0.5, true);
            let effects = Effects {
                filters: Some([filter.filter()].into()),
                ..Effects::default()
            };
            scene.set_effects(node, effects)?;
        }
    }
    Ok(())
}

async fn winding(cx: &mut SceneContext) -> Result<(), SceneError> {
    let code = "
        @vertex
        fn vs_main(@location(0) aPosition: vec2f) -> @builtin(position) vec4f {
            let mvp = globalUniforms.uProjectionMatrix * globalUniforms.uWorldTransformMatrix
                * localUniforms.uTransformMatrix;
            return vec4f(mvp * vec3f(aPosition, 1.0), 1.0);
        }
        @fragment
        fn fs_main(@builtin(front_facing) front: bool) -> @location(0) vec4f {
            if (front) {
                return vec4f(0.24, 0.78, 0.35, 1.0);
            }
            return vec4f(0.90, 0.24, 0.28, 1.0);
        }
    ";
    let shader = Shader::new(ShaderSource::new(
        "front-facing",
        format!("{GLOBAL_UNIFORMS_WGSL}{LOCAL_UNIFORMS_WGSL}{code}"),
    ));
    // From top left, in reading order: green, culled, red, green.
    for (position, reversed, clockwise_front_face, culling) in [
        ([0., 0.], false, false, true),
        ([64., 0.], false, true, true),
        ([0., 64.], false, true, false),
        ([64., 64.], true, true, false),
    ] {
        let indices: [u32; 6] = if reversed {
            [2, 1, 0, 3, 2, 0]
        } else {
            [0, 1, 2, 0, 2, 3]
        };
        let geometry = Geometry {
            attributes: vec![attribute(
                "aPosition",
                &[[0., 0.], [0., 64.], [64., 64.], [64., 0.]],
                StepMode::Vertex,
            )],
            indices: Some(Buffer::new(
                BufferUsage::Index,
                indices.into_iter().flat_map(u32::to_ne_bytes).collect(),
            )),
            ..Geometry::default()
        };
        let mut mesh = Mesh::with_shader(geometry, shader.clone());
        mesh.state = State {
            culling,
            clockwise_front_face,
            ..State::DEFAULT_2D
        };
        let node = add(cx, mesh)?;
        cx.stage.scene().set_position(node, position)?;
    }
    Ok(())
}

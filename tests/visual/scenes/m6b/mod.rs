//! M6b: meshes, custom shaders and special textures.

use rpixi_core::interface::{NodeId, View};

use crate::engine::SceneError;
use crate::scene::{Scene, SceneContext};

mod groups;
mod shaders;
mod surfaces;
mod textures;

pub const SCENES: &[Scene] = &[
    groups::REPOINT,
    groups::PROGRAMS,
    groups::BUFFER,
    shaders::INSTANCED,
    shaders::CUSTOM,
    shaders::FULLY_CUSTOM,
    surfaces::PATH,
    textures::TEXTURES,
    surfaces::PLANE,
    surfaces::ROPE,
    surfaces::PERSPECTIVE,
    groups::LAYOUTS,
    surfaces::SHEET,
    shaders::TRIANGLE,
];

fn add(cx: &mut SceneContext, view: impl View) -> Result<NodeId, SceneError> {
    let root = cx.stage.root;
    let scene = cx.stage.scene();
    let node = scene.create_view(view);
    scene.add_child(root, node)?;
    Ok(node)
}

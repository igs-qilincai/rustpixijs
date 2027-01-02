//! M6b: meshes, custom shaders and special textures.

use rpixi_core::interface::{NodeId, View};

use crate::engine::SceneError;
use crate::scene::{Scene, SceneContext};

mod cube;
mod depth;
mod faces;
mod groups;
mod layers;
mod levels;
mod mrt;
mod quad;
mod shaders;
mod surfaces;
mod textures;
mod volume;

pub const SCENES: &[Scene] = &[
    groups::REPOINT,
    groups::PROGRAMS,
    groups::BUFFER,
    faces::REBIND,
    faces::FLIP,
    faces::CULLING,
    shaders::INSTANCED,
    shaders::CUSTOM,
    faces::WINDING,
    shaders::FULLY_CUSTOM,
    surfaces::PATH,
    textures::TEXTURES,
    surfaces::PLANE,
    surfaces::ROPE,
    surfaces::PERSPECTIVE,
    groups::LAYOUTS,
    surfaces::SHEET,
    shaders::TRIANGLE,
    mrt::READ,
    depth::CANVAS_MSAA,
    depth::CANVAS,
    depth::TEXTURE_MSAA,
    depth::REGION,
    depth::FULL,
    layers::PACKED,
    cube::CUBE,
    depth::READ_ONLY,
    mrt::MIP,
    mrt::COLORS,
    volume::SLICES,
    layers::ARRAY,
    layers::CUBE_DEPTH,
    layers::CUBE,
    levels::FRAMED,
    levels::MIP,
    volume::ARRAY,
    volume::MIPMAPS,
    volume::VOLUME,
    volume::RANGED,
];

fn add(cx: &mut SceneContext, view: impl View) -> Result<NodeId, SceneError> {
    let root = cx.stage.root;
    let scene = cx.stage.scene();
    let node = scene.create_view(view);
    scene.add_child(root, node)?;
    Ok(node)
}

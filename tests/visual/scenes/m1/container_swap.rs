// Ported from PixiJS v8.24.0 tests/visual/scenes/container/container-swap.scene.ts (MIT, see THIRD_PARTY_NOTICES.md).

use rpixi_core::interface::NodeId;
use rpixi_core::scene::Sprite;

use crate::engine::SceneError;
use crate::rpixi::RpixiStage;
use crate::scene::{Scene, SceneContext};

pub const SCENE: Scene = Scene::new("container-swap", |cx| Box::pin(build(cx)));

fn create_container(stage: &mut RpixiStage) -> Result<NodeId, SceneError> {
    let white = stage.white()?;
    let container = stage.add(Sprite::new(white.clone()))?;
    let scene = stage.scene();
    let child1 = scene.create(Sprite::new(white.clone()));
    let child2 = scene.create(Sprite::new(white));
    scene.set_tint(child2, [255, 0, 0])?;
    scene.set_position(child2, [16.0, 16.0])?;
    scene.set_size(child1, [32.0, 32.0])?;
    scene.set_size(child2, [32.0, 32.0])?;
    scene.add_child(container, child1)?;
    scene.add_child(container, child2)?;
    Ok(container)
}

async fn build(cx: &mut SceneContext) -> Result<(), SceneError> {
    let container = create_container(&mut cx.stage)?;
    let container2 = create_container(&mut cx.stage)?;
    cx.stage.scene().set_position(container2, [32.0, 32.0])?;
    cx.stage.render()?;

    let root = cx.stage.root;
    let scene = cx.stage.scene();
    let children = [scene.child_at(container, 0)?, scene.child_at(container, 1)?];
    scene.swap_children(container, children[0], children[1])?;
    scene.swap_children(root, container, container2)?;
    Ok(())
}

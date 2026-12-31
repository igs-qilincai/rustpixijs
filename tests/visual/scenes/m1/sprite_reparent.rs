// Ported from PixiJS v8.24.0 tests/visual/scenes/sprite/sprite-reparent.scene.ts (MIT, see THIRD_PARTY_NOTICES.md).

use std::f32::consts::FRAC_PI_4;

use rpixi_core::interface::{NodeKind, Texture};
use rpixi_core::scene::Sprite;

use crate::engine::SceneError;
use crate::scene::{Scene, SceneContext};

pub const SCENE: Scene = Scene::new("sprite-reparent", |cx| Box::pin(build(cx)));

async fn build(cx: &mut SceneContext) -> Result<(), SceneError> {
    let texture: Texture = cx.stage.load("bunny.png").await?;
    let root = cx.stage.root;
    let scene = cx.stage.scene();
    let parent = scene.create(NodeKind::Container);
    let new_parent = scene.create(NodeKind::Container);
    let child = scene.create(Sprite::new(texture.clone()));
    let child2 = scene.create(Sprite::new(texture.clone()));
    let child3 = scene.create(Sprite::new(texture));

    scene.set_position(child3, [0.0, 50.0])?;
    scene.set_scale(child3, [1.5, 1.5])?;

    scene.set_position(new_parent, [100.0, 0.0])?;
    scene.set_scale(new_parent, [2.0, 2.0])?;
    scene.set_rotation(new_parent, FRAC_PI_4)?;

    scene.add_child(new_parent, child2)?;
    scene.add_child(parent, child)?;
    for node in [parent, new_parent, child3] {
        scene.add_child(root, node)?;
    }
    cx.stage.render()?;

    let scene = cx.stage.scene();
    scene.reparent_child(new_parent, child)?;
    scene.reparent_child_at(new_parent, child3, 0)?;
    Ok(())
}

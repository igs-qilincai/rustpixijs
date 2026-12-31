// Ported from PixiJS v8.24.0 tests/visual/scenes/container/transform.scene.ts (MIT, see THIRD_PARTY_NOTICES.md).

use rpixi_core::interface::{NodeKind, Texture};
use rpixi_core::scene::Sprite;

use crate::engine::SceneError;
use crate::scene::{Scene, SceneContext};

pub const SCENE: Scene = Scene::new("transform", |cx| Box::pin(build(cx)));

async fn build(cx: &mut SceneContext) -> Result<(), SceneError> {
    let root = cx.stage.root;
    cx.stage.scene().set_render_group(root, true)?;
    let texture: Texture = cx.stage.load("bunny.png").await?;

    let scene = cx.stage.scene();
    let sprite = scene.create(Sprite::new(texture.clone()));
    scene.set_position(sprite, [100.0, 100.0])?;
    let sprite2 = scene.create(Sprite::new(texture));
    scene.set_position(sprite2, [200.0, 200.0])?;
    scene.set_rotation(sprite2, 0.5)?;
    scene.add_child(root, sprite)?;
    scene.detach(sprite)?;

    let group = scene.create(NodeKind::Container);
    scene.add_child(root, group)?;
    scene.set_scale(group, [0.5, 0.5])?;
    scene.set_position(group, [0.0, 0.0])?;
    scene.add_child(group, sprite)?;
    scene.add_child(group, sprite2)?;
    Ok(())
}

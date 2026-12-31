// Ported from PixiJS v8.24.0 tests/visual/scenes/container/container-visibility.scene.ts (MIT, see THIRD_PARTY_NOTICES.md).

use rpixi_core::interface::NodeId;
use rpixi_core::scene::Sprite;

use crate::engine::SceneError;
use crate::rpixi::RpixiStage;
use crate::scene::{Scene, SceneContext};

pub const SCENE: Scene = Scene::new("container-visibility", |cx| Box::pin(build(cx)));

const SIZE: f32 = 16.0;

fn container(stage: &mut RpixiStage, tint: [u8; 3], x: f32, y: f32) -> Result<NodeId, SceneError> {
    let white = stage.white()?;
    let container = stage.add(Sprite::new(white))?;
    let scene = stage.scene();
    scene.set_tint(container, tint)?;
    scene.set_size(container, [SIZE, SIZE])?;
    scene.set_position(container, [x, y])?;
    Ok(container)
}

async fn build(cx: &mut SceneContext) -> Result<(), SceneError> {
    let not_visible = container(&mut cx.stage, [255, 0, 0], 0.0, 0.0)?;
    cx.stage.scene().set_visible(not_visible, false)?;

    let no_alpha = container(&mut cx.stage, [0, 255, 255], SIZE, 0.0)?;
    cx.stage.scene().set_alpha(no_alpha, 0.0)?;

    let not_renderable = container(&mut cx.stage, [0, 0, 255], 0.0, SIZE)?;
    cx.stage.scene().set_renderable(not_renderable, false)?;

    let with_children = container(&mut cx.stage, [0, 0x99, 255], SIZE, SIZE)?;
    let child = container(&mut cx.stage, [255, 0x99, 0x33], 0.5, 0.5)?;
    let scene = cx.stage.scene();
    scene.set_size(child, [1.0, 1.0])?;
    scene.add_child(with_children, child)?;
    Ok(())
}

// Ported from PixiJS v8.24.0 tests/visual/scenes/container/root-container-visibility.scene.ts and
// root-container-visibility-control.scene.ts (MIT, see THIRD_PARTY_NOTICES.md).

use rpixi_core::interface::Texture;
use rpixi_core::math::Point;
use rpixi_core::scene::Sprite;

use crate::engine::SceneError;
use crate::scene::{Scene, SceneContext};

pub const SCENE: Scene = Scene::new("root-container-visibility", |cx| Box::pin(build(cx, false)))
    .control(|cx| Box::pin(build(cx, true)));

pub const CONTROL: Scene = Scene::new("root-container-visibility-control", |cx| {
    Box::pin(build(cx, true))
});

async fn build(cx: &mut SceneContext, is_visible: bool) -> Result<(), SceneError> {
    let texture: Texture = cx.stage.load("bunny.png").await?;
    let mut bunny = Sprite::new(texture);
    bunny.set_anchor(Point::new(0.5, 0.5));
    let bunny = cx.stage.add(bunny)?;

    let root = cx.stage.root;
    let scene = cx.stage.scene();
    scene.set_position(bunny, [50.0, 50.0])?;
    scene.set_visible(root, is_visible)?;
    Ok(())
}

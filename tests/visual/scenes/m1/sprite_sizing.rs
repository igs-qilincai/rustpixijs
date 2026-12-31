// Ported from PixiJS v8.24.0 tests/visual/scenes/sprite/sprite-sizing.scene.ts (MIT, see THIRD_PARTY_NOTICES.md).

use rpixi_core::interface::Texture;
use rpixi_core::scene::Sprite;

use crate::engine::SceneError;
use crate::scene::{Scene, SceneContext};

pub const SCENE: Scene = Scene::new("sprite-sizing", |cx| Box::pin(build(cx)));

async fn build(cx: &mut SceneContext) -> Result<(), SceneError> {
    let texture: Texture = cx.stage.load("bunny.png").await?;
    let white = cx.stage.white()?;
    let sprite = cx.stage.add(Sprite::new(white))?;
    let scene = cx.stage.scene();
    // Unlike `set_size`, these also hold for the next texture.
    scene.set_width(sprite, 128.0)?;
    scene.set_height(sprite, 128.0)?;
    if let Some(sprite) = scene.view_mut::<Sprite>(sprite) {
        sprite.set_texture(texture);
    }
    Ok(())
}

// Ported from PixiJS v8.24.0 tests/visual/scenes/sprite/sprite-asset-sheet-texture-options.scene.ts
// (MIT, see THIRD_PARTY_NOTICES.md).

use std::rc::Rc;

use rpixi::assets::Spritesheet;
use rpixi_core::scene::Sprite;

use super::{SHEET, frame, nearest};
use crate::scene::Scene;

pub const SCENE: Scene = Scene::new("sprite-asset-sheet-texture-options", |cx| {
    Box::pin(async {
        let sheet: Rc<Spritesheet> = cx.stage.load(nearest(SHEET)).await?;
        let bunny = cx.stage.add(Sprite::new(frame(&sheet, "bunny.png")?))?;
        Ok(cx.stage.scene().set_scale(bunny, [10.0; 2])?)
    })
});

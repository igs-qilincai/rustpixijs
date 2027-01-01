// Ported from PixiJS v8.24.0 tests/visual/scenes/sprite/sprite-asset-sheet.scene.ts (MIT, see THIRD_PARTY_NOTICES.md).

use std::rc::Rc;

use rpixi::assets::Spritesheet;
use rpixi_core::scene::Sprite;

use super::{SHEET, frame};
use crate::scene::Scene;

pub const SCENE: Scene = Scene::new("sprite-asset-sheet", |cx| {
    Box::pin(async {
        let sheet: Rc<Spritesheet> = cx.stage.load(SHEET).await?;
        cx.stage.add(Sprite::new(frame(&sheet, "bunny.png")?))?;
        let sensei = cx
            .stage
            .add(Sprite::new(frame(&sheet, "pic-sensei.jpg")?))?;
        Ok(cx.stage.scene().set_position(sensei, [50.0, 50.0])?)
    })
});

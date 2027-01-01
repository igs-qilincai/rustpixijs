// Ported from PixiJS v8.24.0 tests/visual/scenes/sprite/spritesheet-mutli.scene.ts (MIT, see THIRD_PARTY_NOTICES.md).

use std::rc::Rc;

use rpixi::assets::Spritesheet;
use rpixi_core::math::Point;
use rpixi_core::scene::Sprite;

use super::{cached, nearest};
use crate::scene::Scene;

pub const SCENE: Scene = Scene::new("spritesheet-mutli", |cx| {
    Box::pin(async {
        let file = nearest("/tests/utils/assets/spritesheet/multi-pack-0.json");
        let _: Rc<Spritesheet> = cx.stage.load(file).await?;
        // This image belongs to the second sheet.
        let mut sprite = Sprite::new(cached(cx, "goldmine_10_5.png")?);
        sprite.set_anchor(Point::splat(0.5));
        let goldmine = cx.stage.add(sprite)?;
        Ok(cx.stage.scene().set_scale(goldmine, [3.0; 2])?)
    })
});

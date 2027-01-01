// Ported from PixiJS v8.24.0 tests/visual/scenes/sprite/sprite-trim.scene.ts (MIT, see THIRD_PARTY_NOTICES.md).

use std::rc::Rc;

use rpixi::assets::Spritesheet;
use rpixi_core::graphics::Graphics;
use rpixi_core::interface::{NodeKind, StrokeStyle};
use rpixi_core::scene::Sprite;

use super::cached;
use crate::scene::Scene;

pub const SCENE: Scene = Scene::new("sprite-trim", |cx| {
    Box::pin(async {
        let _: Rc<Spritesheet> = cx.stage.load("sprite-sheet-trim.json").await?;
        let paws = Sprite::new(cached(cx, "paws_1")?);
        let container = cx.stage.add(NodeKind::Container)?;
        let scene = cx.stage.scene();
        scene.set_scale(container, [0.35; 2])?;
        let sprite = scene.create(paws);
        scene.add_child(container, sprite)?;
        let bounds = scene.global_bounds(container)?;
        let outline = Graphics::new();
        outline
            .rect(0.0, 0.0, bounds.max_x, bounds.max_y)
            .stroke(StrokeStyle {
                pixel_line: true,
                ..Default::default()
            });
        cx.stage.add(outline)?;
        Ok(())
    })
});

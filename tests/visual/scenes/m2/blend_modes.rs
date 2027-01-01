// Ported from PixiJS v8.24.0 tests/visual/scenes/filters/blend-modes (MIT, see
// THIRD_PARTY_NOTICES.md).

use rpixi_core::interface::{BlendMode, FillStyle, NodeKind, TextureDescriptor};
use rpixi_core::scene::Sprite;

use super::{graphics, render_into};
use crate::engine::SceneError;
use crate::scene::{Scene, SceneContext};

pub const ADD_ERASE_ALPHA: Scene = Scene::new("blend-mode-add-erase-alpha", |cx| {
    Box::pin(async { add_erase_alpha(cx) })
});

pub const MAX: Scene = Scene::new("blend-mode-max", |cx| {
    Box::pin(async { two_colors(cx, 0xff0000, 0x00ff00, BlendMode::Max) })
});

pub const MIN: Scene = Scene::new("blend-mode-min", |cx| {
    Box::pin(async { two_colors(cx, 0xffff00, 0x00ffff, BlendMode::Min) })
});

fn add_erase_alpha(cx: &mut SceneContext) -> Result<(), SceneError> {
    let half = |color| FillStyle::new(color, 0.5);
    let scene = cx.stage.scene();
    let container = scene.create(NodeKind::Container);
    for (area, fill, blend) in [
        // White over red, each with half of the alpha, ends almost opaque.
        ([0.0, 0.0, 64.0, 128.0], half(0xff0000), BlendMode::Inherit),
        ([0.0, 0.0, 64.0, 128.0], half(0xffffff), BlendMode::Add),
        // The hole depends on the alpha and not on the color.
        (
            [64.0, 0.0, 64.0, 128.0],
            FillStyle::new(0xffffff, 1.0),
            BlendMode::Inherit,
        ),
        (
            [80.0, 32.0, 32.0, 64.0],
            FillStyle::new(0xff0000, 1.0),
            BlendMode::Erase,
        ),
    ] {
        let [x, y, width, height] = area;
        let node = scene.create(graphics(|g| {
            g.rect(x, y, width, height).fill(fill);
        }));
        scene.set_blend(node, blend)?;
        scene.add_child(container, node)?;
    }
    let texture = scene
        .textures
        .create_target(TextureDescriptor::new(128, 128))?;
    render_into(&mut cx.stage, container, texture, Some([0.0; 4]))?;
    cx.stage.add(Sprite::new(texture)).map(drop)
}

fn two_colors(
    cx: &mut SceneContext,
    below: u32,
    above: u32,
    blend: BlendMode,
) -> Result<(), SceneError> {
    let square = |color| {
        graphics(|g| {
            g.rect(0.0, 0.0, 100.0, 100.0).fill(color);
        })
    };
    cx.stage.add(square(below))?;
    let above = cx.stage.add(square(above))?;
    cx.stage.scene().set_blend(above, blend)?;
    Ok(())
}

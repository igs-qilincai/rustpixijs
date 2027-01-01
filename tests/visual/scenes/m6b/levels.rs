// Ported from PixiJS v8.24.0 tests/visual/scenes/textures/render-to-mip-level{,-with-frame}.scene.ts
// (MIT, see THIRD_PARTY_NOTICES.md).

use rpixi_core::graphics::Graphics;
use rpixi_core::interface::{RenderOptions, RenderTarget, ScaleMode, TextureDescriptor};
use rpixi_core::scene::Sprite;
use rpixi_core::shapes::Rectangle;

use super::{Scene, SceneContext, SceneError};

pub const FRAMED: Scene = Scene::new("render-to-mip-level-with-frame", |cx| {
    Box::pin(async { draw(cx, true) })
});
pub const MIP: Scene = Scene::new("render-to-mip-level", |cx| {
    Box::pin(async { draw(cx, false) })
});

fn draw(cx: &mut SceneContext, framed: bool) -> Result<(), SceneError> {
    let (size, mip_level_count, level, scale) = if framed {
        (256, 6, 2, 0.25)
    } else {
        (128, 8, 1, 0.5)
    };
    let descriptor = TextureDescriptor {
        mip_level_count,
        ..TextureDescriptor::new(size, size)
    };
    let mut style = descriptor.style;
    let id = cx.stage.scene().textures.create_target(descriptor)?;
    let mut render = |mip_level, side: f32, frame| {
        let shape = Graphics::new();
        shape.rect(0., 0., side, side).fill("black");
        if mip_level > 0 {
            shape
                .circle(side / 2., side / 2., side * 0.375)
                .fill("white");
        }
        let node = cx.stage.scene().create(shape);
        let options = RenderOptions {
            target: RenderTarget::Texture {
                id,
                mip_level,
                layer: 0,
                frame,
            },
            clear: Some([0., 0., 0., 1.]),
            transform: None,
        };
        cx.stage.app.context().render(node, &options)
    };
    if framed {
        // The rectangle is in base-level coordinates. Its side at mip 2 is 32 pixels.
        render(level, 32., Some(Rectangle::new(128., 128., 128., 128.)))?;
        style.mipmap_filter = ScaleMode::Nearest;
    } else {
        render(0, 128., None)?;
        render(level, 64., None)?;
        style.mipmap_filter = ScaleMode::Linear;
    }
    cx.stage.scene().textures.set_style(id, style)?;
    let sprite = cx.stage.add(Sprite::new(id))?;
    cx.stage.scene().set_scale(sprite, [scale, scale])?;
    cx.stage.scene().set_position(sprite, [10., 10.])?;
    Ok(())
}

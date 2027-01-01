// Ported from PixiJS v8.24.0 tests/visual/scenes/mask/alpha-channel-mask.scene.ts, alpha-inverse-mask.scene.ts,
// alpha-mask.scene.ts, mask-out-of-viewport.scene.ts and trimed-sprite-mask.scene.ts
// (MIT, see THIRD_PARTY_NOTICES.md).

use rpixi_core::graphics::Graphics;
use rpixi_core::interface::{Mask, MaskChannel, NodeId, Texture, TextureFrame};
use rpixi_core::math::Point;
use rpixi_core::scene::Sprite;
use rpixi_core::shapes::Rectangle;
use rpixi_render::GenerateTextureOptions;

use crate::engine::SceneError;
use crate::rpixi::RpixiStage;
use crate::scene::{Scene, SceneContext};

pub const CHANNEL: Scene = Scene::new("alpha-channel-mask", |cx| Box::pin(channel(cx)));
pub const INVERSE: Scene = Scene::new("alpha-inverse-mask", |cx| Box::pin(inverse(cx)));
pub const WHITE: Scene = Scene::new("alpha-mask", |cx| Box::pin(white(cx)));
pub const OUT_OF_VIEWPORT: Scene = Scene::new("mask-out-of-viewport", |cx| {
    Box::pin(out_of_viewport(cx, -256.0))
})
.control(|cx| Box::pin(out_of_viewport(cx, 0.0)));
pub const TRIMMED: Scene = Scene::new("trimed-sprite-mask", |cx| Box::pin(trimmed(cx)));

/// A red square that is masked by a sprite in the middle of the picture.
fn add_masked(
    stage: &mut RpixiStage,
    texture: Texture,
    size: Option<[f32; 2]>,
    mask: impl FnOnce(NodeId) -> Mask,
) -> Result<(), SceneError> {
    let rect = Graphics::new();
    rect.rect(0.0, 0.0, 100.0, 100.0).fill("red");
    let rect = stage.add(rect)?;
    let mut sprite = Sprite::new(texture);
    sprite.set_anchor(Point::new(0.5, 0.5));
    let sprite = stage.add(sprite)?;
    let scene = stage.scene();
    if let Some(size) = size {
        scene.set_size(sprite, size)?;
    }
    scene.set_position(sprite, [64.0, 64.0])?;
    Ok(scene.set_mask(rect, Some(mask(sprite)))?)
}

async fn channel(cx: &mut SceneContext) -> Result<(), SceneError> {
    // With the red channel, nothing would be visible.
    let circle = Graphics::new();
    circle.circle(0.0, 0.0, 25.0).fill(0x0000ff);
    let circle = cx.stage.scene().create(circle);
    let options = GenerateTextureOptions::new(Rectangle::new(-25.0, -25.0, 50.0, 50.0));
    let texture = cx.stage.app.context().generate_texture(circle, &options)?;
    add_masked(&mut cx.stage, texture.into(), None, |mask| Mask {
        channel: MaskChannel::Alpha,
        ..Mask::new(mask)
    })
}

async fn inverse(cx: &mut SceneContext) -> Result<(), SceneError> {
    let texture: Texture = cx.stage.load("blurredCircle.png").await?;
    add_masked(&mut cx.stage, texture, Some([50.0, 50.0]), |mask| Mask {
        inverse: true,
        ..Mask::new(mask)
    })
}

async fn white(cx: &mut SceneContext) -> Result<(), SceneError> {
    let texture = cx.stage.white()?;
    add_masked(&mut cx.stage, texture, Some([50.0, 50.0]), Mask::new)
}

async fn out_of_viewport(cx: &mut SceneContext, x: f32) -> Result<(), SceneError> {
    let texture: Texture = cx.stage.load("bunny.png").await?;
    let sprite = cx.stage.add(Sprite::new(texture.clone()))?;
    let mask = cx.stage.add(Sprite::new(texture))?;
    let scene = cx.stage.scene();
    scene.set_mask(sprite, Some(Mask::new(mask)))?;
    Ok(scene.set_position(mask, [x, 0.0])?)
}

async fn trimmed(cx: &mut SceneContext) -> Result<(), SceneError> {
    let texture: Texture = cx.stage.load("blurredCircle.png").await?;
    let frame = TextureFrame {
        frame: Some(Rectangle::new(0.0, 0.0, 200.0, 200.0)),
        orig: Some(Rectangle::new(0.0, 0.0, 400.0, 300.0)),
        trim: Some(Rectangle::new(100.0, 100.0, 200.0, 200.0)),
        ..TextureFrame::default()
    };
    let texture = Texture::new(texture.source(), frame);
    add_masked(&mut cx.stage, texture, Some([40.0, 30.0]), |mask| Mask {
        inverse: true,
        ..Mask::new(mask)
    })
}

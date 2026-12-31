// Ported from PixiJS v8.24.0 tests/visual/scenes/textures/dynamic-texture.scene.ts (MIT, see THIRD_PARTY_NOTICES.md).

use rpixi_core::interface::{SamplerStyle, ScaleMode, Texture, TextureFrame, WrapMode};
use rpixi_core::scene::Sprite;
use rpixi_core::shapes::Rectangle;

use crate::engine::SceneError;
use crate::scene::{Scene, SceneContext};

pub const SCENE: Scene = Scene::new("dynamic-texture", |cx| Box::pin(build(cx)));

fn frame(size: f32) -> TextureFrame {
    TextureFrame {
        frame: Some(Rectangle::new(0.0, 0.0, size, size)),
        ..TextureFrame::default()
    }
}

async fn build(cx: &mut SceneContext) -> Result<(), SceneError> {
    let bunny: Texture = cx.stage.load("bunny.png").await?;
    let texture = Texture::new(bunny.source(), frame(16.0));
    let repeat = SamplerStyle::new(WrapMode::Repeat, ScaleMode::Linear);
    let textures = &mut cx.stage.scene().textures;
    textures.set_style(bunny.source(), repeat)?;
    cx.stage.add(Sprite::new(texture.clone()))?;
    cx.stage.render()?;

    texture.set_frame(frame(128.0));
    Ok(())
}

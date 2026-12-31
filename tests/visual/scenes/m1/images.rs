// Ported from PixiJS v8.24.0 tests/visual/scenes/textures/image-source-texture.scene.ts, mipmap.scene.ts,
// non-premultiplied-alpha.scene.ts and premultiplied-alpha.scene.ts (MIT, see THIRD_PARTY_NOTICES.md).

use rpixi::assets::{TextureOptions, UnresolvedAsset};
use rpixi_core::interface::{AlphaMode, Texture};
use rpixi_core::math::Point;
use rpixi_core::scene::Sprite;

use super::embedded;
use crate::engine::SceneError;
use crate::scene::{Scene, SceneContext};

pub const IMAGE_SOURCE: Scene = Scene::new("image-source-texture", |cx| {
    Box::pin(async {
        let image = embedded::load(cx, "image-source-texture", "base64Image").await?;
        cx.stage.add(Sprite::new(image)).map(drop)
    })
});

pub const MIPMAP: Scene = Scene::new("mipmap", |cx| Box::pin(mipmap(cx)));

pub const NON_PREMULTIPLIED: Scene = Scene::new("non-premultiplied-alpha", |cx| {
    Box::pin(with_alpha_mode(
        cx,
        "blurredCircle.png",
        AlphaMode::Straight,
    ))
});

pub const PREMULTIPLIED: Scene = Scene::new("premultiplied-alpha", |cx| {
    Box::pin(with_alpha_mode(
        cx,
        "cloud-pot-pma.png",
        AlphaMode::Premultiplied,
    ))
});

async fn mipmap(cx: &mut SceneContext) -> Result<(), SceneError> {
    let options = TextureOptions::default().with_mipmaps();
    let bunny = UnresolvedAsset::from("bunny.png").with_data(options);
    let texture: Texture = cx.stage.load(bunny).await?;
    let mut sprite = Sprite::new(texture);
    sprite.set_anchor(Point::new(0.5, 0.5));
    let sprite = cx.stage.add(sprite)?;
    let scene = cx.stage.scene();
    scene.set_scale(sprite, [0.5, 0.5])?;
    scene.set_position(sprite, [64.0, 64.0])?;
    Ok(())
}

async fn with_alpha_mode(
    cx: &mut SceneContext,
    name: &str,
    mode: AlphaMode,
) -> Result<(), SceneError> {
    let options = TextureOptions::default().with_alpha_mode(mode);
    let image = UnresolvedAsset::from(name).with_data(options);
    let texture: Texture = cx.stage.load(image).await?;
    cx.stage.add(Sprite::new(texture)).map(drop)
}

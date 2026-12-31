// Ported from PixiJS v8.24.0 tests/visual/scenes/textures/external-source-texture.scene.ts and
// external-source-texture-update.scene.ts (MIT, see THIRD_PARTY_NOTICES.md).

use rpixi_core::interface::{Texture, TextureDescriptor, TextureId};
use rpixi_core::scene::Sprite;
use rpixi_render::wgpu;

use super::embedded;
use crate::engine::SceneError;
use crate::rpixi::RpixiStage;
use crate::scene::{Scene, SceneContext};

pub const SCENE: Scene = Scene::new("external-source-texture", |cx| {
    Box::pin(async {
        let image = embedded::load(cx, "external-source-texture", "base64Image").await?;
        add_external(&mut cx.stage, &image).map(drop)
    })
});

pub const UPDATE: Scene = Scene::new("external-source-texture-update", |cx| Box::pin(update(cx)));

fn missing() -> SceneError {
    SceneError::Engine("the renderer has no such texture".to_owned())
}

/// Lets the renderer upload an image and returns its texture. The scene pretends that it comes from somewhere else.
fn upload(stage: &mut RpixiStage, image: &Texture) -> Result<wgpu::Texture, SceneError> {
    let cx = stage.app.context();
    let renderer = cx.app.wgpu().ok_or_else(missing)?;
    let texture = renderer.texture(&cx.scene.textures, image.source());
    texture.ok_or_else(missing)
}

fn bind(stage: &mut RpixiStage, id: TextureId, texture: wgpu::Texture) -> Result<(), SceneError> {
    let cx = stage.app.context();
    let renderer = cx.app.wgpu().ok_or_else(missing)?;
    renderer.bind_texture(&cx.scene.textures, id, texture);
    Ok(())
}

fn add_external(stage: &mut RpixiStage, image: &Texture) -> Result<TextureId, SceneError> {
    let texture = upload(stage, image)?;
    let descriptor = TextureDescriptor::new(texture.width(), texture.height());
    let external = stage.scene().textures.create_target(descriptor)?;
    bind(stage, external, texture)?;
    stage.add(Sprite::new(external))?;
    Ok(external)
}

async fn update(cx: &mut SceneContext) -> Result<(), SceneError> {
    const SOURCE: &str = "external-source-texture-update";
    let image = embedded::load(cx, SOURCE, "base64Image").await?;
    let bunny = embedded::load(cx, SOURCE, "bunnyBase64Image").await?;
    let bunny = upload(&mut cx.stage, &bunny)?;
    let external = add_external(&mut cx.stage, &image)?;
    cx.stage.render()?;

    let textures = &mut cx.stage.scene().textures;
    textures.resize_target(external, bunny.width(), bunny.height())?;
    bind(&mut cx.stage, external, bunny)
}

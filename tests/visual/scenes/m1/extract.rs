// Ported from PixiJS v8.24.0 tests/visual/scenes/textures/extract.scene.ts (MIT, see THIRD_PARTY_NOTICES.md).

use std::time::Duration;

use rpixi::assets::{TextureOptions, UnresolvedAsset};
use rpixi_core::interface::{CaptureOptions, Texture, TextureDescriptor};
use rpixi_core::scene::Sprite;
use rpixi_core::shapes::Rectangle;
use rpixi_render::GenerateTextureOptions;

use crate::engine::SceneError;
use crate::frame::Frame;
use crate::rpixi::RpixiStage;
use crate::scene::{Scene, SceneContext};

pub const SCENE: Scene = Scene::new("extract", |cx| Box::pin(build(cx)));

const CELL_SIZE: f32 = 35.0;

fn add_sprite(stage: &mut RpixiStage, texture: Texture, x: f32, y: f32) -> Result<(), SceneError> {
    let sprite = stage.add(Sprite::new(texture))?;
    let scene = stage.scene();
    scene.set_position(sprite, [x, y])?;
    scene.set_scale(sprite, [0.25, 0.25])?;
    Ok(())
}

async fn build(cx: &mut SceneContext) -> Result<(), SceneError> {
    let options = TextureOptions::default().with_resolution(0.5);
    let photo = UnresolvedAsset::from("profile-abel@0.5x.jpg").with_data(options);
    let texture: Texture = cx.stage.load(photo).await?;
    let container = cx.stage.scene().create(Sprite::new(texture));
    let size = cx.stage.scene().size(container)?;

    let options = CaptureOptions {
        width: size.x as u32,
        height: size.y as u32,
        clear: [0.0; 4],
        transform: None,
        antialias: false,
        timeout: Duration::from_secs(10),
    };
    let image = cx
        .stage
        .app
        .context()
        .capture(container, 1.0, &options)
        .await?;

    // Canvases are pixels here.
    let descriptor = TextureDescriptor::new(image.width, image.height);
    let textures = &mut cx.stage.scene().textures;
    let canvas = textures.create(descriptor, image.pixels.clone())?;
    add_sprite(&mut cx.stage, canvas.into(), 0.0, 0.0)?;

    let png = Frame::new(image.width, image.height, image.pixels.clone())?.to_png()?;
    let assets = &cx.stage.app.context().app.assets;
    assets.add_file("extracted.png", png);
    let as_image: Texture = cx.stage.load("extracted.png").await?;
    add_sprite(&mut cx.stage, as_image, CELL_SIZE, 0.0)?;

    let descriptor = TextureDescriptor::new(image.width, image.height);
    let textures = &mut cx.stage.scene().textures;
    let pixels = textures.create(descriptor, image.pixels)?;
    add_sprite(&mut cx.stage, pixels.into(), CELL_SIZE * 2.0, 0.0)?;

    let region = Rectangle::new(0.0, 0.0, size.x, size.y);
    let mut context = cx.stage.app.context();
    let as_texture = context.generate_texture(container, &GenerateTextureOptions::new(region))?;
    add_sprite(&mut cx.stage, as_texture.into(), 0.0, CELL_SIZE)
}

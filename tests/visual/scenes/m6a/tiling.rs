// Ported from PixiJS v8.24.0 tests/visual/scenes/sprite/tiling-sprite*.scene.ts
// (MIT, see THIRD_PARTY_NOTICES.md).

use rpixi_core::graphics::Graphics;
use rpixi_core::interface::{
    BlendMode, NodeId, NodeKind, SamplerStyle, ScaleMode, StrokeStyle, Texture, TextureDescriptor,
    TextureFrame, WrapMode,
};
use rpixi_core::math::Point;
use rpixi_core::objects::TilingSprite;
use rpixi_core::scene::Sprite;
use rpixi_core::shapes::Rectangle;
use rpixi_render::GenerateTextureOptions;

use crate::engine::{SceneError, Setup};
use crate::rpixi::RpixiStage;
use crate::scene::{Scene, SceneContext};

pub const NORMAL: Scene = Scene::new("tiling-sprite", |cx| Box::pin(normal(cx)));
pub const ROTATION: Scene =
    Scene::new("tiling-sprite-rotation", |cx| Box::pin(rotation(cx))).setup(Setup::sized(310, 120));
pub const CLAMP: Scene = Scene::new("tiling-sprite-clamp-offset", |cx| Box::pin(clamp(cx)));
pub const POSITION: Scene = Scene::new("tiling-sprite-tile-position-resolution", |cx| {
    Box::pin(position(cx))
});
pub const TRANSLUCENT: Scene =
    Scene::new("tiling-sprite-translucent", |cx| Box::pin(translucent(cx)));
pub const UVS: Scene =
    Scene::new("tiling-sprite-uvs", |cx| Box::pin(uvs(cx))).setup(Setup::sized(256, 128));

const BUNNY: &str = "/tests/utils/assets/textures/bunny.png";

fn add(stage: &mut RpixiStage, sprite: TilingSprite, x: f32, y: f32) -> Result<NodeId, SceneError> {
    let node = stage.add(NodeKind::Custom(Box::new(sprite)))?;
    stage.scene().set_position(node, [x, y])?;
    Ok(node)
}

async fn normal(cx: &mut SceneContext) -> Result<(), SceneError> {
    let stage = &mut cx.stage;
    let image: Texture = stage.load(BUNNY).await?;
    add(
        stage,
        TilingSprite::new(image.clone(), 100.0, 50.0),
        0.0,
        0.0,
    )?;
    let node = add(stage, TilingSprite::new(image, 100.0, 50.0), 0.0, 50.0)?;
    Ok(stage.scene().set_blend(node, BlendMode::Screen)?)
}

async fn rotation(cx: &mut SceneContext) -> Result<(), SceneError> {
    let stage = &mut cx.stage;
    let image: Texture = stage.load(BUNNY).await?;
    for (x, w, h) in [
        (10.0, 100.0, 100.0),
        (120.0, 140.0, 50.0),
        (270.0, 30.0, 100.0),
    ] {
        let mut sprite = TilingSprite::new(image.clone(), w, h);
        sprite.tile_rotation = std::f32::consts::FRAC_PI_4;
        add(stage, sprite, x, 10.0)?;
    }
    Ok(())
}

async fn clamp(cx: &mut SceneContext) -> Result<(), SceneError> {
    let stage = &mut cx.stage;
    let bunny: Texture = stage.load(BUNNY).await?;
    for (resolution, y) in [(1.0, 0.0), (2.0, 50.0)] {
        let root = stage.scene().create(Sprite::new(bunny.clone()));
        let region = stage.scene().local_bounds(root)?.rectangle();
        let mut options = GenerateTextureOptions::new(region);
        options.resolution = Some(resolution);
        let source = stage.app.context().generate_texture(root, &options)?;
        let mut sprite = TilingSprite::new(source, 100.0, 50.0);
        sprite.clamp_offset = stage
            .scene()
            .textures
            .get(source)
            .ok_or_else(|| SceneError::Engine("missing generated texture".to_owned()))?
            .descriptor()
            .width as f32
            * 0.5;
        add(stage, sprite, 0.0, y)?;
    }
    Ok(())
}

async fn position(cx: &mut SceneContext) -> Result<(), SceneError> {
    let stage = &mut cx.stage;
    let source = Graphics::new();
    source
        .rect(0.0, 0.0, 8.0, 16.0)
        .fill(0xff2244)
        .rect(8.0, 0.0, 8.0, 16.0)
        .fill(0x2288ff);
    let root = stage.scene().create(source);
    let mut options = GenerateTextureOptions::new(Rectangle::new(0.0, 0.0, 16.0, 16.0));
    options.resolution = Some(2.0);
    let texture = stage.app.context().generate_texture(root, &options)?;
    for (shift, y) in [(0.0, 0.0), (8.0, 64.0)] {
        let mut sprite = TilingSprite::new(texture, 128.0, 64.0);
        sprite.tile_position.x = shift;
        add(stage, sprite, 0.0, y)?;
    }
    Ok(())
}

async fn translucent(cx: &mut SceneContext) -> Result<(), SceneError> {
    let stage = &mut cx.stage;
    let mut descriptor = TextureDescriptor::new(16, 16);
    descriptor.style = SamplerStyle::new(WrapMode::ClampToEdge, ScaleMode::Nearest);
    // Straight RGBA. Texture upload premultiplies it, just like the canvas source.
    let pixels = (0..256)
        .flat_map(|i| {
            let (x, y) = (i % 16, i / 16);
            if !(2..14).contains(&x) || !(2..14).contains(&y) {
                return [0, 255, 0, 255];
            }
            match (x < 8, y < 8) {
                (true, true) => [255, 0, 0, 128],
                (false, true) => [0; 4],
                (true, false) => [255; 4],
                (false, false) => [0, 0, 0, 128],
            }
        })
        .collect();
    let source = stage.scene().textures.create(descriptor, pixels)?;
    let image = Texture::new(
        source,
        TextureFrame {
            frame: Some(Rectangle::new(2.0, 2.0, 12.0, 12.0)),
            ..TextureFrame::default()
        },
    );
    let mut sprite = TilingSprite::new(image, 128.0, 128.0);
    sprite.tile_scale = Point::splat(2.0);
    sprite.tile_position = Point::splat(6.0);
    add(stage, sprite, 0.0, 0.0)?;
    Ok(())
}

async fn uvs(cx: &mut SceneContext) -> Result<(), SceneError> {
    let stage = &mut cx.stage;
    let image: Texture = stage.load(BUNNY).await?;
    for (x, respect, color) in [(64.0, true, 0xff0000_u32), (192.0, false, 0x00ff00)] {
        let parent = stage.add(NodeKind::Container)?;
        let scene = stage.scene();
        scene.set_position(parent, [x, 64.0])?;
        let mut sprite = TilingSprite::new(image.clone(), 1.0, 1.0);
        sprite.set_size(100.0, 100.0);
        sprite.anchor = Point::splat(0.5);
        sprite.apply_anchor_to_texture = respect;
        let sprite = scene.create_view(sprite);
        let rect = scene.global_bounds(sprite)?.rectangle();
        let line = StrokeStyle {
            pixel_line: true,
            ..StrokeStyle::new(1.0, color)
        };
        let origin = if respect { 0.0 } else { -50.0 };
        let graphics = Graphics::new();
        graphics
            .rect(rect.x, rect.y, rect.width, rect.height)
            .stroke(line.clone())
            .close_path()
            .circle(origin, origin, 4.0)
            .fill(0xffffff)
            .stroke(line);
        let outline = scene.create(graphics);
        scene.add_child(parent, sprite)?;
        scene.add_child(parent, outline)?;
    }
    Ok(())
}

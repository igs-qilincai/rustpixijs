// Ported from PixiJS v8.24.0 tests/visual/scenes/sprite/nine-slice.scene.ts,
// nine-slice-full-border.scene.ts and nine-slice-trim.scene.ts (MIT, see THIRD_PARTY_NOTICES.md).

use rpixi_core::graphics::Graphics;
use rpixi_core::interface::{
    NodeId, NodeKind, RenderOptions, RenderTarget, Texture, TextureBorders, TextureDescriptor,
    TextureFrame,
};
use rpixi_core::math::Point;
use rpixi_core::objects::NineSliceSprite;
use rpixi_core::scene::Sprite;
use rpixi_core::shapes::Rectangle;

use crate::engine::{SceneError, Setup};
use crate::rpixi::RpixiStage;
use crate::scene::{Scene, SceneContext};

pub const NORMAL: Scene = Scene::new("nine-slice", |cx| Box::pin(normal(cx)));
pub const TRIM: Scene = Scene::new("nine-slice-trim", |cx| Box::pin(trim(cx)));
pub const FULL: Scene =
    Scene::new("nine-slice-full-border", |cx| Box::pin(full(cx))).setup(Setup::sized(320, 160));

fn panel(texture: &Texture, width: f32, height: f32, border: f32) -> NineSliceSprite {
    let mut panel = NineSliceSprite::new(texture.clone(), width, height);
    panel.borders = TextureBorders {
        left: border,
        right: border,
        top: border,
        bottom: border,
    };
    panel
}

fn render(
    stage: &mut RpixiStage,
    root: NodeId,
    width: u32,
    height: u32,
) -> Result<Texture, SceneError> {
    let mut cx = stage.app.context();
    let source = cx
        .scene
        .textures
        .create_target(TextureDescriptor::new(width, height))?;
    cx.render(
        root,
        &RenderOptions {
            target: RenderTarget::texture(source),
            clear: Some([0.0; 4]),
            transform: None,
        },
    )?;
    Ok(source.into())
}

async fn normal(cx: &mut SceneContext) -> Result<(), SceneError> {
    let stage = &mut cx.stage;
    let button: Texture = stage.load("big-rect-button-border.png").await?;
    let large = panel(&button, 128.0, 128.0, 52.0);
    stage.add(NodeKind::Custom(Box::new(large)))?;
    let mut small = panel(&button, 64.0, 64.0, 52.0);
    small.anchor = Point::splat(0.5);
    let small = stage.add(NodeKind::Custom(Box::new(small)))?;
    stage.scene().set_position(small, Point::splat(64.0))?;
    Ok(())
}

async fn trim(cx: &mut SceneContext) -> Result<(), SceneError> {
    let stage = &mut cx.stage;
    let button: Texture = stage.load("big-rect-button-border.png").await?;
    let scene = stage.scene();
    let stamp = scene.create(Sprite::new(button));
    let size = scene.size(stamp)?;
    scene.set_position(stamp, Point::splat(10.0))?;
    let atlas = render(stage, stamp, size.x as u32 + 20, size.y as u32 + 20)?;
    let frame = Rectangle::new(10.0, 10.0, size.x, size.y);
    atlas.set_frame(TextureFrame {
        frame: Some(frame),
        trim: Some(frame),
        orig: Some(Rectangle::new(0.0, 0.0, size.x + 20.0, size.y + 20.0)),
        ..TextureFrame::default()
    });
    for (x, height) in [(0.0, 60.0), (64.0, 120.0)] {
        let button = panel(&atlas, 60.0, height, 52.0);
        let node = stage.add(NodeKind::Custom(Box::new(button)))?;
        stage.scene().set_position(node, [x, 0.0])?;
    }
    Ok(())
}

async fn full(cx: &mut SceneContext) -> Result<(), SceneError> {
    let stage = &mut cx.stage;
    let graphic = Graphics::new();
    for (x, y, rgb) in [
        (0.0, 0.0, 0xff0000u32),
        (120.0, 0.0, 0x00ff00),
        (0.0, 120.0, 0x0000ff),
        (120.0, 120.0, 0xffff00),
    ] {
        graphic.rect(x, y, 120.0, 120.0).fill(rgb);
    }
    graphic.rect(116.0, 0.0, 8.0, 240.0).fill(0xffffff);
    graphic.rect(0.0, 116.0, 240.0, 8.0).fill(0xffffff);
    let root = stage.scene().create(graphic);
    let texture = render(stage, root, 240, 240)?;
    let sprite = panel(&texture, 280.0, 112.0, 120.0);
    let node = stage.add(NodeKind::Custom(Box::new(sprite)))?;
    stage.scene().set_position(node, [20.0, 24.0])?;
    Ok(())
}

// Ported from PixiJS v8.24.0 tests/visual/scenes/filters/blend-modes/**/*.scene.ts
// (MIT, see THIRD_PARTY_NOTICES.md).

use rpixi_core::graphics::Graphics;
use rpixi_core::interface::{BlendMode, CacheOptions, Filter, NodeId, NodeKind, Texture};
use rpixi_core::math::Point;
use rpixi_core::scene::Sprite;
use rpixi_core::shapes::Rectangle;
use rpixi_render::GenerateTextureOptions;
use rpixi_render::filter::{AlphaFilter, blend_filter};

use super::set_filters;
use crate::engine::{SceneError, Setup};
use crate::rpixi::RpixiStage;
use crate::scene::{Scene, SceneContext};

pub const RENDER_TEXTURE: Scene = Scene::new("blend-mode-render-texture", |cx| {
    Box::pin(render_texture(cx))
});
pub const SKIPPED_PARENT_FILTER: Scene = Scene::new("blend-mode-skipped-parent-filter", |cx| {
    Box::pin(skipped_parent_filter(cx))
});
pub const GROUPS: Scene = Scene::new("cached-containers-advanced-blend-modes", |cx| {
    Box::pin(groups(cx))
});
pub const CACHED: Scene = Scene::new("cached-multiple-blend-modes", |cx| Box::pin(cached(cx)));
pub const NESTED: Scene = Scene::new("deeply-nested-cached-containers", |cx| Box::pin(nested(cx)))
    .setup(Setup::sized(64, 64));

fn add_child(
    stage: &mut RpixiStage,
    parent: NodeId,
    kind: impl Into<NodeKind>,
) -> Result<NodeId, SceneError> {
    let scene = stage.scene();
    let node = scene.create(kind);
    scene.add_child(parent, node)?;
    Ok(node)
}

/// `Texture.WHITE` in a size and color.
fn add_background(
    stage: &mut RpixiStage,
    parent: NodeId,
    size: Point,
    tint: [u8; 3],
) -> Result<NodeId, SceneError> {
    let white = Sprite::new(stage.white()?);
    let node = add_child(stage, parent, white)?;
    let scene = stage.scene();
    scene.set_width(node, size.x)?;
    scene.set_height(node, size.y)?;
    scene.set_tint(node, tint)?;
    Ok(node)
}

fn centered(texture: Texture) -> Sprite {
    let mut sprite = Sprite::new(texture);
    sprite.set_anchor(Point::new(0.5, 0.5));
    sprite
}

async fn render_texture(cx: &mut SceneContext) -> Result<(), SceneError> {
    let scene = cx.stage.scene();
    let container = scene.create(NodeKind::Container);
    let circle = |color: &str| {
        let graphics = Graphics::new();
        graphics.circle(64.0, 64.0, 64.0).fill(color);
        graphics
    };
    add_child(&mut cx.stage, container, circle("red"))?;
    let yellow = add_child(&mut cx.stage, container, circle("yellow"))?;
    let overlay: Vec<Filter> = blend_filter(BlendMode::Overlay).into_iter().collect();
    set_filters(cx.stage.scene(), yellow, overlay)?;
    let options = GenerateTextureOptions::new(Rectangle::new(0.0, 0.0, 128.0, 128.0));
    let texture = cx
        .stage
        .app
        .context()
        .generate_texture(container, &options)?;
    cx.stage.add(Sprite::new(texture))?;
    Ok(())
}

async fn skipped_parent_filter(cx: &mut SceneContext) -> Result<(), SceneError> {
    let backdrop = Graphics::new();
    for (x, y, color) in [
        (0.0, 0.0, 0xff0000),
        (64.0, 0.0, 0x00ff00),
        (0.0, 64.0, 0x0000ff),
        (64.0, 64.0, 0xffff00),
    ] {
        backdrop.rect(x, y, 64.0, 64.0).fill(color);
    }
    cx.stage.add(backdrop)?;
    let parent = cx.stage.add(NodeKind::Container)?;
    let graphics = Graphics::new();
    graphics.rect(25.0, 35.0, 40.0, 40.0).fill(0xffffff);
    let child = add_child(&mut cx.stage, parent, graphics)?;
    let scene = cx.stage.scene();
    scene.set_position(parent, [30.0, 20.0])?;
    scene.set_blend(child, BlendMode::Difference)?;
    let filter = Filter {
        enabled: false,
        ..AlphaFilter::new(1.0).filter()
    };
    set_filters(scene, parent, [filter])
}

async fn groups(cx: &mut SceneContext) -> Result<(), SceneError> {
    const COLUMNS: usize = 3;
    const SPACING: f32 = 5.0;
    let texture: Texture = cx.stage.load("bunny.png").await?;
    let size = cx.stage.scene().textures.size(texture.source());
    let size = size.unwrap_or_default();
    let modes = [BlendMode::Overlay, BlendMode::Screen, BlendMode::Exclusion];
    for index in 0..9 {
        let (column, row) = (index % COLUMNS, index / COLUMNS);
        let place = |position: usize, size: f32| {
            let count = COLUMNS as f32;
            let start = (128.0 - size * count - SPACING * (count - 1.0)) * 0.5;
            start + position as f32 * (size + SPACING)
        };
        let container = cx.stage.add(NodeKind::Container)?;
        let scene = cx.stage.scene();
        scene.set_position(container, [place(column, size.x), place(row, size.y)])?;
        scene.set_render_group(container, index % 2 == 0)?;

        add_background(&mut cx.stage, container, size, [255; 3])?;
        add_child(&mut cx.stage, container, Sprite::new(texture.clone()))?;
        let graphics = Graphics::new();
        graphics
            .rect(0.0, 0.0, size.x, size.y)
            .fill(0xff0000 >> row);
        let glow = add_child(&mut cx.stage, container, graphics)?;
        cx.stage.scene().set_blend(glow, modes[index % 3])?;
    }
    Ok(())
}

async fn cached(cx: &mut SceneContext) -> Result<(), SceneError> {
    let texture: Texture = cx.stage.load("bunny.png").await?;
    let container = cx.stage.add(NodeKind::Container)?;
    cx.stage.scene().set_position(container, [64.0, 64.0])?;
    let white = cx.stage.white()?;
    let background = add_child(&mut cx.stage, container, centered(white))?;
    let scene = cx.stage.scene();
    scene.set_width(background, 60.0)?;
    scene.set_height(background, 60.0)?;
    scene.set_tint(background, [0x44; 3])?;
    add_child(&mut cx.stage, container, centered(texture))?;
    for (x, y, color, mode) in [
        (-6.0, -6.0, 0xff0000, BlendMode::Overlay),
        (6.0, -6.0, 0x00ff00, BlendMode::Multiply),
        (0.0, 6.0, 0x0000ff, BlendMode::Screen),
    ] {
        let graphics = Graphics::new();
        graphics.circle(x, y, 12.0).fill(color);
        let circle = add_child(&mut cx.stage, container, graphics)?;
        cx.stage.scene().set_blend(circle, mode)?;
    }
    let cache = Some(CacheOptions::default());
    Ok(cx.stage.scene().set_cache(container, cache)?)
}

async fn nested(cx: &mut SceneContext) -> Result<(), SceneError> {
    let texture: Texture = cx.stage.load("bunny.png").await?;
    let first = cx.stage.add(NodeKind::Container)?;
    add_background(&mut cx.stage, first, Point::new(64.0, 64.0), [255, 0, 0])?;
    let second = add_child(&mut cx.stage, first, NodeKind::Container)?;
    cx.stage.scene().set_position(second, [10.0, 10.0])?;
    add_background(&mut cx.stage, second, Point::new(42.0, 42.0), [0, 255, 0])?;
    let third = add_child(&mut cx.stage, second, NodeKind::Container)?;
    let bunny = add_child(&mut cx.stage, third, Sprite::new(texture))?;
    cx.stage.scene().set_position(bunny, [8.0, 3.0])?;
    for (start, color, mode) in [
        (0.0, 0xff0000, BlendMode::Overlay),
        (21.0, 0x0000ff, BlendMode::Add),
    ] {
        let graphics = Graphics::new();
        graphics.rect(start, start, 21.0, 21.0).fill(color);
        let overlay = add_child(&mut cx.stage, third, graphics)?;
        cx.stage.scene().set_blend(overlay, mode)?;
    }
    let scene = cx.stage.scene();
    scene.set_cache(third, Some(CacheOptions::default()))?;
    scene.set_cache(first, Some(CacheOptions::default()))?;
    Ok(scene.set_blend(first, BlendMode::Exclusion)?)
}

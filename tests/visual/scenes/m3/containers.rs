// Ported from PixiJS v8.24.0 tests/visual/scenes/container/*.scene.ts
// (MIT, see THIRD_PARTY_NOTICES.md).

use rpixi_core::graphics::Graphics;
use rpixi_core::interface::{
    CacheOptions, Effects, Filter, Mask, NodeId, NodeKind, ScaleMode, Texture, TextureDescriptor,
};
use rpixi_core::scene::{RenderLayer, Sprite};
use rpixi_render::filter::{AlphaFilter, ColorMatrixFilter, NoiseFilter};

use super::filters::hue;
use super::set_filters;
use crate::engine::SceneError;
use crate::rpixi::RpixiStage;
use crate::scene::{Scene, SceneContext};

pub const CACHE_SCALE_MODE: Scene = Scene::new("cache-as-texture-scale-mode", |cx| {
    Box::pin(cache_scale_mode(cx))
});
pub const FILTER_LAYER: Scene = Scene::new("render-filter-layer", |cx| Box::pin(filter_layer(cx)));
pub const NESTED: Scene = Scene::new("nested-container", |cx| {
    Box::pin(async { nested(&mut cx.stage) })
});
pub const SKIP_FILTER: Scene = Scene::new("skip-filter", |cx| Box::pin(skip_filter(cx)));

async fn cache_scale_mode(cx: &mut SceneContext) -> Result<(), SceneError> {
    let texture: Texture = cx.stage.load("bunny.png").await?;
    for (x, scale_mode) in [(0.0, ScaleMode::Linear), (60.0, ScaleMode::Nearest)] {
        let group = cx.stage.add(NodeKind::Container)?;
        let scene = cx.stage.scene();
        let bunny = scene.create(Sprite::new(texture.clone()));
        scene.add_child(group, bunny)?;
        scene.set_position(group, [x, 0.0])?;
        scene.set_scale(group, [2.0, 2.0])?;
        let options = CacheOptions {
            scale_mode,
            ..CacheOptions::default()
        };
        scene.set_cache(group, Some(options))?;
    }
    Ok(())
}

async fn filter_layer(cx: &mut SceneContext) -> Result<(), SceneError> {
    let square = |side, color: &str| {
        let graphics = Graphics::new();
        graphics.rect(0.0, 0.0, side, side).fill(color);
        graphics
    };
    let front = cx.stage.add(square(50.0, "white"))?;
    cx.stage.add(square(100.0, "red"))?;
    let filter = ColorMatrixFilter::new();
    filter.tint([255, 255, 0], false);
    set_filters(cx.stage.scene(), front, [filter.filter()])?;
    let layer = cx.stage.add(RenderLayer::new())?;
    Ok(cx.stage.scene().attach_to_layer(layer, front)?)
}

async fn skip_filter(cx: &mut SceneContext) -> Result<(), SceneError> {
    let container = cx.stage.add(NodeKind::Container)?;
    let root = cx.stage.root;
    let scene = cx.stage.scene();
    scene.set_position(container, [32.0, 32.0])?;
    let noise = Filter {
        enabled: false,
        ..NoiseFilter::new(0.5).filter()
    };
    set_filters(scene, container, [noise])?;
    let graphics = Graphics::new();
    graphics.circle(0.0, 0.0, 50.0).fill("yellow");
    let circle = scene.create(graphics);
    scene.add_child(container, circle)?;
    scene.set_position(circle, [32.0, 32.0])?;
    set_filters(scene, circle, [hue(140.0)])?;
    set_filters(scene, root, [])?;
    // The circle, and the only filter that is left.
    cx.stage.expect_draw_calls(2);
    Ok(())
}

/// Returns the first of three red squares that are in each other.
fn add_squares(stage: &mut RpixiStage, texture: &Texture) -> Result<[NodeId; 3], SceneError> {
    let first = stage.add(Sprite::new(texture.clone()))?;
    let scene = stage.scene();
    scene.set_width(first, 16.0)?;
    scene.set_height(first, 16.0)?;
    let mut nodes = [first; 3];
    for index in 1..3 {
        nodes[index] = scene.create(Sprite::new(texture.clone()));
        scene.add_child(nodes[index - 1], nodes[index])?;
        scene.set_position(nodes[index], [1.0, 1.0])?;
    }
    Ok(nodes)
}

fn nested(stage: &mut RpixiStage) -> Result<(), SceneError> {
    let red = [255, 0, 0, 255].repeat(32 * 32);
    let descriptor = TextureDescriptor::new(32, 32);
    let red: Texture = stage.scene().textures.create(descriptor, red)?.into();

    let [scaled, ..] = add_squares(stage, &red)?;
    stage.scene().set_scale(scaled, [32.0, 5.0])?;

    let [transparent, ..] = add_squares(stage, &red)?;
    let scene = stage.scene();
    scene.set_tint(transparent, [255, 0, 0])?;
    scene.set_alpha(transparent, 0.5)?;

    let [masked, ..] = add_squares(stage, &red)?;
    let scene = stage.scene();
    let circle = Graphics::new();
    circle.circle(0.0, 16.0, 35.0).fill_with_current();
    let circle = scene.create(circle);
    scene.set_tint(masked, [0, 255, 0])?;
    scene.set_position(masked, [0.0, 16.0])?;
    let set_mask = |scene: &mut rpixi_core::scene::Scene, node, mask| {
        let effects = Effects {
            mask: Some(Mask::new(mask)),
            ..Effects::default()
        };
        scene.set_effects(node, effects)
    };
    set_mask(scene, masked, circle)?;

    let [masked, ..] = add_squares(stage, &red)?;
    let scene = stage.scene();
    let sprite = scene.create(Sprite::new(red.clone()));
    scene.set_position(masked, [32.0, 32.0])?;
    scene.set_position(sprite, [32.0, 32.0])?;
    scene.set_width(sprite, 32.0)?;
    scene.set_height(sprite, 32.0)?;
    set_mask(scene, masked, sprite)?;

    let [turned, ..] = add_squares(stage, &red)?;
    let scene = stage.scene();
    scene.set_position(turned, [64.0, 64.0])?;
    scene.set_pivot(turned, [2.0, 2.0])?;
    scene.set_angle(turned, 45.0)?;

    let squares = add_squares(stage, &red)?;
    let scene = stage.scene();
    scene.set_tint(squares[0], [0, 0, 255])?;
    scene.set_position(squares[0], [64.0, 140.0])?;
    for square in squares {
        scene.set_pivot(square, [2.0, 2.0])?;
        scene.set_angle(square, 45.0)?;
    }

    let [filtered, ..] = add_squares(stage, &red)?;
    let scene = stage.scene();
    scene.set_position(filtered, [30.0, 40.0])?;
    scene.set_scale(filtered, [20.0, 20.0])?;
    scene.set_tint(filtered, [0, 255, 255])?;
    set_filters(scene, filtered, [AlphaFilter::new(0.5).filter()])
}

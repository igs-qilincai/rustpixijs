// Ported from PixiJS v8.24.0 tests/visual/scenes/mask/alpha-mask-cache-as-texture.scene.ts and
// stencil-nested-render-group.scene.ts (MIT, see THIRD_PARTY_NOTICES.md).

use rpixi_core::graphics::Graphics;
use rpixi_core::interface::{CacheOptions, Mask, NodeKind, Texture};
use rpixi_core::math::Point;
use rpixi_core::scene::Sprite;
use rpixi_render::filter::AlphaFilter;

use super::set_filters;
use crate::engine::SceneError;
use crate::scene::{Scene, SceneContext};

pub const CACHED: Scene = Scene::new("alpha-mask-cache-as-texture", |cx| Box::pin(cached(cx)));
pub const RENDER_GROUP: Scene = Scene::new("stencil-nested-render-group", |cx| {
    Box::pin(render_group(cx))
});

async fn cached(cx: &mut SceneContext) -> Result<(), SceneError> {
    let texture: Texture = cx.stage.load("bunny.png").await?;
    let container = cx.stage.add(NodeKind::Container)?;
    let scene = cx.stage.scene();
    let mut add_bunny = |rotation| {
        let mut sprite = Sprite::new(texture.clone());
        sprite.set_anchor(Point::new(0.5, 0.5));
        let bunny = scene.create(sprite);
        scene.add_child(container, bunny)?;
        scene.set_position(bunny, [64.0, 64.0])?;
        scene.set_rotation(bunny, rotation)?;
        scene.set_scale(bunny, [4.0, 4.0])?;
        Ok::<_, SceneError>(bunny)
    };
    let bunny = add_bunny(0.0)?;
    let mask = add_bunny(std::f32::consts::FRAC_PI_2)?;
    scene.set_cache(container, Some(CacheOptions::default()))?;
    // After the cache was enabled, like upstream.
    Ok(scene.set_mask(bunny, Some(Mask::new(mask)))?)
}

async fn render_group(cx: &mut SceneContext) -> Result<(), SceneError> {
    const PADDING: f32 = 20.0;
    const SIDE: f32 = 128.0 - PADDING;
    let square = Graphics::new();
    square.rect(0.0, 0.0, SIDE, SIDE).fill("yellow");
    let square = cx.stage.add(square)?;
    let scene = cx.stage.scene();
    scene.set_position(square, [PADDING / 2.0, PADDING / 2.0])?;
    let circle = Graphics::new();
    circle.circle(SIDE / 2.0, SIDE / 2.0, 50.0).fill("red");
    let circle = scene.create(circle);
    scene.set_alpha(circle, 0.5)?;
    scene.add_child(square, circle)?;
    set_filters(scene, square, [AlphaFilter::new(1.0).filter()])?;
    scene.set_mask(square, Some(Mask::new(circle)))?;
    Ok(scene.set_render_group(square, true)?)
}

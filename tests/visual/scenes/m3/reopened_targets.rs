// Ported from PixiJS v8.24.0 tests/visual/scenes/textures/msaa-reopen-filter.scene.ts and
// msaa-reopen-stencil-filter.scene.ts (MIT, see THIRD_PARTY_NOTICES.md).

use rpixi_core::graphics::Graphics;
use rpixi_core::interface::{
    Effects, Mask, NodeId, NodeKind, RenderOptions, RenderTarget, TextureDescriptor,
};
use rpixi_core::scene::Sprite;
use rpixi_render::filter::{AlphaFilter, BlurFilter};

use super::set_filters;
use crate::engine::{SceneError, Setup};
use crate::rpixi::{RpixiStage, background};
use crate::scene::{Scene, SceneContext};

pub const FILTER: Scene = Scene::new("msaa-reopen-filter", |cx| Box::pin(filter(cx)));
pub const STENCIL_FILTER: Scene = Scene::new("msaa-reopen-stencil-filter", |cx| {
    Box::pin(stencil_filter(cx))
});

fn add(
    stage: &mut RpixiStage,
    parent: NodeId,
    draw: impl FnOnce(&Graphics),
) -> Result<NodeId, SceneError> {
    let graphics = Graphics::new();
    draw(&graphics);
    let scene = stage.scene();
    let node = scene.create(graphics);
    scene.add_child(parent, node)?;
    Ok(node)
}

/// Draws the content into an antialiased texture, and shows that.
fn show(stage: &mut RpixiStage, content: NodeId) -> Result<(), SceneError> {
    let descriptor = TextureDescriptor {
        antialias: true,
        ..TextureDescriptor::new(128, 128)
    };
    let target = stage.scene().textures.create_target(descriptor)?;
    let options = RenderOptions {
        target: RenderTarget::texture(target),
        clear: Some(background(&Setup::DEFAULT)),
        transform: None,
    };
    stage.app.context().render(content, &options)?;
    stage.add(Sprite::new(target))?;
    Ok(())
}

async fn filter(cx: &mut SceneContext) -> Result<(), SceneError> {
    let stage = &mut cx.stage;
    let content = stage.scene().create(NodeKind::Container);
    add(stage, content, |graphics| {
        graphics.star(64.0, 64.0, 6, 60.0, 30.0, 0.0).fill("orange");
    })?;
    let blurred = add(stage, content, |graphics| {
        graphics.circle(64.0, 64.0, 28.0).fill("purple");
    })?;
    set_filters(stage.scene(), blurred, [BlurFilter::new(4.0).filter()])?;
    add(stage, content, |graphics| {
        graphics.rect(20.0, 90.0, 88.0, 12.0).fill("teal");
    })?;
    show(stage, content)
}

async fn stencil_filter(cx: &mut SceneContext) -> Result<(), SceneError> {
    let stage = &mut cx.stage;
    let scene = stage.scene();
    let root = scene.create(NodeKind::Container);
    let masked = scene.create(NodeKind::Container);
    scene.add_child(root, masked)?;
    add(stage, masked, |graphics| {
        graphics.rect(0.0, 0.0, 128.0, 128.0).fill("yellow");
    })?;
    let filtered = add(stage, masked, |graphics| {
        graphics.rect(20.0, 20.0, 88.0, 40.0).fill("red");
    })?;
    set_filters(stage.scene(), filtered, [AlphaFilter::new(0.8).filter()])?;
    add(stage, masked, |graphics| {
        graphics.rect(0.0, 70.0, 128.0, 30.0).fill("blue");
    })?;
    let mask = add(stage, root, |graphics| {
        graphics.star(64.0, 64.0, 5, 60.0, 30.0, 0.0).fill("white");
    })?;
    let effects = Effects {
        mask: Some(Mask::new(mask)),
        ..Effects::default()
    };
    stage.scene().set_effects(masked, effects)?;
    show(stage, root)
}

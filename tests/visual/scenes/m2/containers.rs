// Ported from PixiJS v8.24.0 tests/visual/scenes/container (MIT, see THIRD_PARTY_NOTICES.md).

use rpixi_core::graphics::{BatchMode, Graphics, GraphicsContext};
use rpixi_core::interface::{NodeId, NodeKind, StrokeStyle};
use rpixi_core::scene::RenderLayer;

use super::graphics;
use crate::engine::{SceneError, Setup};
use crate::rpixi::RpixiStage;
use crate::scene::{Scene, SceneContext};

pub const ALPHA_TINT: Scene = Scene::new("alpha-tint", |cx| Box::pin(async { alpha_tint(cx) }));
pub const ORIGIN: Scene = Scene::new("container-origin", |cx| Box::pin(async { origin(cx) }))
    .setup(Setup::sized(256, 256));
pub const RENDER_GROUP_TINT: Scene = Scene::new("render-group-tint", |cx| {
    Box::pin(async { render_group_tint(cx) })
});
pub const RENDER_GROUP: Scene =
    Scene::new("render-group", |cx| Box::pin(async { render_group(cx) }));
pub const RENDER_LAYER: Scene =
    Scene::new("render-layer", |cx| Box::pin(async { render_layer(cx) }));

/// Everything that lies in a square of 50 units fills the picture.
const SCALE: f32 = 128.0 / 50.0;

fn square(color: &str) -> GraphicsContext {
    let context = GraphicsContext::new();
    context.rect(0.0, 0.0, 20.0, 20.0).fill(color);
    context
}

fn container(
    stage: &mut RpixiStage,
    parent: NodeId,
    is_render_group: bool,
) -> Result<NodeId, SceneError> {
    let scene = stage.scene();
    let node = scene.create(NodeKind::Container);
    scene.set_render_group(node, is_render_group)?;
    scene.add_child(parent, node)?;
    Ok(node)
}

fn add_to(
    stage: &mut RpixiStage,
    parent: NodeId,
    kind: impl Into<NodeKind>,
) -> Result<NodeId, SceneError> {
    let scene = stage.scene();
    let node = scene.create(kind);
    scene.add_child(parent, node)?;
    Ok(node)
}

fn alpha_tint(cx: &mut SceneContext) -> Result<(), SceneError> {
    let root = cx.stage.root;
    let stage = &mut cx.stage;
    let context = square("black");
    context.set_batch_mode(BatchMode::NoBatch);
    let show = || Graphics::from_context(context.clone());

    let alone = add_to(stage, root, show())?;
    stage.scene().set_alpha(alone, 0.25)?;

    let group = container(stage, root, true)?;
    stage.scene().set_position(group, [30.0, 0.0])?;
    stage.scene().set_alpha(group, 0.25)?;
    add_to(stage, group, show())?;

    let group = container(stage, root, true)?;
    stage.scene().set_position(group, [0.0, 30.0])?;
    stage.scene().set_alpha(group, 0.5)?;
    let inner = add_to(stage, group, show())?;
    stage.scene().set_alpha(inner, 0.5)?;

    let group = container(stage, root, true)?;
    stage.scene().set_position(group, [30.0, 30.0])?;
    stage.scene().set_alpha(group, 0.5)?;
    let inner = container(stage, group, true)?;
    stage.scene().set_alpha(inner, 0.5)?;
    add_to(stage, inner, show())?;

    stage.scene().set_scale(root, [SCALE, SCALE])?;
    Ok(())
}

fn origin(cx: &mut SceneContext) -> Result<(), SceneError> {
    let root = cx.stage.root;
    let stage = &mut cx.stage;
    let container_node = container(stage, root, false)?;
    let [width, height] = [75.0, 50.0];
    let rect = graphics(|g| {
        g.rect(0.0, 0.0, width, height)
            .fill(0x3498db)
            .stroke(StrokeStyle::new(4.0, "black"));
    });
    let copy = Graphics::from_context(rect.context().deep_clone());
    add_to(stage, container_node, rect)?;
    let cross = graphics(|g| {
        g.move_to(-10.0, 0.0)
            .line_to(10.0, 0.0)
            .move_to(0.0, -10.0)
            .line_to(0.0, 10.0)
            .stroke(StrokeStyle::new(4.0, 0xff0000));
    });
    let cross = add_to(stage, container_node, cross)?;
    let marker = graphics(|g| {
        g.circle(0.0, 0.0, 8.0)
            .fill("red")
            .circle(0.0, 0.0, 3.0)
            .fill(0xffffff);
    });
    let marker = add_to(stage, root, marker)?;

    let scene = stage.scene();
    let center = [width / 2.0, height / 2.0];
    scene.set_position(marker, [100.0, 100.0])?;
    scene.set_position(container_node, [100.0, 100.0])?;
    scene.set_origin(container_node, center)?;
    scene.set_position(cross, center)?;
    scene.set_scale(container_node, [2.0, 2.0])?;

    let without_origin = scene.create(NodeKind::Container);
    scene.set_position(without_origin, [100.0, 100.0])?;
    scene.set_scale(without_origin, [2.0, 2.0])?;
    scene.set_tint(without_origin, [255, 0, 0])?;
    scene.add_child_at(root, without_origin, 0)?;
    add_to(stage, without_origin, copy)?;
    Ok(())
}

fn render_group_tint(cx: &mut SceneContext) -> Result<(), SceneError> {
    let root = cx.stage.root;
    let stage = &mut cx.stage;
    let context = square("white");
    let show = || Graphics::from_context(context.clone());

    let green = container(stage, root, false)?;
    add_to(stage, green, show())?;
    stage.scene().set_tint(green, [0, 128, 0])?;

    let red = container(stage, root, true)?;
    add_to(stage, red, show())?;
    stage.scene().set_position(red, [30.0, 0.0])?;
    stage.scene().set_tint(red, [255, 0, 0])?;

    let blue = container(stage, root, true)?;
    let inner_group = container(stage, blue, true)?;
    add_to(stage, inner_group, show())?;
    let inner = container(stage, blue, false)?;
    add_to(stage, inner, show())?;
    stage.scene().set_position(inner, [30.0, 0.0])?;
    stage.scene().set_position(blue, [0.0, 30.0])?;
    stage.scene().set_tint(blue, [0, 0, 255])?;

    stage.scene().set_scale(root, [SCALE, SCALE])?;
    Ok(())
}

fn render_group(cx: &mut SceneContext) -> Result<(), SceneError> {
    let root = cx.stage.root;
    let stage = &mut cx.stage;
    let square = |color: &str| {
        graphics(|g| {
            g.rect(0.0, 0.0, 30.0, 30.0).fill(color);
        })
    };
    let red = add_to(stage, root, square("red"))?;
    stage.scene().set_height(red, 128.0)?;
    let parent = container(stage, root, false)?;
    stage.scene().set_position(parent, [30.0, 0.0])?;
    let blue = add_to(stage, parent, square("blue"))?;
    stage.scene().set_position(blue, [30.0, 0.0])?;
    stage.scene().set_height(blue, 128.0)?;

    // They become groups after they got their children.
    stage.scene().set_render_group(parent, true)?;
    stage.scene().set_render_group(red, true)?;
    stage.scene().set_position(root, [30.0, 0.0])?;
    Ok(())
}

fn render_layer(cx: &mut SceneContext) -> Result<(), SceneError> {
    let square = |size: f32, color: &str| {
        graphics(|g| {
            g.rect(0.0, 0.0, size, size).fill(color);
        })
    };
    let front = cx.stage.add(square(50.0, "blue"))?;
    cx.stage.add(square(100.0, "red"))?;
    let layer = cx.stage.scene().create(RenderLayer::new());
    cx.stage.scene().attach_to_layer(layer, front)?;
    let root = cx.stage.root;
    cx.stage.scene().add_child(root, layer)?;
    Ok(())
}

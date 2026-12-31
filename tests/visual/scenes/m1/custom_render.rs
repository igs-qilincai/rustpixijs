// Ported from PixiJS v8.24.0 tests/visual/scenes/container/custom-render.scene.ts (MIT, see THIRD_PARTY_NOTICES.md).

use rpixi_core::bounds::Bounds;
use rpixi_core::color::Color;
use rpixi_core::interface::{
    BlendMode, Custom, ElementKey, EmitContext, Payload, PipeId, RenderError, Structure, Texture,
    UpdateContext, ValidateContext, View,
};
use rpixi_core::math::Point;
use rpixi_core::scene::Sprite;
use rpixi_render::registry::{Clear, CustomItem, CustomPipe, DrawPass, PipeContext, TargetInfo};

use crate::engine::SceneError;
use crate::scene::{Scene, SceneContext};

pub const SCENE: Scene = Scene::new("custom-render", |cx| Box::pin(build(cx)));

const CLEAR: PipeId = PipeId("clear");

/// Fills the whole target when its turn comes. Upstream does that with a `RenderContainer`, whose callback can call the
/// renderer. Here, a view leaves an instruction for a pipe.
struct ClearView {
    color: Payload,
}

impl View for ClearView {
    fn bounds(&self) -> Bounds {
        Bounds::default()
    }

    fn validate(&mut self, _: &mut ValidateContext<'_>) -> Structure {
        Structure::Unchanged
    }

    fn emit(&self, ctx: &mut EmitContext<'_>) {
        ctx.custom(ElementKey(0), CLEAR, BlendMode::Inherit, self.color.clone());
    }

    fn update(&self, _: &mut UpdateContext<'_>) {}
}

struct ClearPipe;

impl CustomPipe for ClearPipe {
    fn clears(&self, _: &Custom) -> bool {
        true
    }

    fn prepare(
        &mut self,
        _: &mut PipeContext<'_>,
        _: &CustomItem<'_>,
        _: &TargetInfo,
    ) -> Result<(), RenderError> {
        Ok(())
    }

    fn draw(
        &mut self,
        ctx: &mut PipeContext<'_>,
        pass: &mut DrawPass<'_>,
        item: &CustomItem<'_>,
        _: &TargetInfo,
    ) -> Result<(), RenderError> {
        let color = item.custom.payload.get::<Color>();
        let color = color.map_or([0.0; 4], Color::to_array);
        pass.clear(ctx, &Clear::all(color))
    }

    fn reset(&mut self) {}
}

async fn build(cx: &mut SceneContext) -> Result<(), SceneError> {
    let renderer = cx.stage.app.context().app.wgpu();
    let renderer = renderer.ok_or_else(|| SceneError::Engine("no renderer".to_owned()))?;
    renderer.extensions().add_pipe(CLEAR, ClearPipe);
    let green = Color::new("green").map_err(|error| SceneError::Engine(error.to_string()))?;
    let container = cx.stage.scene().create_view(ClearView {
        color: Payload::new(green),
    });

    let bunny_texture: Texture = cx.stage.load("bunny.png").await?;
    let mut bunny = Sprite::new(bunny_texture);
    bunny.set_anchor(Point::new(0.5, 0.5));

    let root = cx.stage.root;
    cx.stage.scene().add_child(root, container)?;
    let bunny = cx.stage.add(bunny)?;
    cx.stage.scene().set_position(bunny, [64.0, 64.0])?;
    Ok(())
}

// Ported from PixiJS v8.24.0 tests/visual/scenes/graphics/svg/graphics-svg-export-roundtrip.scene.ts
// (MIT, see THIRD_PARTY_NOTICES.md).

use rpixi_core::graphics::Graphics;
use rpixi_core::interface::StrokeStyle;
use rpixi_core::math::Point;

use crate::engine::SceneError;
use crate::scene::{Scene, SceneContext};

pub const ROUND_TRIP: Scene = Scene::new("graphics-svg-export-roundtrip", |cx| {
    Box::pin(round_trip(cx))
});

async fn round_trip(cx: &mut SceneContext) -> Result<(), SceneError> {
    let drawing = Graphics::new();
    drawing.rect(0.0, 0.0, 60.0, 40.0).fill(0xde3249);
    drawing
        .round_rect(5.0, 50.0, 50.0, 30.0, 8.0)
        .fill(0x650a5a)
        .stroke(StrokeStyle::new(2.0, 0xfeeb77));
    drawing.circle(30.0, 110.0, 20.0).fill(0x4fc3f7);
    drawing.ellipse(30.0, 155.0, 25.0, 12.0).fill(0x66bb6a);
    drawing
        .poly([10.0, 185.0, 30.0, 175.0, 50.0, 185.0], true)
        .fill(0xff9800);
    drawing
        .move_to(5.0, 200.0)
        .bezier_curve_to(15.0, 190.0, 45.0, 210.0, 55.0, 200.0, None)
        .stroke(StrokeStyle::new(2.0, 0x7e57c2));
    drawing
        .rect(5.0, 220.0, 50.0, 40.0)
        .fill(0xef5350)
        .circle(30.0, 240.0, 10.0)
        .cut();
    let copy = Graphics::new();
    drawing
        .to_svg()
        .and_then(|svg| copy.svg(&svg))
        .map_err(|error| SceneError::Engine(error.to_string()))?;
    let stage = &mut cx.stage;
    for (item, x) in [(drawing, 2.0), (copy, 66.0)] {
        let id = stage.add(item)?;
        stage.scene().set_scale(id, Point::splat(0.45))?;
        stage.scene().set_position(id, (x, 2.0))?;
    }
    Ok(())
}

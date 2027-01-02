// Ported from PixiJS v8.24.0 examples/mesh_mouse-trail.ts (MIT, see THIRD_PARTY_NOTICES.md).
use std::cell::Cell;
use std::rc::Rc;

use rpixi::app::Context;
use rpixi::events::EventType;
use rpixi_core::interface::{BlendMode, EventMode, HitArea, Texture};
use rpixi_core::math::Point;
use rpixi_core::objects::MeshRope;

use crate::demo::{Demo, DemoApp, DemoResult, Setup};

pub const DEMO: Demo = Demo::new("mesh_mouse-trail", start).with_setup(Setup {
    background: "#1099bb",
    ..Setup::DEFAULT
});

const HISTORY: usize = 20;
const VERTICES: usize = 100;

// The demo credits Smooth.js. Evaluate the uniform Catmull-Rom polynomial directly,
// repeating each end point when the tangent would reach outside the history.
fn spline(history: &[Point; HISTORY], t: f64) -> Point {
    let i = t.floor() as usize;
    let u = t - i as f64;
    let sample = |index: usize| history[index.min(HISTORY - 1)];
    let points = [
        sample(i.saturating_sub(1)),
        sample(i),
        sample(i + 1),
        sample(i + 2),
    ];
    let interpolate = |values: [f32; 4]| {
        let [a, b, c, d] = values.map(f64::from);
        let quadratic = 2. * a - 5. * b + 4. * c - d;
        let cubic = 3. * (b - c) + d - a;
        (b + u * 0.5 * (c - a + u * (quadratic + u * cubic))) as f32
    };
    Point::new(
        interpolate(points.map(|p| p.x)),
        interpolate(points.map(|p| p.y)),
    )
}

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    let image = cx.app.assets.load("https://pixijs.com/assets/trail.png");
    let app = demo.clone();
    demo.wait_for(cx, image, move |cx, image: Texture| {
        let stage = app.stage();
        let rope = MeshRope::new(image, &cx.scene.textures, vec![Point::ZERO; VERTICES])?;
        let node = cx.scene.create_view(rope);
        cx.scene.set_blend(node, BlendMode::Add)?;
        cx.scene.add_child(stage, node)?;

        let position = Rc::new(Cell::new(None));
        let mouse = Rc::clone(&position);
        cx.scene.set_event_mode(stage, EventMode::Static)?;
        cx.scene
            .set_hit_area(stage, Some(HitArea::Rectangle(app.screen())))?;
        app.on_event(cx, stage, EventType::MouseMove, move |_, event| {
            mouse.set(Some(event.global));
            Ok(())
        })?;
        let mut history = [Point::ZERO; HISTORY];
        app.on_tick(cx, move |cx, _| {
            let Some(head) = position.get() else {
                return Ok(());
            };
            history.rotate_right(1);
            history[0] = head;
            let rope = cx.scene.view_mut::<MeshRope>(node).ok_or("missing trail")?;
            for (i, point) in rope.points.iter_mut().enumerate() {
                *point = spline(&history, i as f64 / VERTICES as f64 * HISTORY as f64);
            }
            Ok(())
        });
        Ok(())
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn samples_interpolate_the_path_and_use_the_end_tangents() {
        let history = std::array::from_fn(|i| Point::new(i as f32, i as f32 * 2.));
        for (i, point) in history.iter().enumerate() {
            assert_eq!(spline(&history, i as f64), *point);
        }
        assert_eq!(spline(&history, 6.5), Point::new(6.5, 13.));
        assert_eq!(spline(&history, 0.5), Point::new(0.4375, 0.875));
        assert_eq!(spline(&history, 19.5), Point::new(19.0625, 38.125));
    }
}

// Ported from PixiJS v8.24.0 examples/mesh_rope_textured.ts (MIT, see THIRD_PARTY_NOTICES.md).
use rpixi::app::Context;
use rpixi_core::interface::{NodeKind, Texture};
use rpixi_core::math::Point;
use rpixi_core::objects::MeshRope;

use crate::demo::{Demo, DemoApp, DemoResult};

pub const DEMO: Demo = Demo::new("mesh_rope_textured", start);

pub(super) const SNAKE: &str = "https://pixijs.com/assets/snake.png";
const SPACING: f64 = 918. / 20.;

pub(super) fn line(count: usize, spacing: f64) -> Vec<Point> {
    (0..count)
        .map(|i| Point::new((i as f64 * spacing) as f32, 0.))
        .collect()
}

pub(super) fn wave(points: &mut [Point], spacing: f64, phase: f64) {
    for (i, point) in points.iter_mut().enumerate() {
        let i = i as f64;
        point.x = (i * spacing + (i * 0.3 + phase).cos() * 20.) as f32;
        point.y = ((i * 0.5 + phase).sin() * 30.) as f32;
    }
}

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    let snake = cx.app.assets.load(SNAKE);
    let app = demo.clone();
    demo.wait_for(cx, snake, move |cx, snake: Texture| {
        let group = cx.scene.create(NodeKind::Container);
        cx.scene.set_position(group, [400., 300.])?;
        cx.scene.set_scale(group, Point::splat(800. / 1100.))?;
        cx.scene.add_child(app.stage(), group)?;
        let rope = MeshRope::new(snake, &cx.scene.textures, line(20, SPACING))?;
        let node = cx.scene.create_view(rope);
        cx.scene.set_position(node, [-459., 0.])?;
        cx.scene.add_child(group, node)?;

        let mut phase = 0.;
        app.on_tick(cx, move |cx, _| {
            phase += 0.1;
            let rope = cx.scene.view_mut::<MeshRope>(node).ok_or("missing rope")?;
            wave(&mut rope.points, SPACING, phase);
            Ok(())
        });
        Ok(())
    });
    Ok(())
}

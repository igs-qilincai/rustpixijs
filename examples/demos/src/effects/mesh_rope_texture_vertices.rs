// Ported from PixiJS v8.24.0 examples/mesh_rope_texture_vertices.ts (MIT, see THIRD_PARTY_NOTICES.md).
use rpixi::app::Context;
use rpixi_core::graphics::Graphics;
use rpixi_core::interface::{StrokeStyle, Texture};
use rpixi_core::objects::MeshRope;

use super::mesh_rope_textured::{SNAKE, line, wave};
use crate::demo::{Demo, DemoApp, DemoResult};

pub const DEMO: Demo = Demo::new("mesh_rope_texture_vertices", start);
const SPACING: f64 = 45.;

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    let snake = cx.app.assets.load(SNAKE);
    let app = demo.clone();
    demo.wait_for(cx, snake, move |cx, snake: Texture| {
        let rope = MeshRope::new(snake, &cx.scene.textures, line(25, SPACING))?;
        let node = cx.scene.create_view(rope);
        let overlay = Graphics::new();
        let markers = overlay.context().clone();
        for child in [node, cx.scene.create(overlay)] {
            cx.scene.set_position(child, [-40., 300.])?;
            cx.scene.add_child(app.stage(), child)?;
        }

        let stroke = StrokeStyle::new(2., 0xffc2c2);
        let mut phase = 0.;
        app.on_tick(cx, move |cx, _| {
            phase += 0.1;
            let rope = cx.scene.view_mut::<MeshRope>(node).ok_or("missing rope")?;
            wave(&mut rope.points, SPACING, phase);
            let points = &rope.points;
            markers.clear().move_to(points[0].x, points[0].y);
            for point in &points[1..] {
                markers.line_to(point.x, point.y).stroke(&stroke);
            }
            for point in &points[1..] {
                markers
                    .circle(point.x, point.y, 10.)
                    .fill(0xff0022)
                    .stroke(&stroke);
            }
            Ok(())
        });
        Ok(())
    });
    Ok(())
}

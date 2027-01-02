// Ported from PixiJS v8.24.0 examples/mesh_perspective_3d.ts (MIT, see THIRD_PARTY_NOTICES.md).
use std::cell::Cell;
use std::rc::Rc;

use rpixi::app::Context;
use rpixi::events::EventType;
use rpixi_core::interface::{EventMode, HitArea, Texture};
use rpixi_core::math::Point;
use rpixi_core::objects::PerspectiveMesh;

use crate::demo::{Demo, DemoApp, DemoResult, Setup};

pub const DEMO: Demo = Demo::new("mesh_perspective_3d", start).with_setup(Setup {
    background: "#1099bb",
    ..Setup::DEFAULT
});

/// Rotate around Y, then X, about the center of the texture. Angles are in degrees.
pub(super) fn projected(size: Point, [pitch, yaw]: [f64; 2], distance: f64) -> [Point; 4] {
    let (sx, cx) = pitch.to_radians().sin_cos();
    let (sy, cy) = yaw.to_radians().sin_cos();
    let (half_w, half_h) = (f64::from(size.x) / 2., f64::from(size.y) / 2.);
    [
        (-half_w, -half_h),
        (half_w, -half_h),
        (half_w, half_h),
        (-half_w, half_h),
    ]
    .map(|(x, y)| {
        let z = x * sy;
        let depth = sx * y + cx * z;
        let scale = distance / (distance - depth);
        Point::new(
            (cy * x * scale + half_w) as f32,
            ((cx * y - sx * z) * scale + half_h) as f32,
        )
    })
}

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    let image = cx.app.assets.load("https://pixijs.com/assets/eggHead.png");
    let app = demo.clone();
    demo.wait_for(cx, image, move |cx, image: Texture| {
        let bounds = cx
            .scene
            .textures
            .layout(&image)
            .ok_or("missing texture")?
            .orig;
        let size = Point::new(bounds.width, bounds.height);
        let angles = Rc::new(Cell::new([0.; 2]));
        let corners = projected(size, angles.get(), 300.);
        let mesh = PerspectiveMesh::with_grid(image, corners, [10, 10])?;
        let mesh = cx.scene.create_view(mesh);
        let screen = app.screen();
        let center = [screen.width / 2., screen.height / 2.];
        cx.scene.set_pivot(mesh, [size.x / 2., size.y / 2.])?;
        cx.scene.set_position(mesh, center)?;
        cx.scene.set_scale(mesh, [2.; 2])?;
        cx.scene.add_child(app.stage(), mesh)?;
        let tilt = Rc::clone(&angles);
        app.on_tick(cx, move |cx, _| {
            let mesh = cx
                .scene
                .view_mut::<PerspectiveMesh>(mesh)
                .ok_or("missing plane")?;
            mesh.set_corners(projected(size, tilt.get(), 300.))?;
            Ok(())
        });
        let stage = app.stage();
        cx.scene
            .set_hit_area(stage, Some(HitArea::Rectangle(screen)))?;
        cx.scene.set_event_mode(stage, EventMode::Static)?;
        app.on_event(cx, stage, EventType::PointerMove, move |_, event| {
            angles.set([
                f64::from(center[1] - event.global.y) / 10.,
                f64::from(center[0] - event.global.x) / 10.,
            ]);
            Ok(())
        })?;
        Ok(())
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pivot_stays_centered_and_the_nearer_edge_grows() {
        let size = Point::new(100., 60.);
        let flat = projected(size, [0.; 2], 300.);
        assert_eq!(
            flat,
            [Point::ZERO, Point::new(100., 0.), size, Point::new(0., 60.)]
        );
        let [tl, tr, br, bl] = projected(size, [0., 30.], 300.);
        assert!(bl.y - tl.y < 60.);
        assert!(br.y - tr.y > 60.);
        assert_eq!(tr.x, br.x);
        assert_eq!(tl.x, bl.x);
        assert!((tr.y + br.y - 60.).abs() < 1e-5);
    }
}

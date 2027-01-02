// Recreated from the appearance and behavior of the pixijs-site graphics_fill-pattern-space demo.

use rpixi::app::{Context, UpdatePriority};
use rpixi::assets::UnresolvedAsset;
use rpixi_core::graphics::{Graphics, GraphicsContext};
use rpixi_core::interface::{FillStyle, Paint, Pattern, StrokeStyle, Texture, TextureSpace};
use rpixi_core::math::Matrix;
use std::rc::Rc;

use super::graphics_svg_export::{caption, sono};
use crate::common::{Ease, Repeat, STANDARD_SETUP, Timing, get_asset_url, setup};
use crate::demo::{Demo, DemoApp, DemoResult};

pub const DEMO: Demo = Demo::new("graphics_fill-pattern-space", start).with_setup(STANDARD_SETUP);

pub(super) fn divider(cx: &mut Context<'_>, app: &DemoApp, bottom: f32) -> DemoResult {
    let g = Graphics::new();
    g.move_to(640., 190.)
        .line_to(640., bottom)
        .stroke(StrokeStyle::new(2., FillStyle::new(0x304050, 0.5)));
    let line = cx.scene.create(g);
    cx.scene.add_child(app.stage(), line)?;
    Ok(())
}

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    let shape = UnresolvedAsset::new(get_asset_url("star-pink-fill")).with_alias("star");
    setup(cx, demo, [shape], |cx, app, loaded| {
        let stage = app.stage();
        let tile = loaded.get::<Texture>("star")?;
        divider(cx, app, 520.)?;
        let panels = [GraphicsContext::new(), GraphicsContext::new()];
        for panel in &panels {
            let node = cx.scene.create(Graphics::from(panel.clone()));
            cx.scene.add_child(stage, node)?;
        }
        let columns = [
            (
                355.,
                "global",
                0x8ee6ff,
                "shapes glide over one shared world-space grid",
            ),
            (
                925.,
                "local",
                0x9dffe0,
                "one tile per shape — setTransform() subdivides it",
            ),
        ];
        for (x, which, color, _) in columns {
            caption(
                cx,
                stage,
                [x, 160.],
                &format!("textureSpace: '{which}'"),
                sono(20., 700, color),
            )?;
        }
        for (x, _, _, note) in columns {
            caption(cx, stage, [x, 552.], note, sono(14., 600, 0x9fb6cf))?;
        }
        let mut elapsed = 0.;
        app.on_tick_with(cx, UpdatePriority::HIGH, move |_, tick| {
            elapsed += tick.delta_ms / 1000.;
            draw(&panels[0], tile.clone(), TextureSpace::Global, elapsed);
            draw(&panels[1], tile.clone(), TextureSpace::Local, elapsed);
            Ok(())
        });
        Ok(())
    })
}

fn draw(g: &GraphicsContext, tile: Texture, space: TextureSpace, time: f64) {
    let local = space == TextureSpace::Local;
    let dx = if local { 570. } else { 0. };
    let count = subdivisions(time);
    let transform = if local {
        Matrix::new(1. / count, 0., 0., 1. / count, 0., 0.)
    } else {
        Matrix::new(0.22, 0., 0., 0.22, (26. * time) as f32, (14. * time) as f32)
    };
    let fill = FillStyle {
        paint: Paint::Pattern(Rc::new(Pattern {
            space,
            transform,
            ..Pattern::new(tile)
        })),
        ..Default::default()
    };
    let stroke = StrokeStyle::new(
        3.,
        FillStyle::new(if local { 0x56e6b8 } else { 0x42d3ff }, 0.55),
    );
    let size = if local {
        (1. + 0.1 * (time * 1.5).sin()) as f32
    } else {
        1.
    };
    let x = dx + (243. + 24. * time.cos()) as f32;
    let y = (298. + 16. * time.sin()) as f32;
    let sx = dx + (463. + 24. * (time + 2.1).cos()) as f32;
    let sy = (312. + 16. * (time + 2.1).sin()) as f32;
    let rx = dx + (339. + 20. * (time + 4.2).cos()) as f32;
    let ry = (456. + 12. * (time + 4.2).sin()) as f32;
    g.clear()
        .circle(x, y, 66. * size)
        .fill(fill.clone())
        .stroke(stroke.clone());
    g.star(sx, sy, 5, 82. * size, 41. * size, 0.)
        .fill(fill.clone())
        .stroke(stroke.clone());
    g.round_rect(
        rx - 94. * size,
        ry - 56. * size,
        188. * size,
        112. * size,
        22.,
    )
    .fill(fill)
    .stroke(stroke);
}
fn subdivisions(seconds: f64) -> f32 {
    let cycle = Timing {
        repeat: Repeat::Forever,
        ..Timing::new(5.7)
    };
    let t = cycle.at(seconds).unwrap().time;
    // Both transitions ease back slightly past the one- and three-tile grids.
    // The return starts at 3.7 s after holding three tiles for 1.4 s.
    let leg = t.min(6. - t) - 1.2;
    let progress = Timing::new(1.1).at(leg.max(0.)).unwrap().progress;
    Ease::BackInOut(1.2).value(1., 3., progress) as f32
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn local_grid_has_one_tile_then_three_on_each_axis() {
        assert_eq!(subdivisions(0.5), 1.);
        assert!(subdivisions(1.4) < 1.);
        assert_eq!(subdivisions(1.6), 1.21157);
        assert_eq!(subdivisions(1.75), 2.);
        assert!(subdivisions(2.2) > 3.);
        assert_eq!(subdivisions(2.3), 3.);
        assert_eq!(subdivisions(4.4), subdivisions(1.6));
        assert_eq!(subdivisions(4.8), 1.);
        assert_eq!(subdivisions(2.), 3.);
        assert_eq!(subdivisions(4.), 3.);
        assert_eq!(subdivisions(4.5), 1.);
        assert_eq!(subdivisions(5.7 + 1.75), 2.);
    }
}

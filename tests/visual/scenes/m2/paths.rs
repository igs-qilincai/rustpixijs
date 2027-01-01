// Ported from PixiJS v8.24.0 tests/visual/scenes/graphics (MIT, see THIRD_PARTY_NOTICES.md).

use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, PI};

use rpixi_core::graphics::GraphicsPath;
use rpixi_core::interface::{FillStyle, NodeKind, StrokeStyle};
use rpixi_core::scene::Sprite;

use super::graphics;
use crate::engine::SceneError;
use crate::scene::{Scene, SceneContext};

pub const ARC_COUNTERCLOCKWISE: Scene = Scene::new("graphics-arc-counterclockwise", |cx| {
    Box::pin(async {
        for (center, color, counterclockwise) in [(40.0, 0xff3344, false), (88.0, 0x3388ff, true)] {
            cx.stage.add(graphics(|g| {
                g.move_to(center, center)
                    .arc(center, center, 28.0, 0.0, PI * 0.75, counterclockwise)
                    .stroke(StrokeStyle::new(4.0, color));
            }))?;
        }
        Ok(())
    })
});

pub const ARC_TO_SVG: Scene = drawing!("graphics-arctosvg", |g| {
    g.move_to(20.0, 64.0)
        .arc_to_svg(40.0, 30.0, 0.0, false, true, 100.0, 64.0)
        .stroke(StrokeStyle::new(3.0, "blue"));
    g.move_to(20.0, 90.0)
        .arc_to_svg(40.0, 20.0, 0.0, false, false, 100.0, 90.0)
        .stroke(StrokeStyle::new(3.0, "red"));
    g.move_to(30.0, 30.0)
        .arc_to_svg(25.0, 25.0, 0.0, true, true, 80.0, 30.0)
        .stroke(StrokeStyle::new(2.0, "green"));
});

pub const BEGIN_PATH: Scene = drawing!("graphics-beginpath", |g| {
    for (start, end, color) in [(20.0, 60.0, 0xff5533), (70.0, 110.0, 0x33cc66)] {
        g.begin_path();
        g.move_to(start, start)
            .line_to(end, start)
            .line_to(end, end)
            .line_to(start, end)
            .close_path()
            .fill(color);
    }
});

pub const BEZIER: Scene = Scene::new("graphics-bezier", |cx| Box::pin(async { bezier(cx) }));

pub const CLOSE_PATH_CURVES: Scene = drawing!("graphics-closepath-curves", |g| {
    g.move_to(20.0, 80.0)
        .bezier_curve_to(28.0, 16.0, 64.0, 16.0, 72.0, 56.0, None)
        .quadratic_curve_to(96.0, 36.0, 108.0, 72.0, None)
        .arc(80.0, 90.0, 22.0, -FRAC_PI_4, FRAC_PI_2, false)
        .close_path()
        .fill(0x9966ff);
});

pub const COMPLEX_PATH: Scene = drawing!("graphics-complex-path", |g| {
    g.move_to(10.0, 64.0)
        .line_to(40.0, 20.0)
        .bezier_curve_to(60.0, 10.0, 80.0, 40.0, 90.0, 64.0, None)
        .arc(90.0, 90.0, 26.0, -FRAC_PI_2, FRAC_PI_2, false)
        .line_to(40.0, 116.0)
        .close_path()
        .fill("purple")
        .stroke(StrokeStyle::new(2.0, "black"));
});

pub const EARCUT: Scene = Scene::new("graphics-earcut", |cx| {
    Box::pin(async {
        let shape = cx.stage.add(graphics(|g| {
            g.move_to(0.0, 200.0);
            let steps = |from: u16, to: u16| (from..=to).step_by(5).map(f32::from);
            for x in steps(0, 200) {
                g.line_to(x, 200.0);
            }
            for x in steps(200, 400) {
                g.line_to(x, 100.0);
            }
            g.line_to(400.0, 200.0)
                .close_path()
                .fill("red")
                .stroke(StrokeStyle::new(10.0, "black"));
        }))?;
        cx.stage.scene().set_scale(shape, [0.25, 0.25])?;
        Ok(())
    })
});

pub const LINES_ARC: Scene = Scene::new("graphics-lines-arc", |cx| {
    Box::pin(async {
        let lines = graphics(|g| {
            // Every line goes on where the one before ended.
            g.move_to(10.0, 10.0)
                .line_to(60.0, 60.0)
                .stroke(StrokeStyle::new(1.0, 0xffffff))
                .line_to(110.0, 10.0)
                .stroke(StrokeStyle::new(1.0, 0xffffff));
            g.move_to(20.0, 12.0)
                .line_to(40.0, 32.0)
                .line_to(60.0, 12.0)
                .fill(0xff0000)
                .line_to(80.0, 32.0)
                .line_to(60.0, 32.0)
                .fill(0x00ffff);
        });
        cx.stage.add(lines)?;
        let arcs = graphics(|g| {
            g.move_to(64.0, 64.0)
                .arc_to(64.0, 128.0, 128.0, 128.0, 20.0)
                .move_to(64.0, 64.0)
                .arc(64.0, 64.0, 32.0, 0.0, PI, false)
                .stroke(StrokeStyle::new(1.0, 0x00ffff));
        });
        cx.stage.add(arcs).map(drop)
    })
});

pub const ODDSIZE_POLYGON: Scene = Scene::new("graphics-oddsize-polygon", |cx| {
    Box::pin(async {
        // Smaller buffers than before, whose size is no multiple of 4.
        let container = cx.stage.add(NodeKind::Container)?;
        let polygon = graphics(|g| {
            g.regular_poly(128.0, 128.0, 64.0, 4, 0.0, None)
                .fill(0xff0000);
        });
        let context = polygon.context().clone();
        let scene = cx.stage.scene();
        let polygon = scene.create(polygon);
        scene.add_child(container, polygon)?;
        cx.stage.render()?;
        context
            .clear()
            .regular_poly(128.0, 128.0, 64.0, 3, 0.0, None)
            .fill(0xff0000);
        cx.stage.scene().set_scale(container, [0.5, 0.5])?;
        Ok(())
    })
});

pub const PATH_REUSE: Scene = drawing!("graphics-path-reuse", |g| {
    let mut path = GraphicsPath::new();
    path.rect(0.0, 0.0, 30.0, 30.0);
    for (x, y, color) in [
        (10.0, 10.0, "red"),
        (40.0, 0.0, "blue"),
        (0.0, 40.0, "green"),
        (-40.0, 0.0, "yellow"),
    ] {
        g.translate(x, y).path(&path).fill(color);
    }
    g.path(&path).stroke(StrokeStyle::new(2.0, "black"));
});

pub const TWO_CIRCLES: Scene = Scene::new("graphics-two-circles", |cx| {
    Box::pin(async {
        let circle = || {
            graphics(|g| {
                g.circle(0.0, 0.0, 25.0).fill("blue").stroke(StrokeStyle {
                    alignment: 0.0,
                    ..StrokeStyle::new(10.0, "red")
                });
            })
        };
        let first = cx.stage.add(circle())?;
        // Without a texture.
        cx.stage.add(Sprite::default())?;
        let second = cx.stage.add(circle())?;
        cx.stage.scene().set_position(first, [50.0, 50.0])?;
        cx.stage.scene().set_position(second, [78.0, 78.0])?;
        Ok(())
    })
});

pub const V7_COMPLEX: Scene = Scene::new("graphics-v7-compatibility-complex", |cx| {
    Box::pin(async { add_old(cx, draw_v7_complex) })
});

pub const V7_SIMPLE: Scene = Scene::new("graphics-v7-compatibility-simple", |cx| {
    Box::pin(async { add_old(cx, draw_v7_simple) })
});

fn bezier(cx: &mut SceneContext) -> Result<(), SceneError> {
    const THICKNESS: f32 = 10.0;
    const WIDTH: f32 = 22.0;
    const HEIGHT: f32 = 128.0;
    cx.stage.add(graphics(|g| {
        g.rect(0.0, 0.0, 128.0, 128.0).fill(0x666666);
    }))?;
    for (index, smoothness) in [0.0, 0.5, 1.0].into_iter().enumerate() {
        let x = THICKNESS * 0.5 + WIDTH * index as f32;
        let (end_x, control_x) = (x + WIDTH, x + WIDTH / 2.0);
        let stroke = |color| StrokeStyle {
            alignment: 0.0,
            ..StrokeStyle::new(THICKNESS, color)
        };
        let cubic = graphics(|g| {
            g.move_to(x, HEIGHT)
                .bezier_curve_to(
                    control_x,
                    -THICKNESS,
                    control_x,
                    -THICKNESS,
                    end_x,
                    HEIGHT,
                    Some(smoothness),
                )
                .move_to(end_x, HEIGHT)
                .stroke(stroke(0x00ff00));
        });
        let quadratic = graphics(|g| {
            g.move_to(x, HEIGHT)
                .quadratic_curve_to(control_x, -THICKNESS, end_x, HEIGHT, Some(smoothness))
                .move_to(end_x, HEIGHT)
                .stroke(stroke(0xff0000));
        });
        for curve in [cubic, quadratic] {
            let node = cx.stage.add(curve)?;
            cx.stage.scene().set_position(node, [x, 0.0])?;
        }
    }
    Ok(())
}

fn add_old(cx: &mut SceneContext, draw: impl FnOnce(&Old)) -> Result<(), SceneError> {
    let root = cx.stage.root;
    cx.stage.add(graphics(|g| draw(&Old(g))))?;
    cx.stage.scene().set_scale(root, [0.15, 0.15])?;
    Ok(())
}

/// The methods of PixiJS 7, which version 8 still has and rpixi does not. They do what version 8
/// makes of them.
struct Old<'a>(&'a rpixi_core::graphics::GraphicsContext);

impl Old<'_> {
    /// A width of 0 brings the default back.
    fn line_style(&self, width: f32, color: u32, alpha: f32) {
        self.0.set_stroke_style(if width == 0.0 {
            StrokeStyle::default()
        } else {
            StrokeStyle {
                fill: FillStyle::new(color, alpha),
                ..StrokeStyle::new(width, color)
            }
        });
    }

    fn begin_fill(&self, color: u32, alpha: f32) {
        self.0.set_fill_style(FillStyle::new(color, alpha));
    }

    /// Lines are only drawn if they do not have the default style.
    fn end_fill(&self) {
        self.0.fill_with_current();
        let (line, default) = (self.0.stroke_style(), StrokeStyle::default());
        if line.width != default.width
            || line.fill.color != default.fill.color
            || line.fill.alpha != default.fill.alpha
        {
            self.0.stroke_with_current();
        }
    }
}

fn draw_v7_complex(old: &Old<'_>) {
    let g = old.0;
    old.begin_fill(0xff3300, 1.0);
    old.line_style(10.0, 0xffd900, 1.0);
    g.move_to(50.0, 50.0)
        .line_to(250.0, 50.0)
        .line_to(100.0, 100.0)
        .line_to(250.0, 220.0)
        .line_to(50.0, 220.0)
        .line_to(50.0, 50.0)
        .close_path();
    old.end_fill();

    old.line_style(10.0, 0xff0000, 0.8);
    old.begin_fill(0xff700b, 1.0);
    g.move_to(210.0, 300.0)
        .line_to(450.0, 320.0)
        .line_to(570.0, 350.0)
        .quadratic_curve_to(600.0, 0.0, 480.0, 100.0, None)
        .line_to(330.0, 120.0)
        .line_to(410.0, 200.0)
        .line_to(210.0, 300.0)
        .close_path();
    old.end_fill();

    // It is filled together with the circle.
    old.line_style(2.0, 0x0000ff, 1.0);
    g.rect(50.0, 250.0, 100.0, 100.0);
    old.line_style(0.0, 0, 1.0);
    old.begin_fill(0xffff0b, 0.5);
    g.circle(470.0, 200.0, 100.0);
    old.end_fill();

    old.line_style(20.0, 0x33ff00, 1.0);
    g.move_to(30.0, 30.0)
        .line_to(600.0, 300.0)
        .stroke_with_current();
}

fn draw_v7_simple(old: &Old<'_>) {
    let g = old.0;
    for (line, color, x, width) in [
        ((0.0, 0), 0xde3249, 50.0, 100.0),
        ((2.0, 0xfeeb77), 0x650a5a, 200.0, 100.0),
        ((10.0, 0xffbd01), 0xc34288, 350.0, 100.0),
        ((2.0, 0xffffff), 0xaa4f08, 530.0, 140.0),
    ] {
        old.line_style(line.0, line.1, 1.0);
        old.begin_fill(color, 1.0);
        g.rect(x, 50.0, width, 100.0);
        old.end_fill();
    }
    for (line, color, x) in [
        ((0.0, 0), 0xde3249, 100.0),
        ((2.0, 0xfeeb77), 0x650a5a, 250.0),
        ((10.0, 0xffbd01), 0xc34288, 400.0),
    ] {
        old.line_style(line.0, line.1, 1.0);
        old.begin_fill(color, 1.0);
        g.circle(x, 250.0, 50.0);
        old.end_fill();
    }
    old.line_style(2.0, 0xffffff, 1.0);
    old.begin_fill(0xaa4f08, 1.0);
    g.ellipse(600.0, 250.0, 80.0, 50.0);
    old.end_fill();

    old.begin_fill(0xff3300, 1.0);
    old.line_style(4.0, 0xffd900, 1.0);
    g.move_to(50.0, 350.0)
        .line_to(250.0, 350.0)
        .line_to(100.0, 400.0)
        .line_to(50.0, 350.0)
        .close_path();
    old.end_fill();

    old.line_style(2.0, 0xff00ff, 1.0);
    old.begin_fill(0x650a5a, 0.25);
    g.round_rect(50.0, 440.0, 100.0, 100.0, 16.0);
    old.end_fill();

    for (width, color, x, y, points) in [
        (2.0, 0x35cc5a, 360.0, 370.0, 5),
        (2.0, 0xffcc5a, 280.0, 510.0, 7),
        (4.0, 0x55335a, 470.0, 450.0, 4),
    ] {
        old.line_style(width, 0xffffff, 1.0);
        old.begin_fill(color, 1.0);
        g.star(x, y, points, 50.0, 0.0, 0.0);
        old.end_fill();
    }

    old.line_style(0.0, 0, 1.0);
    old.begin_fill(0x3500fa, 1.0);
    let corners = [
        600.0, 370.0, 700.0, 460.0, 780.0, 420.0, 730.0, 570.0, 590.0, 520.0,
    ];
    g.poly(corners, true);
    old.end_fill();
}

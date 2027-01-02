// Ported from PixiJS v8.24.0 examples/graphics_basic_shapes.ts (MIT, see THIRD_PARTY_NOTICES.md).

use rpixi::app::Context;
use rpixi_core::graphics::Graphics;
use rpixi_core::interface::{FillStyle, StrokeStyle};

use crate::demo::{Demo, DemoApp, DemoResult, Setup};

pub const DEMO: Demo = Demo::new("graphics_basic_shapes", start).with_setup(Setup {
    antialias: true,
    ..Setup::DEFAULT
});

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    let shapes = Graphics::new();
    let yellow = StrokeStyle::new(2.0, 0xfeeb77);
    let gold = StrokeStyle::new(10.0, 0xffbd01);
    let white = StrokeStyle::new(2.0, 0xffffff);

    shapes.rect(50.0, 50.0, 100.0, 100.0).fill(0xde3249);
    shapes
        .rect(200.0, 50.0, 100.0, 100.0)
        .fill(0x650a5a)
        .stroke(&yellow);
    shapes
        .rect(350.0, 50.0, 100.0, 100.0)
        .fill(0xc34288)
        .stroke(&gold);
    shapes
        .rect(530.0, 50.0, 140.0, 100.0)
        .fill(0xaa4f08)
        .stroke(&white);

    shapes.circle(100.0, 250.0, 50.0).fill(0xde3249);
    shapes
        .circle(250.0, 250.0, 50.0)
        .fill(0x650a5a)
        .stroke(yellow);
    shapes
        .circle(400.0, 250.0, 50.0)
        .fill(0xc34288)
        .stroke(gold);
    shapes
        .ellipse(600.0, 250.0, 80.0, 50.0)
        .fill(0xaa4f08)
        .stroke(&white);

    shapes
        .move_to(50.0, 350.0)
        .line_to(250.0, 350.0)
        .line_to(100.0, 400.0)
        .line_to(50.0, 350.0)
        .fill(0xff3300)
        .stroke(StrokeStyle::new(4.0, 0xffd900));
    shapes
        .round_rect(50.0, 440.0, 100.0, 100.0, 16.0)
        .fill(FillStyle::new(0x650a5a, 0.25))
        .stroke(StrokeStyle::new(2.0, 0xff00ff));

    shapes
        .star(360.0, 370.0, 5, 50.0, 0.0, 0.0)
        .fill(0x35cc5a)
        .stroke(white);
    shapes
        .star(280.0, 510.0, 7, 50.0, 0.0, 0.0)
        .fill(0xffcc5a)
        .stroke(StrokeStyle::new(2.0, 0xfffffd));
    shapes
        .star(470.0, 450.0, 4, 50.0, 0.0, 0.0)
        .fill(0x55335a)
        .stroke(StrokeStyle::new(4.0, 0xffffff));
    shapes
        .poly(
            [
                600.0, 370.0, 700.0, 460.0, 780.0, 420.0, 730.0, 570.0, 590.0, 520.0,
            ],
            true,
        )
        .fill(0x3500fa);

    let shapes = cx.scene.create(shapes);
    cx.scene.add_child(demo.stage(), shapes)?;
    Ok(())
}

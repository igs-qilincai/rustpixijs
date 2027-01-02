// Ported from PixiJS v8.24.0 examples/graphics_pixel-line_antialiasing.ts (MIT, see THIRD_PARTY_NOTICES.md).

use rpixi::app::Context;
use rpixi_core::graphics::Graphics;
use rpixi_core::interface::{FillStyle, NodeKind, StrokeStyle};
use rpixi_core::math::Point;
use rpixi_text::style::TextStyle;
use rpixi_text::text::Text;

use crate::demo::{Demo, DemoApp, DemoResult, Setup};

pub const DEMO: Demo = Demo::new("graphics_pixel-line_antialiasing", start).with_setup(Setup {
    antialias: true,
    ..Setup::DEFAULT
});

fn grid(pixel_line: bool) -> Graphics {
    let grid = Graphics::new();
    for x in 0..=10 {
        let x = (x * 10) as f32;
        grid.move_to(x, 0.0).line_to(x, 100.0);
    }
    for y in 0..=10 {
        let y = (y * 10) as f32;
        grid.move_to(0.0, y).line_to(100.0, y);
    }
    grid.stroke(StrokeStyle {
        pixel_line,
        ..StrokeStyle::new(1.0, 0xffffff)
    });
    grid
}

// The documentation demo pixelLine has exactly the same drawing and animation.
pub(crate) fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    let pair = cx.scene.create(NodeKind::Container);
    for (left, pixel_line) in [(-100.0, false), (0.0, true)] {
        let lines = cx.scene.create(grid(pixel_line));
        cx.scene.set_position(lines, [left, -50.0])?;
        cx.scene.add_child(pair, lines)?;
    }
    let screen = demo.screen();
    cx.scene
        .set_position(pair, [screen.width / 2.0, screen.height / 2.0])?;
    cx.scene.add_child(demo.stage(), pair)?;
    let mut count = 0.0_f64;
    demo.on_tick(cx, move |cx, _| {
        count += 0.01;
        let scale = 1.0 + (count.sin() + 1.0) * 2.0;
        cx.scene.set_scale(pair, Point::splat(scale as f32))?;
        Ok(())
    });

    let style = TextStyle {
        fill: FillStyle::new(0xffffff, 1.0),
        ..TextStyle::default()
    };
    let label = Text::new(
        "Grid Comparison: Standard Lines (Left) vs Pixel-Perfect Lines (Right)",
        style,
    );
    let label = cx.scene.create_view(label);
    cx.scene.set_position(label, [20.0, 20.0])?;
    cx.scene.set_width(label, screen.width - 40.0)?;
    let scale = cx.scene.scale(label).x;
    cx.scene.set_scale(label, Point::splat(scale))?;
    cx.scene.add_child(demo.stage(), label)?;
    Ok(())
}

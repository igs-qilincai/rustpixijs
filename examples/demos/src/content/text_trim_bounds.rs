// Ported from PixiJS v8.24.0 examples/text_trim_bounds.ts.

use std::error::Error;

use rpixi::app::Context;
use rpixi_core::graphics::Graphics;
use rpixi_core::interface::{FillStyle, NodeId, StrokeStyle};
use rpixi_core::math::Point;
use rpixi_text::style::TextStyle;
use rpixi_text::text::Text;

use crate::demo::{Demo, DemoApp, DemoResult, Setup};

pub const DEMO: Demo = Demo::new("text_trim_bounds", start).with_setup(Setup {
    background: "#1099bb",
    ..Setup::DEFAULT
});

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    let screen = demo.screen();
    let (x, y) = (screen.width / 2.0, screen.height / 2.0);
    let untrimmed = add_text(cx, demo, "UNTRIMMED TEXT", false, [x, y - 50.0])?;
    let y = y + cx.scene.height(untrimmed)? + 10.0;
    let trimmed = add_text(cx, demo, "TRIMMED TEXT", true, [x, y])?;
    for text in [untrimmed, trimmed] {
        // Within the stage, so that it is also right if there are several copies.
        let bounds = cx.scene.local_bounds(text)?.rectangle();
        let frame = Graphics::new();
        frame
            .rect(bounds.x, bounds.y, bounds.width, bounds.height)
            .stroke(StrokeStyle::new(2.0, "#FFD600"));
        let frame = cx.scene.create(frame);
        let position = cx.scene.position(text);
        cx.scene.set_position(frame, position)?;
        cx.scene.add_child(demo.stage(), frame)?;
    }
    Ok(())
}

fn add_text(
    cx: &mut Context<'_>,
    demo: &DemoApp,
    text: &str,
    trim: bool,
    position: [f32; 2],
) -> Result<NodeId, Box<dyn Error>> {
    let style = TextStyle {
        font_size: 60.0,
        fill: FillStyle::new("white", 1.0),
        trim,
        ..TextStyle::default()
    };
    let text = Text::new(text, style).with_anchor(Point::splat(0.5));
    let text = cx.scene.create_view(text);
    cx.scene.set_position(text, position)?;
    cx.scene.add_child(demo.stage(), text)?;
    Ok(text)
}

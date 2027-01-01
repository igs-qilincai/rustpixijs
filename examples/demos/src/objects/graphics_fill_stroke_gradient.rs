// Ported from PixiJS v8.24.0 examples/graphics_fill_stroke_gradient.ts.

use std::rc::Rc;

use rpixi::app::Context;
use rpixi_core::color::Color;
use rpixi_core::graphics::Graphics;
use rpixi_core::interface::{ColorStop, Gradient, GradientKind, GradientOptions, StrokeStyle};
use rpixi_core::math::Point;

use crate::demo::{Demo, DemoApp, DemoResult, Setup};

pub const DEMO: Demo = Demo::new("graphics_fill_stroke_gradient", start).with_setup(Setup {
    background: "#1099bb",
    ..Setup::DEFAULT
});

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    let colors = [0xffffff, 0xff0000, 0x00ff00, 0x0000ff, 0x000000];
    let mut stops = Vec::new();
    for (index, color) in colors.into_iter().enumerate() {
        stops.push(ColorStop {
            offset: index as f32 / colors.len() as f32,
            color: Color::new(color)?.to_array(),
        });
    }
    let kind = GradientKind::Linear {
        start: Point::ZERO,
        end: Point::splat(1.0),
    };
    let gradient = Rc::new(Gradient::new(kind, stops, GradientOptions::default()));

    let filled = Graphics::new();
    filled
        .round_rect(0.0, 0.0, 150.0, 150.0, 50.0)
        .fill(&gradient);
    let filled = cx.scene.create(filled);
    cx.scene.set_pivot(filled, [75.0, 75.0])?;
    cx.scene.set_position(filled, [150.0, 200.0])?;
    cx.scene.add_child(demo.stage(), filled)?;

    let outline = Graphics::new();
    let context = outline.context().clone();
    context
        .round_rect(0.0, 0.0, 150.0, 150.0, 50.0)
        .stroke(StrokeStyle::new(20.0, &gradient));
    let outline = cx.scene.create(outline);
    cx.scene.set_position(outline, [350.0, 125.0])?;
    cx.scene.add_child(demo.stage(), outline)?;

    let (mut tick, mut rotation) = (0.0_f64, 0.0_f64);
    demo.on_tick(cx, move |cx, _| {
        tick += 0.025;
        rotation += 0.01;
        cx.scene.set_rotation(filled, rotation as f32)?;
        // Below 0, the line is on the other side.
        let width = (tick.sin() * 100.0) as f32;
        context
            .clear()
            .round_rect(0.0, 0.0, 150.0, 150.0, 50.0)
            .stroke(StrokeStyle::new(width, &gradient));
        Ok(())
    });
    Ok(())
}

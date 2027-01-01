// Ported from PixiJS v8.24.0 examples/graphics_dynamic.ts.

use rpixi::app::Context;
use rpixi::events::EventType;
use rpixi_core::graphics::Graphics;
use rpixi_core::interface::{EventMode, FillStyle, HitArea, StrokeStyle};

use crate::demo::{Demo, DemoApp, DemoResult, Setup};

pub const DEMO: Demo = Demo::new("graphics_dynamic", start).with_setup(Setup {
    antialias: true,
    ..Setup::DEFAULT
});

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    let stage = demo.stage();
    cx.scene.set_event_mode(stage, EventMode::Static)?;
    let screen = HitArea::Rectangle(demo.screen());
    cx.scene.set_hit_area(stage, Some(screen))?;

    let graphics = Graphics::new();
    draw_shapes(&graphics);
    // The listener draws more into the same context.
    let drawing = graphics.context().clone();
    let graphics = cx.scene.create(graphics);
    cx.scene.add_child(stage, graphics)?;

    let thing = Graphics::new();
    let moving = thing.context().clone();
    let thing = cx.scene.create(thing);
    cx.scene.add_child(stage, thing)?;
    cx.scene.set_position(thing, [400.0, 300.0])?;

    let app = demo.clone();
    demo.on_event(cx, stage, EventType::PointerDown, move |_, _| {
        let point = || [800.0, 600.0].map(|size| (app.random() * size) as f32);
        let [start, first, second, end] = [(); 4].map(|()| point());
        drawing.move_to(start[0], start[1]).bezier_curve_to(
            first[0], first[1], second[0], second[1], end[0], end[1], None,
        );
        let width = app.random() * 30.0;
        let color = app.random() * f64::from(0xff_ffff);
        drawing.stroke(StrokeStyle::new(width as f32, color as u32));
        Ok(())
    })?;

    let mut count = 0.0_f64;
    demo.on_tick(cx, move |cx, _| {
        count += 0.1;
        let (sin, cos) = (count.sin() * 20.0, count.cos() * 20.0);
        let corners = [
            [-120.0 + sin, -100.0 + cos],
            [120.0 + cos, -100.0 + sin],
            [120.0 + sin, 100.0 + cos],
            [-120.0 + cos, 100.0 + sin],
            [-120.0 + sin, -100.0 + cos],
        ];
        let [[x, y], others @ ..] = corners.map(|corner| corner.map(|value| value as f32));
        moving.clear().move_to(x, y);
        for [x, y] in others {
            moving.line_to(x, y);
        }
        moving
            .fill(FillStyle::new(0xffff00, 0.5))
            .stroke(StrokeStyle::new(10.0, 0xff0000));
        cx.scene.set_rotation(thing, (count * 0.1) as f32)?;
        Ok(())
    });
    Ok(())
}

fn draw_shapes(graphics: &Graphics) {
    graphics
        .move_to(50.0, 50.0)
        .line_to(250.0, 50.0)
        .line_to(100.0, 100.0)
        .line_to(250.0, 220.0)
        .line_to(50.0, 220.0)
        .line_to(50.0, 50.0)
        .fill(0xff3300)
        .stroke(StrokeStyle::new(10.0, 0xffd900));
    graphics
        .move_to(210.0, 300.0)
        .line_to(450.0, 320.0)
        .line_to(570.0, 350.0)
        .quadratic_curve_to(600.0, 0.0, 480.0, 100.0, None)
        .line_to(330.0, 120.0)
        .line_to(410.0, 200.0)
        .line_to(210.0, 300.0)
        .fill(0xff700b)
        .stroke(StrokeStyle::new(10.0, FillStyle::new(0xff0000, 0.8)));
    graphics
        .rect(50.0, 250.0, 100.0, 100.0)
        .stroke(StrokeStyle::new(2.0, 0x0000ff));
    graphics
        .circle(470.0, 200.0, 100.0)
        .fill(FillStyle::new(0xffff0b, 0.5));
    graphics
        .move_to(30.0, 30.0)
        .line_to(600.0, 300.0)
        .stroke(StrokeStyle::new(20.0, 0x33ff00));
}

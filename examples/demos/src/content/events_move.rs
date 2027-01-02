// Ported from PixiJS v8.24.0 examples/events_move.ts (MIT, see THIRD_PARTY_NOTICES.md).

use rpixi::app::Context;
use rpixi::events::EventType;
use rpixi_core::graphics::Graphics;
use rpixi_core::interface::{EventMode, FillStyle, HitArea, StrokeStyle};

use crate::demo::{Demo, DemoApp, DemoResult, Setup};

pub const DEMO: Demo = Demo::new("events_move", start).with_setup(Setup {
    background: "#1099bb",
    antialias: true,
    ..Setup::DEFAULT
});

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    let stage = demo.stage();
    let screen = demo.screen();
    let dot = Graphics::new();
    dot.circle(0., 0., 8.)
        .fill(0xffffff)
        .stroke(StrokeStyle::new(1., FillStyle::new(0x111111, 0.87)));
    let node = cx.scene.create(dot);
    cx.scene
        .set_position(node, [screen.width * 0.5, screen.height * 0.5])?;
    cx.scene.add_child(stage, node)?;
    cx.scene.set_event_mode(stage, EventMode::Static)?;
    cx.scene
        .set_hit_area(stage, Some(HitArea::Rectangle(screen)))?;
    demo.on_event(cx, stage, EventType::PointerMove, move |cx, event| {
        cx.scene.set_position(node, event.global)?;
        Ok(())
    })?;
    Ok(())
}

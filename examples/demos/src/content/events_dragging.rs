// Ported from PixiJS v8.24.0 examples/events_dragging.ts.

use std::cell::Cell;
use std::rc::Rc;

use rpixi::app::Context;
use rpixi::events::{Cursor, EventType, ListenerId, SceneEvents};
use rpixi_core::interface::{
    EventMode, HitArea, NodeId, SamplerStyle, ScaleMode, Texture, WrapMode,
};
use rpixi_core::math::Point;
use rpixi_core::scene::Sprite;

use crate::demo::{Demo, DemoApp, DemoResult, Setup};

pub const DEMO: Demo = Demo::new("events_dragging", start).with_setup(Setup {
    background: "#1099bb",
    ..Setup::DEFAULT
});

/// The bunny that follows the pointer, and the listener for the movements.
type Dragged = Rc<Cell<Option<(NodeId, ListenerId)>>>;

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    let texture = cx.app.assets.load("https://pixijs.com/assets/bunny.png");
    let app = demo.clone();
    demo.wait_for(cx, texture, move |cx, texture| add_all(cx, &app, &texture));
    Ok(())
}

fn add_all(cx: &mut Context<'_>, demo: &DemoApp, texture: &Texture) -> DemoResult {
    let style = SamplerStyle::new(WrapMode::ClampToEdge, ScaleMode::Nearest);
    cx.scene.textures.set_style(texture.source(), style)?;

    let screen = demo.screen();
    let dragged = Dragged::default();
    for _ in 0..10 {
        let x = (demo.random() * f64::from(screen.width)).floor();
        let y = (demo.random() * f64::from(screen.height)).floor();
        add_bunny(cx, demo, texture, [x as f32, y as f32], &dragged)?;
    }

    let stage = demo.stage();
    cx.scene.set_event_mode(stage, EventMode::Static)?;
    cx.scene
        .set_hit_area(stage, Some(HitArea::Rectangle(screen)))?;
    for kind in [EventType::PointerUp, EventType::PointerUpOutside] {
        let dragged = Rc::clone(&dragged);
        demo.on_event(cx, stage, kind, move |cx, _| {
            if let Some((bunny, movements)) = dragged.take() {
                cx.scene.off(stage, movements);
                cx.scene.set_alpha(bunny, 1.0)?;
            }
            Ok(())
        })?;
    }
    Ok(())
}

fn add_bunny(
    cx: &mut Context<'_>,
    demo: &DemoApp,
    texture: &Texture,
    place: [f32; 2],
    dragged: &Dragged,
) -> DemoResult {
    let stage = demo.stage();
    let mut bunny = Sprite::new(texture.clone());
    bunny.set_anchor(Point::splat(0.5));
    let bunny = cx.scene.create(bunny);
    cx.scene.set_event_mode(bunny, EventMode::Static)?;
    cx.scene.set_cursor(bunny, Cursor::Pointer)?;
    // Easier to grab.
    cx.scene.set_scale(bunny, Point::splat(3.0))?;
    cx.scene.set_position(bunny, place)?;
    cx.scene.add_child(stage, bunny)?;

    let (app, dragged) = (demo.clone(), Rc::clone(dragged));
    demo.on_event(cx, bunny, EventType::PointerDown, move |cx, _| {
        cx.scene.set_alpha(bunny, 0.5)?;
        let movements = app.on_event(cx, stage, EventType::PointerMove, move |cx, event| {
            let place = cx.scene.to_local(stage, event.global, None)?;
            cx.scene.set_position(bunny, place)?;
            Ok(())
        })?;
        // A second finger takes over.
        if let Some((_, before)) = dragged.replace(Some((bunny, movements))) {
            cx.scene.off(stage, before);
        }
        Ok(())
    })?;
    Ok(())
}

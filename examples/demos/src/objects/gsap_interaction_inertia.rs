// Ported from PixiJS v8.24.0 examples/gsap_interaction_inertia.ts (MIT, see THIRD_PARTY_NOTICES.md).

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use rpixi::app::{Context, UpdatePriority};
use rpixi::events::EventType;
use rpixi_core::interface::{EventMode, HitArea, NodeKind, Texture};
use rpixi_core::math::Point;
use rpixi_core::scene::Sprite;

use crate::common::{At, Ease, Inertia, PixiProperties, Repeat, Timeline, Tween};
use crate::demo::{Demo, DemoApp, DemoResult, Setup};

pub const DEMO: Demo = Demo::new("gsap_interaction_inertia", start).with_setup(Setup {
    background: "#1099bb",
    ..Setup::DEFAULT
});

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    let load = cx.app.assets.load("https://pixijs.com/assets/bunny.png");
    let app = demo.clone();
    demo.wait_for(cx, load, move |cx, texture| add_grid(cx, &app, &texture));
    Ok(())
}

#[derive(Default)]
struct Motion {
    position: PixiProperties,
    done: bool,
}

fn fling(position: PixiProperties, velocity: [f64; 2], angle: f64) -> Timeline<Motion> {
    let mut track = Timeline::default();
    track.set_time_scale(1.2);
    let inertia = Inertia::return_to_origin([position.x, position.y], velocity);
    track.add(
        At::End,
        inertia.tween(|state: &mut Motion| &mut state.position),
    );
    track.add(
        At::Together,
        Tween::<Motion>::from_to(None, |m| &mut m.position.angle, 0.0, angle)
            .duration(0.4)
            .repeat(Repeat::Times(1), true, 0.0)
            .ease(Ease::Power1InOut),
    );
    track.on_complete(|m| m.done = true);
    track
}

fn add_grid(cx: &mut Context<'_>, demo: &DemoApp, texture: &Texture) -> DemoResult {
    let screen = demo.screen();
    let stage = demo.stage();
    cx.scene.set_event_mode(stage, EventMode::Static)?;
    cx.scene
        .set_hit_area(stage, Some(HitArea::Rectangle(screen)))?;
    let velocity = Rc::new(Cell::new([0.0; 2]));
    let current = Rc::clone(&velocity);
    let mut previous = Point::default();
    demo.on_event(cx, stage, EventType::PointerMove, move |_, event| {
        let point = event.client;
        current.set([
            (f64::from(point.x) - f64::from(previous.x)) * 30.0,
            (f64::from(point.y) - f64::from(previous.y)) * 30.0,
        ]);
        previous = point;
        Ok(())
    })?;

    let group = cx.scene.create(NodeKind::Container);
    cx.scene.add_child(stage, group)?;
    let mut bodies = Vec::with_capacity(25);
    for index in 0..25 {
        let holder = cx.scene.create(NodeKind::Container);
        let bunny = cx.scene.create(Sprite::new(texture.clone()));
        cx.scene.add_child(holder, bunny)?;
        let size = cx.scene.size(bunny)?;
        cx.scene.set_origin(holder, [size.x / 2.0, size.y / 2.0])?;
        cx.scene
            .set_position(holder, [(index % 5 * 40) as f32, (index / 5 * 40) as f32])?;
        cx.scene.add_child(group, holder)?;
        cx.scene.set_event_mode(holder, EventMode::Static)?;
        let tracks = Rc::new(RefCell::new((Motion::default(), Vec::new())));
        let pending = Rc::clone(&tracks);
        let velocity = Rc::clone(&velocity);
        let app = demo.clone();
        demo.on_event(cx, holder, EventType::PointerOver, move |_, _| {
            let angle = (app.random() - 0.5) * 30.0;
            let (state, active) = &mut *pending.borrow_mut();
            active.push(fling(state.position, velocity.get(), angle));
            Ok(())
        })?;
        bodies.push((bunny, tracks));
    }
    let size = cx.scene.size(group)?;
    cx.scene.set_pivot(group, [size.x / 2.0, size.y / 2.0])?;
    cx.scene
        .set_position(group, [screen.width / 2.0, screen.height / 2.0])?;
    demo.on_tick_with(cx, UpdatePriority::HIGH, move |cx, tick| {
        for (bunny, tracks) in &bodies {
            let (state, active) = &mut *tracks.borrow_mut();
            if active.is_empty() {
                continue;
            }
            // More than one entry can be playing on the same image.
            active.retain_mut(|track| {
                state.done = false;
                track.advance(state, tick.delta_ms / 1000.0);
                !state.done
            });
            cx.scene
                .set_position(*bunny, [state.position.x as f32, state.position.y as f32])?;
            cx.scene.set_angle(*bunny, state.position.angle as f32)?;
        }
        Ok(())
    });
    Ok(())
}

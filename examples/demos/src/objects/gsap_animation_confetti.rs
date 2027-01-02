// Ported from PixiJS v8.24.0 examples/gsap_animation_confetti.ts (MIT, see THIRD_PARTY_NOTICES.md).

use std::cell::RefCell;
use std::rc::Rc;

use rpixi::app::{Context, UpdatePriority};
use rpixi::assets::FontAsset;
use rpixi::events::{Cursor, EventType, SceneEvents};
use rpixi_core::graphics::Graphics;
use rpixi_core::interface::{Effects, EventMode, HitArea, NodeId, StrokeStyle};
use rpixi_core::math::Point;
use rpixi_text::style::{TextAlign, TextStyle};
use rpixi_text::text::Text;

use super::gsap_animation_basic::{FONT, style};
use crate::common::{DropShadowFilter, Ease, Physics2D, Timing, random};
use crate::demo::{Demo, DemoApp, DemoResult, Setup};

pub const DEMO: Demo = Demo::new("gsap_animation_confetti", start).with_setup(Setup {
    background: "#1099bb",
    antialias: true,
    ..Setup::DEFAULT
});

fn shadow() -> Effects {
    let filter = DropShadowFilter {
        offset: [0.0, 5.0],
        alpha: 0.5,
        blur: 4.0,
        ..DropShadowFilter::default()
    };
    Effects {
        filters: Some([filter.filter()].into()),
        ..Effects::default()
    }
}

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    let load = cx.app.assets.load(FONT);
    let app = demo.clone();
    demo.wait_for(cx, load, move |cx, _: Rc<FontAsset>| add_label(cx, &app));
    Ok(())
}

struct Dot {
    node: NodeId,
    start: [f64; 2],
    scale: f64,
    motion: Physics2D,
    elapsed: f64,
}

fn add_label(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    let screen = demo.screen();
    let stage = demo.stage();
    cx.scene.set_event_mode(stage, EventMode::Static)?;
    cx.scene.set_cursor(stage, Cursor::Pointer)?;
    cx.scene
        .set_hit_area(stage, Some(HitArea::Rectangle(screen)))?;
    let label = Text::new(
        "Click to create confetti",
        TextStyle {
            align: TextAlign::Center,
            ..style(50.0)
        },
    )
    .with_anchor(Point::splat(0.5));
    let node = cx.scene.create_view(label);
    cx.scene
        .set_position(node, [screen.width / 2.0, screen.height / 2.0 - 50.0])?;
    cx.scene.set_effects(node, shadow())?;
    cx.scene.add_child(stage, node)?;

    let app = demo.clone();
    let dots = Rc::new(RefCell::new(Vec::new()));
    let pending = Rc::clone(&dots);
    demo.on_event(cx, stage, EventType::Click, move |cx, event| {
        let mut dots = pending.borrow_mut();
        let count = random::integer(app.random(), 15, 30);
        for _ in 0..count {
            let radius = random::range(app.random(), 20.0, 40.0);
            let shape = Graphics::new();
            shape
                .circle(0.0, 0.0, radius as f32)
                .fill("white")
                .stroke(StrokeStyle::new(2.0, "white"));
            let node = cx.scene.create(shape);
            cx.scene.set_effects(node, shadow())?;
            cx.scene.add_child(stage, node)?;
            cx.scene
                .set_tint(node, *random::choose(app.random(), &[[255; 3]]))?;
            cx.scene.set_position(node, event.client)?;
            cx.scene.set_scale(node, [0.0; 2])?;
            dots.push(Dot {
                node,
                start: [event.client.x.into(), event.client.y.into()],
                scale: random::range(app.random(), 0.3, 1.0),
                motion: Physics2D::new(
                    random::range(app.random(), 500.0, 1000.0),
                    random::range(app.random(), 0.0, 360.0),
                    1500.0,
                ),
                elapsed: 0.0,
            });
        }
        Ok(())
    })?;

    let pop = Timing::new(0.02);
    let flight = Timing {
        delay: pop.duration,
        ..Timing::new(2.0)
    };
    demo.on_tick_with(cx, UpdatePriority::HIGH, move |cx, tick| {
        let mut dots = dots.borrow_mut();
        for dot in dots.iter_mut() {
            dot.elapsed += tick.delta_ms / 1000.0;
            if let Some(at) = pop.at(dot.elapsed) {
                let scale = Ease::Power3Out.value(0.0, dot.scale, at.progress);
                cx.scene.set_scale(dot.node, [scale as f32; 2])?;
            }
            if let Some(at) = flight.at(dot.elapsed) {
                if at.complete {
                    cx.scene.destroy(dot.node)?;
                } else {
                    let xy = dot.motion.at(dot.start, at.time);
                    cx.scene.set_position(dot.node, xy.map(|x| x as f32))?;
                }
            }
        }
        dots.retain(|dot| cx.scene.contains(dot.node));
        Ok(())
    });
    Ok(())
}

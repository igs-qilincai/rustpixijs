// Ported from PixiJS v8.24.0 examples/gsap_physics.ts (MIT, see THIRD_PARTY_NOTICES.md).

use std::cell::RefCell;
use std::rc::Rc;

use rpixi::app::{Context, UpdatePriority};
use rpixi::events::EventType;
use rpixi_core::graphics::Graphics;
use rpixi_core::interface::{EventMode, HitArea, NodeKind, StrokeStyle};

use super::gsap_animation_keyframe::shadow;
use crate::common::{
    At, Ease, Physics2D, PixiProperties, Repeat, Stagger, Timeline, Tween, random,
};
use crate::demo::{Demo, DemoApp, DemoResult, Setup};

pub const DEMO: Demo = Demo::new("gsap_physics", start).with_setup(Setup {
    background: "#1099bb",
    antialias: true,
    ..Setup::DEFAULT
});

const COUNT: usize = 40;

struct Volley {
    angle: f64,
    shots: [PixiProperties; COUNT],
}

impl Default for Volley {
    fn default() -> Self {
        Self {
            angle: 0.0,
            shots: [PixiProperties {
                alpha: 0.0,
                ..PixiProperties::default()
            }; COUNT],
        }
    }
}

fn animation(next: impl Fn() -> f64 + Clone + 'static) -> Timeline<Volley> {
    type Motion = Tween<Volley>;
    let mut sweep = Timeline::default();
    let turn = |target| Motion::to(|s| &mut s.angle, target).ease(Ease::Power1InOut);
    sweep
        .add(At::End, turn(-20.0).duration(0.65))
        .add(
            At::End,
            turn(20.0).duration(1.0).repeat(Repeat::Times(3), true, 0.0),
        )
        .add(At::End, turn(0.0).duration(0.65));
    let duration = sweep.duration();
    let offsets = Stagger::Amount(duration);
    let mut launches = Timeline::default();
    for i in 0..COUNT {
        let offset = At::Seconds(offsets.offset(i, COUNT));
        let next = next.clone();
        launches.add(
            offset,
            Motion::to(move |s| &mut s.shots[i].alpha, 1.0).duration(0.25),
        );
        launches.add(
            offset,
            Motion::physics_2d(
                move |s| &mut s.shots[i],
                move |s| {
                    Physics2D::new(random::range(next(), 600.0, 850.0), 270.0 + s.angle, 600.0)
                },
            )
            .duration(duration),
        );
    }

    // Launch angles depend on the cannon's rotation on the first active frame.
    let mut master = Timeline::default();
    master
        .nested(At::Seconds(0.0), sweep)
        .nested(At::Seconds(0.0), launches);
    master
}

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    let stage = demo.stage();
    let screen = demo.screen();
    let base = [screen.width / 2.0, screen.height - 100.0];
    let group = cx.scene.create(NodeKind::Container);
    cx.scene.set_position(group, base)?;
    cx.scene.add_child(stage, group)?;
    let triangle = Graphics::new();
    triangle
        .round_poly(0.0, 0.0, 50.0, 3, 10.0, 0.0)
        .fill(0xed427c)
        .stroke(StrokeStyle::new(4.0, "white"));
    let cannon = cx.scene.create(triangle);
    cx.scene.set_effects(cannon, shadow())?;
    cx.scene.set_position(cannon, base)?;
    cx.scene.add_child(stage, cannon)?;
    let mut projectiles = Vec::with_capacity(COUNT);
    for _ in 0..COUNT {
        let circle = Graphics::new();
        circle.circle(0.0, 0.0, 30.0).fill("white");
        let node = cx.scene.create(circle);
        cx.scene.set_effects(node, shadow())?;
        cx.scene.add_child(group, node)?;
        let scale = random::range(demo.random(), 0.4, 0.6);
        cx.scene.set_scale(node, [scale as f32; 2])?;
        cx.scene.set_alpha(node, 0.0)?;
        projectiles.push(node);
    }
    let app = demo.clone();
    let master = animation(move || app.random());
    let active = Rc::new(RefCell::new((master, Volley::default())));
    let controls = Rc::clone(&active);
    cx.scene.set_event_mode(stage, EventMode::Static)?;
    cx.scene
        .set_hit_area(stage, Some(HitArea::Rectangle(screen)))?;
    demo.on_event(cx, stage, EventType::Click, move |_, _| {
        let (master, state) = &mut *controls.borrow_mut();
        master.restart(state);
        Ok(())
    })?;
    demo.on_tick_with(cx, UpdatePriority::HIGH, move |cx, tick| {
        let (master, state) = &mut *active.borrow_mut();
        master.advance(state, tick.delta_ms / 1000.0);
        cx.scene.set_angle(cannon, state.angle as f32)?;
        for (&node, shot) in projectiles.iter().zip(&state.shots) {
            cx.scene
                .set_position(node, [shot.x as f32, shot.y as f32])?;
            cx.scene.set_alpha(node, shot.alpha as f32)?;
        }
        Ok(())
    });
    Ok(())
}

#[test]
fn restarting_mid_volley_reuses_the_launch_angles_and_velocities() {
    use std::cell::Cell;
    let count = Rc::new(Cell::new(0));
    let used = Rc::clone(&count);
    let mut master = animation(move || {
        used.set(used.get() + 1);
        f64::from(used.get()) / 50.0
    });
    let mut state = Volley::default();
    for _ in 0..30 {
        master.advance(&mut state, 1.0 / 60.0);
    }
    let initial = (state.angle, state.shots);
    assert_eq!(count.get(), 4);
    assert!(state.shots[3].x < 0.0 && state.shots[3].y < 0.0);
    for _ in 30..300 {
        master.advance(&mut state, 1.0 / 60.0);
    }
    assert_eq!(count.get(), 37);
    master.restart(&mut state);
    assert_eq!(state.shots, Volley::default().shots);
    for _ in 0..30 {
        master.advance(&mut state, 1.0 / 60.0);
    }
    assert_eq!((state.angle, state.shots), initial);
    assert_eq!(count.get(), 37);
}

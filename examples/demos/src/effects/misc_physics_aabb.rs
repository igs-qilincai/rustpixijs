// Ported from PixiJS v8.24.0 examples/misc_physics_aabb.ts (MIT, see THIRD_PARTY_NOTICES.md).
use std::cell::Cell;
use std::rc::Rc;

use rpixi::app::Context;
use rpixi::events::EventType;
use rpixi_core::interface::{EventMode, HitArea, TextureDescriptor};
use rpixi_core::math::Point;
use rpixi_core::scene::Sprite;

use crate::demo::{Demo, DemoApp, DemoResult, Setup};

pub const DEMO: Demo = Demo::new("misc_physics_aabb", start).with_setup(Setup {
    background: "#111",
    ..Setup::DEFAULT
});

const SIDE: f64 = 100.;

#[derive(Default)]
struct Square {
    position: [f64; 2],
    velocity: [f64; 2],
}

impl Square {
    fn advance(&mut self, delta: f64) -> [f32; 2] {
        for (p, v) in self.position.iter_mut().zip(self.velocity) {
            *p += v * delta;
        }
        self.position.map(|p| p as f32)
    }
}

fn collide(green: &mut Square, red: &mut Square) {
    let [x, y] = std::array::from_fn(|i| red.position[i] - green.position[i]);
    if x.abs() >= SIDE || y.abs() >= SIDE {
        return;
    }
    let distance = (x * x + y * y).sqrt();
    if distance == 0. {
        return;
    }
    let normal = [x / distance, y / distance];
    let [u, v] = std::array::from_fn(|i| green.velocity[i] - red.velocity[i]);
    let speed = u * normal[0] + v * normal[1];
    let impulse = 5. * speed / (3. + 1.);
    green.velocity = normal.map(|n| -impulse * n);
    red.velocity = normal.map(|n| 3. * impulse * n);
}

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    let stage = demo.stage();
    let screen = demo.screen();
    let extent = [screen.width, screen.height].map(f64::from);
    let middle = extent.map(|size| (size - SIDE) / 2.);
    let white = cx
        .scene
        .textures
        .create(TextureDescriptor::new(1, 1), vec![255; 4])?;
    let red = cx.scene.create(Sprite::new(white));
    let green = cx.scene.create(Sprite::new(white));
    for (node, color) in [(red, [255, 0, 0]), (green, [0, 255, 0])] {
        cx.scene.set_size(node, [SIDE as f32; 2])?;
        cx.scene.set_tint(node, color)?;
        cx.scene.add_child(stage, node)?;
    }
    cx.scene.set_position(green, middle.map(|p| p as f32))?;
    cx.scene.set_event_mode(stage, EventMode::Static)?;
    cx.scene
        .set_hit_area(stage, Some(HitArea::Rectangle(screen)))?;
    let pointer = Rc::new(Cell::new(Point::ZERO));
    let latest = Rc::clone(&pointer);
    demo.on_event(cx, stage, EventType::MouseMove, move |_, event| {
        latest.set(event.global);
        Ok(())
    })?;

    let mut target = Square {
        position: middle,
        ..Square::default()
    };
    let mut follower = Square::default();
    demo.on_tick(cx, move |cx, tick| {
        let mut reset = false;
        for (axis, limit) in extent.into_iter().enumerate() {
            let p = target.position[axis];
            target.velocity[axis] *= if p < 0. || p > limit - SIDE {
                -0.99
            } else {
                0.99
            };
            reset |= p < -30. || p > limit + 30.;
        }
        if reset {
            target.position = middle;
        }
        // The original's four mouse bounds tests are ORed, so the red
        // square always follows the last reported position (initially 0,0).
        let mouse = pointer.get();
        let [dx, dy] = [mouse.x, mouse.y].map(f64::from);
        let x = dx - (follower.position[0] + SIDE / 2.);
        let y = dy - (follower.position[1] + SIDE / 2.);
        let angle = y.atan2(x);
        let speed = 0.05 * x.hypot(y);
        follower.velocity = [angle.cos() * speed, angle.sin() * speed];
        collide(&mut target, &mut follower);
        cx.scene
            .set_position(green, target.advance(tick.delta_time))?;
        cx.scene
            .set_position(red, follower.advance(tick.delta_time))?;
        Ok(())
    });
    Ok(())
}

#[test]
fn edges_must_overlap_before_the_mass_weighted_push() {
    let mut green = Square::default();
    let mut red = Square {
        position: [SIDE, 0.],
        velocity: [-4., 6.],
    };
    collide(&mut green, &mut red);
    assert_eq!(green.velocity, [0., 0.]);
    assert_eq!(red.velocity, [-4., 6.]);
    red.position[0] -= 0.01;
    collide(&mut green, &mut red);
    assert_eq!(green.velocity, [-5., 0.]);
    assert_eq!(red.velocity, [15., 0.]);
}

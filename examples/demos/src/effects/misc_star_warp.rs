// Ported from PixiJS v8.24.0 examples/misc_star-warp.ts.

use std::cell::Cell;
use std::f64::consts::{FRAC_PI_2, PI};
use std::rc::Rc;

use rpixi::app::Context;
use rpixi_core::interface::{NodeId, Texture};
use rpixi_core::math::Point;
use rpixi_core::scene::Sprite;

use crate::demo::{Demo, DemoApp, DemoResult};

pub const DEMO: Demo = Demo::new("misc_star-warp", start);

const FIELD_OF_VIEW: f64 = 20.0;
const BASE_SPEED: f64 = 0.025;
/// How much longer stars get with speed.
const STRETCH: f64 = 5.0;
const BASE_SIZE: f64 = 0.05;

struct Star {
    node: NodeId,
    x: f64,
    y: f64,
    z: f64,
}

impl Star {
    /// Puts it somewhere around the way of the camera, but not on it.
    fn place(&mut self, demo: &DemoApp, z: f64) {
        self.z = z;
        let angle = demo.random() * PI * 2.0;
        let distance = demo.random() * 50.0 + 1.0;
        self.x = angle.cos() * distance;
        self.y = angle.sin() * distance;
    }
}

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    let texture = cx.app.assets.load("https://pixijs.com/assets/star.png");
    let app = demo.clone();
    demo.wait_for(cx, texture, move |cx, texture| fly(cx, app, &texture));
    Ok(())
}

fn fly(cx: &mut Context<'_>, demo: DemoApp, texture: &Texture) -> DemoResult {
    let mut stars = Vec::new();
    for _ in 0..1000 {
        let mut star = Sprite::new(texture.clone());
        star.set_anchor(Point::new(0.5, 0.7));
        let node = cx.scene.create(star);
        cx.scene.add_child(demo.stage(), node)?;
        let (x, y, z) = (0.0, 0.0, 0.0);
        let mut star = Star { node, x, y, z };
        let z = demo.random() * 2000.0;
        star.place(&demo, z);
        stars.push(star);
    }

    let warp_speed = Rc::new(Cell::new(0.0));
    let wanted = Rc::clone(&warp_speed);
    demo.set_interval(5000.0, move |_| {
        let is_fast = warp_speed.get() > 0.0;
        warp_speed.set(if is_fast { 0.0 } else { 1.0 });
        Ok(())
    });

    let screen = demo.screen();
    let (width, height) = (f64::from(screen.width), f64::from(screen.height));
    let app = demo.clone();
    let (mut camera, mut speed) = (0.0, 0.0);
    demo.on_tick(cx, move |cx, tick| {
        speed += (wanted.get() - speed) / 20.0;
        camera += tick.delta_time * 10.0 * (speed + BASE_SPEED);
        for star in &mut stars {
            if star.z < camera {
                let z = camera + app.random() * 1000.0 + 2000.0;
                star.place(&app, z);
            }
            let z = star.z - camera;
            // From the center of the screen.
            let x = star.x * (FIELD_OF_VIEW / z) * width;
            let y = star.y * (FIELD_OF_VIEW / z) * width;
            let nearness = ((2000.0 - z) / 2000.0).max(0.0);
            let size = nearness * BASE_SIZE;
            let length = size + nearness * speed * STRETCH * x.hypot(y) / width;
            let place = [(x + width / 2.0) as f32, (y + height / 2.0) as f32];
            cx.scene.set_position(star.node, place)?;
            cx.scene
                .set_scale(star.node, [size as f32, length as f32])?;
            let rotation = y.atan2(x) + FRAC_PI_2;
            cx.scene.set_rotation(star.node, rotation as f32)?;
        }
        Ok(())
    });
    Ok(())
}

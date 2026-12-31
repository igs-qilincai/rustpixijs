// Ported from PixiJS v8.24.0 examples/container_tinting.ts.

use std::f64::consts::{FRAC_PI_2, PI};

use rpixi::app::Context;
use rpixi_core::interface::{NodeId, Texture};
use rpixi_core::math::Point;
use rpixi_core::scene::Sprite;

use crate::demo::{Demo, DemoApp, DemoResult};

pub const DEMO: Demo = Demo::new("container_tinting", start);

struct Alien {
    node: NodeId,
    x: f64,
    y: f64,
    /// In radians.
    direction: f64,
    turning_speed: f64,
    speed: f64,
}

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    let texture = cx.app.assets.load("https://pixijs.com/assets/eggHead.png");
    let app = demo.clone();
    demo.wait_for(cx, texture, move |cx, texture| release(cx, &app, &texture));
    Ok(())
}

fn release(cx: &mut Context<'_>, demo: &DemoApp, texture: &Texture) -> DemoResult {
    let screen = demo.screen();
    let (width, height) = (f64::from(screen.width), f64::from(screen.height));
    let mut aliens = Vec::new();
    for _ in 0..20 {
        let mut alien = Sprite::new(texture.clone());
        alien.set_anchor(Point::splat(0.5));
        let node = cx.scene.create(alien);
        let scale = 0.8 + demo.random() * 0.3;
        cx.scene.set_scale(node, Point::splat(scale as f32))?;
        let (x, y) = (demo.random() * width, demo.random() * height);
        cx.scene.set_position(node, [x as f32, y as f32])?;
        // Colors are whole numbers.
        let [_, r, g, b] = ((demo.random() * f64::from(0xff_ffff)) as u32).to_be_bytes();
        cx.scene.set_tint(node, [r, g, b])?;
        aliens.push(Alien {
            node,
            x,
            y,
            direction: demo.random() * PI * 2.0,
            turning_speed: demo.random() - 0.8,
            speed: 2.0 + demo.random() * 2.0,
        });
        cx.scene.add_child(demo.stage(), node)?;
    }

    // Aliens leave the screen before they appear on the other side.
    let padding = 100.0;
    let (width, height) = (width + padding * 2.0, height + padding * 2.0);
    demo.on_tick(cx, move |cx, _| {
        for alien in &mut aliens {
            alien.direction += alien.turning_speed * 0.01;
            alien.x += alien.direction.sin() * alien.speed;
            alien.y += alien.direction.cos() * alien.speed;
            alien.x = wrap(alien.x, -padding, width);
            alien.y = wrap(alien.y, -padding, height);
            let rotation = -alien.direction - FRAC_PI_2;
            cx.scene.set_rotation(alien.node, rotation as f32)?;
            cx.scene
                .set_position(alien.node, [alien.x as f32, alien.y as f32])?;
        }
        Ok(())
    });
    Ok(())
}

fn wrap(value: f64, start: f64, length: f64) -> f64 {
    if value < start {
        value + length
    } else if value > start + length {
        value - length
    } else {
        value
    }
}

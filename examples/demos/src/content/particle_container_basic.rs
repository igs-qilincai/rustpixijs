// Ported from PixiJS v8.24.0 examples/particle-container_basic.ts (MIT, see THIRD_PARTY_NOTICES.md).

use std::f64::consts::{PI, TAU};

use rpixi::app::Context;
use rpixi_core::interface::{NodeId, NodeKind, Texture};
use rpixi_core::math::Point;
use rpixi_core::scene::Sprite;

use crate::demo::{Demo, DemoApp, DemoResult, Setup};

pub const DEMO: Demo = Demo::new("particle-container_basic", start).with_setup(Setup {
    background: "#1099bb",
    ..Setup::DEFAULT
});

struct Particle {
    node: NodeId,
    x: f64,
    y: f64,
    scale_x: f32,
    direction: f64,
    turn: f64,
    speed: f64,
    offset: f64,
}

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    let image = cx
        .app
        .assets
        .load::<Texture>("https://pixijs.com/assets/maggot_tiny.png");
    let app = demo.clone();
    demo.wait_for(cx, image, move |cx, texture| populate(cx, &app, &texture));
    Ok(())
}

fn populate(cx: &mut Context<'_>, demo: &DemoApp, texture: &Texture) -> DemoResult {
    // Like the original, this example uses a regular Container and individual sprites.
    let group = cx.scene.create(NodeKind::Container);
    cx.scene.add_child(demo.stage(), group)?;
    let screen = demo.screen();
    let (width, height) = (f64::from(screen.width), f64::from(screen.height));
    let mut particles = Vec::with_capacity(10_000);
    for _ in 0..10_000 {
        let mut sprite = Sprite::new(texture.clone());
        sprite.set_anchor(Point::splat(0.5));
        let node = cx.scene.create(sprite);
        let scale_x = (0.8 + demo.random() * 0.3) as f32;
        let (x, y) = (demo.random() * width, demo.random() * height);
        let [_, r, g, b] = ((demo.random() * f64::from(0x808080)) as u32).to_be_bytes();
        cx.scene.set_scale(node, Point::splat(scale_x))?;
        cx.scene.set_position(node, [x as f32, y as f32])?;
        cx.scene.set_tint(node, [r, g, b])?;
        particles.push(Particle {
            node,
            x,
            y,
            scale_x,
            direction: demo.random() * TAU,
            turn: demo.random() - 0.8,
            speed: (2. + demo.random() * 2.) * 0.2,
            offset: demo.random() * 100.,
        });
        cx.scene.add_child(group, node)?;
    }
    let mut time = 0.;
    demo.on_tick(cx, move |cx, _| {
        for p in &mut particles {
            let scale_y = 0.95 + (time + p.offset).sin() * 0.05;
            p.direction += p.turn * 0.01;
            let distance = p.speed * scale_y;
            p.x = wrap(p.x + p.direction.sin() * distance, width);
            p.y = wrap(p.y + p.direction.cos() * distance, height);
            cx.scene.set_scale(p.node, [p.scale_x, scale_y as f32])?;
            cx.scene.set_position(p.node, [p.x as f32, p.y as f32])?;
            cx.scene.set_rotation(p.node, (PI - p.direction) as f32)?;
        }
        time += 0.1;
        Ok(())
    });
    Ok(())
}

fn wrap(position: f64, extent: f64) -> f64 {
    const PAD: f64 = 100.;
    if position < -PAD {
        position + extent + 2. * PAD
    } else if position > extent + PAD {
        position - extent - 2. * PAD
    } else {
        position
    }
}

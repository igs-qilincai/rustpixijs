// Ported from PixiJS v8.24.0 examples/animated-sprite_particles.ts.

use std::rc::Rc;

use rpixi::app::{AnimatedSprite, Context};
use rpixi::assets::Spritesheet;
use rpixi_core::math::Point;
use rpixi_core::scene::Sprite;

use crate::demo::{Demo, DemoApp, DemoResult};

pub const DEMO: Demo = Demo::new("animated-sprite_particles", start);

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    let load = cx
        .app
        .assets
        .load::<Rc<Spritesheet>>("https://pixijs.com/assets/spritesheet/mc.json");
    let app = demo.clone();
    demo.wait_for(cx, load, move |cx, _| {
        let names = (1..=26).map(|i| format!("Explosion_Sequence_A {i}.png"));
        let frames = cx.app.assets.animation_frames(names)?;
        let screen = app.screen();
        for _ in 0..50 {
            let mut sprite = AnimatedSprite::new(cx.scene, frames.clone());
            let node = sprite.node();
            let x = app.random() * f64::from(screen.width);
            let y = app.random() * f64::from(screen.height);
            cx.scene.set_position(node, [x as f32, y as f32])?;
            cx.scene
                .view_mut::<Sprite>(node)
                .ok_or("expected a sprite")?
                .set_anchor(Point::splat(0.5));
            cx.scene
                .set_rotation(node, (app.random() * std::f64::consts::PI) as f32)?;
            cx.scene
                .set_scale(node, Point::splat((0.75 + app.random() * 0.5) as f32))?;
            sprite.goto_and_play(
                cx.scene,
                (app.random() * sprite.total_frames() as f64) as usize,
            )?;
            cx.app.animations.insert(sprite);
            cx.scene.add_child(app.stage(), node)?;
        }
        Ok(())
    });
    Ok(())
}

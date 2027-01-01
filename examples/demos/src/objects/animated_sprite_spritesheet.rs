// Ported from PixiJS v8.24.0 examples/animated-sprite_spritesheet.ts.

use std::rc::Rc;

use rpixi::app::{AnimatedSprite, Context, UpdatePriority};
use rpixi::assets::Spritesheet;
use rpixi_core::math::Point;
use rpixi_core::scene::Sprite;

use crate::demo::{Demo, DemoApp, DemoResult, Setup};

pub const DEMO: Demo = Demo::new("animated-sprite_spritesheet", start).with_setup(Setup {
    background: "#1099bb",
    ..Setup::DEFAULT
});

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    let load = cx
        .app
        .assets
        .load::<Rc<Spritesheet>>("https://pixijs.com/assets/spritesheet/fighter.json");
    let app = demo.clone();
    demo.wait_for(cx, load, move |cx, _| {
        let names = (0..30).map(|i| format!("rollSequence00{i:02}.png"));
        let frames = cx.app.assets.animation_frames(names)?;
        let mut fighter = AnimatedSprite::new(cx.scene, frames);
        let node = fighter.node();
        let screen = app.screen();
        cx.scene
            .set_position(node, [screen.width * 0.5, screen.height * 0.5])?;
        cx.scene
            .view_mut::<Sprite>(node)
            .ok_or("expected a sprite")?
            .set_anchor(Point::splat(0.5));
        fighter.animation_speed = 0.5;
        fighter.play();
        cx.scene.add_child(app.stage(), node)?;

        let mut rotation = 0.0_f64;
        app.on_tick(cx, move |cx, _| {
            rotation += 0.01;
            cx.scene.set_rotation(node, rotation as f32)?;
            Ok(())
        });
        // The original starts its application before loading. Its shared ticker runs after the
        // application's draw. For several stages the harness defers the draw until all have updated.
        let priority = if cx.scene.parent(app.stage()).is_some() {
            UpdatePriority::NORMAL
        } else {
            UpdatePriority::UTILITY
        };
        app.on_tick_with(cx, priority, move |cx, tick| {
            fighter.update(cx.scene, tick.delta_time);
            Ok(())
        });
        Ok(())
    });
    Ok(())
}

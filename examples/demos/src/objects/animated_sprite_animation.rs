// Ported from PixiJS v8.24.0 examples/animated-sprite_animation.ts.

use std::rc::Rc;

use rpixi::app::{AnimatedSpriteOptions, AnimationFrames, Context, FrameObject};
use rpixi::assets::{AssetError, Spritesheet};
use rpixi_core::math::Point;
use rpixi_core::scene::Sprite;

use crate::demo::{Demo, DemoApp, DemoResult};

pub const DEMO: Demo = Demo::new("animated-sprite_animation", start);

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    let load = cx
        .app
        .assets
        .load("https://pixijs.com/assets/spritesheet/0123456789.json");
    let app = demo.clone();
    demo.wait_for(cx, load, move |cx, sheet: Rc<Spritesheet>| {
        let mut digits = Vec::new();
        for i in 0..10 {
            let name = format!("0123456789 {i}.ase");
            let texture = sheet
                .texture(&name)
                .ok_or_else(|| AssetError::Missing(name.clone()))?;
            let time_ms = sheet
                .data()
                .frames
                .get(&name)
                .and_then(|frame| frame.duration)
                .ok_or_else(|| AssetError::Missing(format!("duration of {name}")))?;
            digits.push(FrameObject {
                texture: texture.clone(),
                time_ms,
            });
        }
        let frames = AnimationFrames::timed(digits)?;
        let screen = app.screen();
        for (side, animation_speed) in [(-1.0, 0.5), (1.0, 1.0)] {
            let options = AnimatedSpriteOptions {
                animation_speed,
                auto_play: true,
                ..Default::default()
            };
            let node = cx.animated_sprite(frames.clone(), options);
            cx.scene
                .view_mut::<Sprite>(node)
                .ok_or("expected a sprite")?
                .set_anchor(Point::splat(0.5));
            cx.scene.set_scale(node, Point::splat(4.0))?;
            let x = (screen.width + side * cx.scene.width(node)?) * 0.5;
            cx.scene.set_position(node, [x, screen.height * 0.5])?;
            cx.scene.add_child(app.stage(), node)?;
        }
        Ok(())
    });
    Ok(())
}

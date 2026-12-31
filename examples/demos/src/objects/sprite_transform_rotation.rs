// Ported from PixiJS v8.24.0 examples/sprite_transform_rotation.ts.

use rpixi::app::Context;
use rpixi_core::interface::Texture;
use rpixi_core::math::Point;
use rpixi_core::scene::Sprite;

use crate::demo::{Demo, DemoApp, DemoResult, Setup};

pub const DEMO: Demo = Demo::new("sprite_transform_rotation", start).with_setup(Setup {
    background: "#1099bb",
    ..Setup::DEFAULT
});

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    let texture = cx.app.assets.load("https://pixijs.com/assets/bunny.png");
    let app = demo.clone();
    demo.wait_for(cx, texture, move |cx, texture: Texture| {
        let mut bunny = Sprite::new(texture);
        bunny.set_anchor(Point::splat(0.5));
        let bunny = cx.scene.create(bunny);
        let screen = app.screen();
        cx.scene
            .set_position(bunny, [screen.width / 2.0, screen.height / 2.0])?;
        cx.scene.add_child(app.stage(), bunny)?;

        let mut rotation = 0.0;
        app.on_tick(cx, move |cx, tick| {
            rotation += 0.1 * tick.delta_time;
            cx.scene.set_rotation(bunny, rotation as f32)?;
            Ok(())
        });
        Ok(())
    });
    Ok(())
}

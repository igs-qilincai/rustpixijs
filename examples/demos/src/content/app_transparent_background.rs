// Ported from PixiJS v8.24.0 examples/app_transparent-background.ts (MIT, see THIRD_PARTY_NOTICES.md).

use rpixi::app::Context;
use rpixi_core::interface::Texture;
use rpixi_core::math::Point;
use rpixi_core::scene::Sprite;

use crate::demo::{Demo, DemoApp, DemoResult, Setup};

pub const DEMO: Demo = Demo::new("app_transparent-background", start).with_setup(Setup {
    background_alpha: 0.,
    ..Setup::DEFAULT
});

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    let loading = cx
        .app
        .assets
        .load::<Texture>("https://pixijs.com/assets/bunny.png");
    let screen = demo.screen();
    let app = demo.clone();
    demo.wait_for(cx, loading, move |cx, texture| {
        let mut bunny = Sprite::new(texture);
        bunny.set_anchor(Point::splat(0.5));
        let bunny = cx.scene.create(bunny);
        cx.scene
            .set_position(bunny, [screen.width * 0.5, screen.height * 0.5])?;
        cx.scene.add_child(cx.app.stage(), bunny)?;
        let mut rotation = 0.0_f64;
        app.on_tick(cx, move |cx, _| {
            rotation += 0.1;
            cx.scene.set_rotation(bunny, rotation as f32)?;
            Ok(())
        });
        Ok(())
    });
    Ok(())
}

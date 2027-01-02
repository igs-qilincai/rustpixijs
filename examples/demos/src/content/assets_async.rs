// Ported from PixiJS v8.24.0 examples/assets_async.ts (MIT, see THIRD_PARTY_NOTICES.md).

use rpixi::app::Context;
use rpixi_core::interface::Texture;
use rpixi_core::math::Point;
use rpixi_core::scene::Sprite;

use crate::demo::{Demo, DemoApp, DemoResult, Setup};

pub const DEMO: Demo = Demo::new("assets_async", start).with_setup(Setup {
    background: "#1099bb",
    ..Setup::DEFAULT
});

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    let assets = cx.app.assets.clone();
    let loading = async move {
        assets
            .load::<Texture>("https://pixijs.com/assets/bunny.png")
            .await
    };
    let screen = demo.screen();

    demo.wait_for(cx, loading, move |cx, texture| {
        let mut bunny = Sprite::new(texture);
        bunny.set_anchor(Point::splat(0.5));
        let bunny = cx.scene.create(bunny);
        cx.scene
            .set_position(bunny, [screen.width * 0.5, screen.height * 0.5])?;
        cx.scene.add_child(cx.app.stage(), bunny)?;

        Ok(())
    });
    Ok(())
}

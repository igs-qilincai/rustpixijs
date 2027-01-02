// Ported from PixiJS v8.24.0 examples/assets_multi-loading.ts (MIT, see THIRD_PARTY_NOTICES.md).

use rpixi::app::Context;
use rpixi::assets::LoadOptions;
use rpixi_core::interface::Texture;
use rpixi_core::math::Point;
use rpixi_core::scene::Sprite;

use crate::demo::{Demo, DemoApp, DemoResult, Setup};

pub const DEMO: Demo = Demo::new("assets_multi-loading", start).with_setup(Setup {
    background: "#1099bb",
    ..Setup::DEFAULT
});

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    let assets = &cx.app.assets;
    if !assets.is_added("flowerTop") {
        assets.add(("flowerTop", "https://pixijs.com/assets/flowerTop.png"));
        assets.add(("eggHead", "https://pixijs.com/assets/eggHead.png"));
    }
    let loading = assets.load_all(["flowerTop", "eggHead"], LoadOptions::default());
    let screen = demo.screen();
    demo.wait_for(cx, loading, move |cx, textures| {
        for (name, x) in [("flowerTop", 0.25), ("eggHead", 0.75)] {
            let mut sprite = Sprite::new(textures.get::<Texture>(name)?);
            sprite.set_anchor(Point::splat(0.5));
            let node = cx.scene.create(sprite);
            cx.scene
                .set_position(node, [screen.width * x, screen.height * 0.5])?;
            cx.scene.add_child(cx.app.stage(), node)?;
        }
        Ok(())
    });
    Ok(())
}

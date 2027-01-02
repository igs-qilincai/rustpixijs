// Ported from PixiJS v8.24.0 examples/assets_background-loading.ts (MIT, see THIRD_PARTY_NOTICES.md).

use rpixi::app::Context;
use rpixi::events::{EventType, SceneEvents};
use rpixi_core::interface::{EventMode, Texture};
use rpixi_core::math::Point;
use rpixi_core::scene::Sprite;

use crate::demo::{Demo, DemoApp, DemoResult, Setup};

pub const DEMO: Demo = Demo::new("assets_background-loading", start).with_setup(Setup {
    background: "#1099bb",
    ..Setup::DEFAULT
});

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    let assets = &cx.app.assets;
    if !assets.is_added("flowerTop") {
        assets.add(("flowerTop", "https://pixijs.com/assets/flowerTop.png"));
        assets.add(("eggHead", "https://pixijs.com/assets/eggHead.png"));
    }
    assets.background_load(["flowerTop", "eggHead"]);
    let first = assets.load::<Texture>("eggHead");
    let app = demo.clone();
    demo.wait_for(cx, first, move |cx, texture| {
        let mut character = Sprite::new(texture);
        character.set_anchor(Point::splat(0.5));
        let node = cx.scene.create(character);
        let screen = app.screen();
        cx.scene
            .set_position(node, [screen.width * 0.5, screen.height * 0.5])?;
        cx.scene.set_event_mode(node, EventMode::Static)?;
        cx.scene.set_cursor(node, "pointer")?;
        cx.scene.add_child(app.stage(), node)?;

        let mut egg = true;
        let copy = app.clone();
        app.on_event(cx, node, EventType::PointerTap, move |cx, _| {
            egg = !egg;
            let next = cx
                .app
                .assets
                .load::<Texture>(if egg { "eggHead" } else { "flowerTop" });
            copy.wait_for(cx, next, move |cx, texture| {
                let sprite = cx
                    .scene
                    .view_mut::<Sprite>(node)
                    .ok_or("missing character")?;
                sprite.set_texture(texture);
                Ok(())
            });
            Ok(())
        })?;
        Ok(())
    });
    Ok(())
}

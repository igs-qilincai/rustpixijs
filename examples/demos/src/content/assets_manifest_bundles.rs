// Ported from PixiJS v8.24.0 examples/assets_manifest_bundles.ts (MIT, see THIRD_PARTY_NOTICES.md).

use rpixi::app::Context;
use rpixi::assets::{AssetsBundle, AssetsManifest, AssetsOptions, LoadOptions};
use rpixi::events::{EventType, SceneEvents};
use rpixi_core::interface::{EventMode, Texture};
use rpixi_core::math::Point;
use rpixi_core::scene::Sprite;

use crate::demo::{Demo, DemoApp, DemoResult, Setup};

pub const DEMO: Demo = Demo::new("assets_manifest_bundles", start).with_setup(Setup {
    background: "#1099bb",
    ..Setup::DEFAULT
});

const FLOWER: &str = "https://pixijs.com/assets/flowerTop.png";
const EGG: &str = "https://pixijs.com/assets/eggHead.png";

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    // Copies share one asset resolver. Only the first initializes it.
    if cx.app.assets.is_added("flowerTop") {
        show(cx, demo, true);
        return Ok(());
    }
    let manifest = AssetsManifest {
        bundles: vec![
            AssetsBundle::new("load-screen", [("flowerTop", FLOWER)]),
            AssetsBundle::new("game-screen", [("eggHead", EGG)]),
        ],
    };
    let ready = cx.app.assets.init(AssetsOptions {
        manifest: Some(manifest.into()),
        ..AssetsOptions::default()
    });
    let app = demo.clone();
    demo.wait_for(cx, ready, move |cx, ()| {
        cx.app
            .assets
            .background_load_bundles(["load-screen", "game-screen"]);
        show(cx, &app, true);
        Ok(())
    });
    Ok(())
}

fn show(cx: &mut Context<'_>, demo: &DemoApp, first: bool) {
    let (bundle, name) = if first {
        ("load-screen", "flowerTop")
    } else {
        ("game-screen", "eggHead")
    };
    let loading = cx.app.assets.load_bundle(bundle, LoadOptions::default());
    let app = demo.clone();
    demo.wait_for(cx, loading, move |cx, assets| {
        let mut icon = Sprite::new(assets.get::<Texture>(name)?);
        icon.set_anchor(Point::splat(0.5));
        let node = cx.scene.create(icon);
        let screen = app.screen();
        cx.scene
            .set_position(node, [screen.width * 0.5, screen.height * 0.5])?;
        cx.scene.add_child(app.stage(), node)?;
        cx.scene.set_event_mode(node, EventMode::Static)?;
        cx.scene.set_cursor(node, "pointer")?;

        let copy = app.clone();
        app.on_event(cx, node, EventType::PointerTap, move |cx, _| {
            cx.scene.destroy(node)?;
            show(cx, &copy, !first);
            Ok(())
        })?;
        Ok(())
    });
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use crate::player::input::InputKind;
    use crate::player::tests::{event, open, step};
    use rpixi_core::interface::{CapturedImage, NodeId};
    use rpixi_render::encode_png;
    use std::cell::Cell;

    thread_local! {
        static FIRST:Cell<Option<NodeId>>=const{Cell::new(None)};
    }

    #[test]
    fn two_taps_recreate_the_icon_with_the_first_texture_from_cache() {
        fn with_files(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
            if FIRST.get().is_none() {
                FIRST.set(Some(demo.stage()));
                for (name, color) in [(FLOWER, [255, 0, 0, 255]), (EGG, [0, 255, 0, 255])] {
                    let png = encode_png(&CapturedImage {
                        width: 2,
                        height: 2,
                        pixels: color.repeat(4),
                    })?;
                    cx.app.assets.add_file(name, png);
                }
            }
            start(cx, demo)
        }

        for copies in [1, 4] {
            let tap = |number| event(number, InputKind::Tap, Some([400., 300.]));
            let mut player = open(with_files, copies, vec![tap(2), tap(3)]);
            let stage = FIRST.take().unwrap();
            let mut last = None;
            for (step_number, alias) in [(1, "flowerTop"), (2, "eggHead"), (3, "flowerTop")] {
                step(&mut player, step_number);
                let cx = player.app().context();
                let &[node] = cx.scene.children(stage) else {
                    panic!("expected one icon")
                };
                assert_ne!(last, Some(node));
                let cached = cx.app.assets.get::<Texture>(alias).unwrap();
                let icon = cx.scene.view::<Sprite>(node).unwrap();
                assert!(icon.texture().unwrap().same_as(&cached));
                last = Some(node);
            }
        }
    }
}

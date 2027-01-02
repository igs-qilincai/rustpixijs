// Ported from PixiJS v8.24.0 examples/sprite_gif_animation_loading.ts (MIT, see THIRD_PARTY_NOTICES.md).
use std::rc::Rc;

use rpixi::app::{AnimatedSpriteOptions, Context};
use rpixi::assets::GifSource;
use rpixi_core::math::Point;
use rpixi_core::scene::Sprite;

use crate::demo::{Demo, DemoApp, DemoResult, Setup};

pub const DEMO: Demo = Demo::new("sprite_gif_animation_loading", start).with_setup(Setup {
    background: "#1099bb",
    ..Setup::DEFAULT
});

const FILE: &str = "pixijs-site/static/assets/chew.gif";

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    let gif = cx
        .app
        .assets
        .load::<Rc<GifSource>>(DemoApp::reference(FILE));
    let app = demo.clone();
    demo.wait_for(cx, gif, move |cx, source| build(cx, &app, source));
    Ok(())
}

fn build(cx: &mut Context<'_>, demo: &DemoApp, source: Rc<GifSource>) -> DemoResult {
    let node = cx.gif_sprite(
        source,
        AnimatedSpriteOptions {
            auto_play: true,
            ..Default::default()
        },
    )?;
    cx.scene
        .view_mut::<Sprite>(node)
        .ok_or("missing GIF sprite")?
        .set_anchor(Point::splat(0.5));
    let screen = demo.screen();
    cx.scene
        .set_position(node, [screen.width / 2., screen.height / 2.])?;
    cx.scene.add_child(demo.stage(), node)?;
    Ok(())
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[test]
fn the_local_gif_stays_centered_and_follows_the_player_clock_when_supplied() {
    use crate::player::tests::{open, step};

    fn path() -> std::path::PathBuf {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../reference")
            .join(FILE)
    }
    if !path().try_exists().unwrap() {
        return;
    }
    let setup = |cx: &mut Context<'_>, demo: &DemoApp| {
        let file = std::fs::read(path()).unwrap();
        let source = GifSource::from_bytes(&mut cx.scene.textures, &file).unwrap();
        build(cx, demo, Rc::new(source)).unwrap();
        let id = cx.scene.children(demo.stage())[0];
        let mut count = 0;
        demo.on_tick(cx, move |cx, _| {
            count += 1;
            // This file loops after 20 frames of 80 ms, or 96 player ticks.
            let frame = match count % 96 {
                1 => 0,
                30 => 6,
                60 => 12,
                _ => return Ok(()),
            };
            let gif = cx.app.animations.gif(id).unwrap();
            let sprite = cx.scene.view::<Sprite>(id).unwrap();
            assert_eq!(cx.scene.position(id), Point::new(400., 300.));
            assert_eq!(sprite.anchor(), Point::splat(0.5));
            assert_eq!(gif.current_frame(), frame);
            assert!(
                sprite
                    .texture()
                    .unwrap()
                    .same_as(&gif.source().textures()[frame])
            );
            Ok(())
        });
        Ok(())
    };
    let mut player = open(setup, 1, Vec::new());
    for n in 1..=192 {
        step(&mut player, n);
        assert!(player.has_drawn());
    }
}

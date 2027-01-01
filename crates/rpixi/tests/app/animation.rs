// The shared ticker cases from PixiJS v8.24.0 src/scene/sprite-animated/__tests__/AnimatedSprite.test.ts
// (MIT, see THIRD_PARTY_NOTICES.md), with an injected clock and tests of spritesheets and device recovery.

use rpixi::app::{
    AnimatedSpriteOptions, AnimationFrames, Context, FrameObject, Ticker, UpdatePriority,
};
use rpixi::assets::{Asset, AssetError, Spritesheet, SpritesheetData};
use rpixi_core::interface::{NodeId, Texture, TextureDescriptor};
use rpixi_core::scene::Sprite;
use rpixi_render::wgpu::Backends;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

use crate::device::Device;
use crate::drawing::{on_all_backends, rows};
use crate::support::{Log, Stand};

fn create(cx: &mut Context<'_>) -> NodeId {
    let textures = [[255, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255]].map(|color| {
        Texture::from(
            cx.scene
                .textures
                .create(TextureDescriptor::new(1, 1), color.to_vec())
                .unwrap(),
        )
    });
    let options = AnimatedSpriteOptions {
        auto_play: true,
        ..Default::default()
    };
    let node = cx.animated_sprite(AnimationFrames::new(textures).unwrap(), options);
    cx.scene.add_child(cx.app.stage(), node).unwrap();
    node
}

#[test]
fn animations_run_at_high_priority_before_other_high_callbacks_and_drawing() {
    let mut stand = Stand::new();
    let log = Log::default();
    stand.app.with(|cx| {
        let node = create(cx);
        let sink = log.clone();
        cx.app
            .animations
            .get_mut(node)
            .unwrap()
            .on_frame_change(move |_, _, i| sink.add(("change", i)));
        assert_eq!(cx.app.ticker.count(), 0);
        for (priority, name) in [
            (UpdatePriority::INTERACTION, "before"),
            (UpdatePriority::HIGH, "high"),
            (UpdatePriority::NORMAL, "normal"),
        ] {
            let sink = log.clone();
            cx.app.ticker.add_with(priority, move |cx, _| {
                let sprite = cx.app.animations.get(node).unwrap();
                let current = sprite.current_frame();
                let texture = cx.scene.view::<Sprite>(node).unwrap().texture().unwrap();
                assert!(texture.same_as(&sprite.textures()[current]));
                sink.add((name, current));
            });
        }
    });
    assert!(stand.step(20.0).is_presented);
    assert_eq!(
        log.take(),
        [("before", 0), ("change", 1), ("high", 1), ("normal", 1)]
    );
}

#[test]
fn auto_update_can_be_disabled_and_resumed_and_a_new_ticker_takes_over() {
    let mut stand = Stand::new();
    let node = stand.app.with(create);
    let frame = |stand: &mut Stand| {
        stand
            .app
            .context()
            .app
            .animations
            .get(node)
            .unwrap()
            .current_frame()
    };
    stand
        .app
        .with(|cx| cx.app.animations.get_mut(node).unwrap().auto_update = false);
    stand.step(20.0);
    assert_eq!(frame(&mut stand), 0);
    stand.app.with(|cx| {
        let sprite = cx.app.animations.get_mut(node).unwrap();
        sprite.update(cx.scene, 1.0);
        sprite.auto_update = true;
        let mut replacement = Ticker::new(std::rc::Rc::new(stand.clock.clone()));
        replacement.start();
        cx.app.ticker = replacement;
    });
    assert_eq!(frame(&mut stand), 1);
    stand.step(20.0);
    assert_eq!(frame(&mut stand), 2);
    let sprite = stand.app.context().app.animations.remove(node).unwrap();
    stand.step(20.0);
    assert_eq!(sprite.current_frame(), 2);
    stand.app.with(|cx| {
        assert!(cx.app.animations.get(node).is_none());
        sprite.destroy(cx.scene, true).unwrap();
        assert!(!cx.scene.contains(node));
    });
}

#[test]
fn a_single_play_completes_once_and_can_rewind_from_the_callback() {
    let mut stand = Stand::new();
    let log = Log::default();
    let node = stand.app.with(|cx| {
        let node = create(cx);
        let sprite = cx.app.animations.get_mut(node).unwrap();
        sprite.animation_speed = 0.5;
        sprite.looping = false;
        let sink = log.clone();
        sprite.on_frame_change(move |_, _, frame| sink.add(Some(frame)));
        let sink = log.clone();
        sprite.on_complete(move |sprite, scene| {
            assert!(!sprite.playing());
            assert!(
                scene
                    .view::<Sprite>(sprite.node())
                    .unwrap()
                    .texture()
                    .unwrap()
                    .same_as(&sprite.textures()[2])
            );
            sink.add(None);
            sprite.goto_and_stop(scene, 0).unwrap();
        });
        node
    });
    for _ in 0..10 {
        stand.step(20.0);
    }
    assert_eq!(log.take(), [Some(1), Some(2), None, Some(0)]);
    stand.app.context().scene.destroy(node).unwrap();
    stand.step(20.0);
    assert!(stand.app.context().app.animations.get(node).is_none());
}

#[test]
fn a_callback_can_destroy_its_own_node_or_another_animation_in_the_same_tick() {
    let mut stand = Stand::new();
    let (one, two) = stand.app.with(|cx| {
        let one = create(cx);
        let two = create(cx);
        cx.app
            .animations
            .get_mut(one)
            .unwrap()
            .on_frame_change(move |_, scene, _| {
                scene.destroy(one).unwrap();
                scene.destroy(two).unwrap();
            });
        cx.app
            .animations
            .get_mut(two)
            .unwrap()
            .on_frame_change(|_, _, _| panic!("destroyed"));
        (one, two)
    });
    stand.step(20.0);
    let cx = stand.app.context();
    assert!(cx.app.animations.get(one).is_none());
    assert!(cx.app.animations.get(two).is_none());
}

#[test]
fn spritesheet_named_sequences_cached_names_and_frame_durations() {
    let mut stand = Stand::new();
    let mut cx = stand.app.context();
    let data = SpritesheetData::from_json(&serde_json::json!({
        "frames":{
            "left":{"frame":{"x":0,"y":0,"w":1,"h":1},"duration":125},
            "right":{"frame":{"x":1,"y":0,"w":1,"h":1},"duration":250}
        },
        "animations":{"walk":["right","left","right"]}
    }))
    .unwrap();
    let source = cx
        .scene
        .textures
        .create(TextureDescriptor::new(2, 1), vec![255; 8])
        .unwrap();
    let sheet = Spritesheet::new(&Texture::from(source), data, &mut cx.scene.textures).unwrap();
    let frames = AnimationFrames::new(sheet.animation("walk").unwrap()).unwrap();
    for (name, texture) in sheet.textures() {
        cx.app.assets.set(name, &Asset::Texture(texture.clone()));
    }
    let names = ["right", "left", "right"];
    let by_name = cx.app.assets.animation_frames(names).unwrap();
    assert!(
        frames
            .textures()
            .iter()
            .zip(by_name.textures())
            .all(|(a, b)| a.same_as(b))
    );
    assert!(
        matches!(cx.app.assets.animation_frames(["left","absent"]),Err(AssetError::Missing(name)) if name == "absent")
    );
    let timed = AnimationFrames::timed(names.map(|name| FrameObject {
        texture: sheet.texture(name).unwrap().clone(),
        time_ms: sheet.data().frames[name].duration.unwrap(),
    }))
    .unwrap();
    assert_eq!(timed.durations_ms(), Some([250.0, 125.0, 250.0].as_slice()));
    let node = cx.animated_sprite(timed, Default::default());
    let sprite = cx.app.animations.get_mut(node).unwrap();
    sprite.play();
    sprite.update(cx.scene, 15.0);
    assert!(
        cx.scene
            .view::<Sprite>(node)
            .unwrap()
            .texture()
            .unwrap()
            .same_as(sheet.texture("left").unwrap())
    );
}

async fn an_animation_keeps_its_frame_and_can_still_change_texture_on_a_new_device(
    backends: Backends,
) {
    let mut device = Device::new(backends).await;
    let node = device.app.with(|cx| {
        let node = create(cx);
        let sprite = cx.app.animations.get_mut(node).unwrap();
        sprite.auto_update = false;
        sprite.update(cx.scene, 1.0);
        node
    });
    assert_eq!(rows(&device.picture(node, 1, 1).await.unwrap()), ["G"]);
    device.lose();
    device.notice_loss().await;
    device.recover().await;
    assert_eq!(rows(&device.picture(node, 1, 1).await.unwrap()), ["G"]);
    device.app.with(|cx| {
        cx.app
            .animations
            .get_mut(node)
            .unwrap()
            .update(cx.scene, 1.0)
    });
    assert_eq!(rows(&device.picture(node, 1, 1).await.unwrap()), ["B"]);
}

on_all_backends!(an_animation_keeps_its_frame_and_can_still_change_texture_on_a_new_device);

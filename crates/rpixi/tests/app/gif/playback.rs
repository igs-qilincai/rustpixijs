// Ported from PixiJS v8.24.0 src/gif/__tests__/GifSprite.test.ts
// (MIT, see THIRD_PARTY_NOTICES.md).

use std::rc::Rc;

use rpixi::app::{AnimatedSpriteOptions, AnimationError, GifSprite, PrepareItem, UpdatePriority};
use rpixi::assets::GifSource;
use rpixi_core::math::Point;
use rpixi_core::scene::{Scene, Sprite};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

use crate::gif_fixture::patches;
use crate::support::{Log, Stand};

fn source(scene: &mut Scene) -> Rc<GifSource> {
    Rc::new(GifSource::from_bytes(&mut scene.textures, &patches()).unwrap())
}

fn shown(scene: &Scene, gif: &GifSprite, expected: usize) {
    assert_eq!(gif.current_frame(), expected);
    let texture = scene.view::<Sprite>(gif.node()).unwrap().texture().unwrap();
    assert!(texture.same_as(&gif.source().textures()[expected]));
}

#[test]
fn construction_position_seeking_and_change_notification() {
    let mut scene = Scene::new();
    let source = source(&mut scene);
    let mut gif = GifSprite::new(&mut scene, source.clone()).unwrap();
    assert!(gif.playing());
    assert!(gif.options.auto_update && gif.options.looping);
    assert_eq!((gif.duration_ms(), gif.total_frames()), (200., 5));
    shown(&scene, &gif, 0);
    scene.set_position(gif.node(), [100., 200.]).unwrap();
    let changes = Log::default();
    let frames = changes.clone();
    gif.on_frame_change(move |frame| frames.add(frame));
    gif.set_current_frame(&mut scene, 1).unwrap();
    gif.set_current_frame(&mut scene, 1).unwrap();
    for index in [gif.total_frames(), usize::MAX] {
        assert_eq!(
            gif.set_current_frame(&mut scene, index),
            Err(AnimationError::InvalidFrame {
                frame: index,
                total: 5
            })
        );
    }
    shown(&scene, &gif, 1);
    assert_eq!(gif.progress(), 0.2);
    assert_eq!(scene.position(gif.node()), Point::new(100., 200.));
    assert_eq!(changes.take(), [1]);
    let node = gif.node();
    gif.destroy(&mut scene, false).unwrap();
    assert!(!scene.contains(node));
    assert_eq!((source.duration_ms(), source.total_frames()), (200., 5));
    source.destroy(&mut scene.textures);
    assert_eq!((source.duration_ms(), source.total_frames()), (0., 0));
}

#[test]
fn cloning_starts_from_the_initial_play_state_and_shares_only_the_source_and_callbacks() {
    let mut scene = Scene::new();
    let source = source(&mut scene);
    let mut gif = GifSprite::new(&mut scene, source.clone()).unwrap();
    gif.play();
    gif.play();
    assert!(gif.playing());
    gif.stop();
    gif.stop();
    assert!(!gif.playing());
    gif.set_current_frame(&mut scene, 2).unwrap();
    gif.update(&mut scene, 2.);
    let clone = gif.clone_in(&mut scene).unwrap();
    assert!(clone.playing());
    assert_ne!(gif.node(), clone.node());
    assert!(Rc::ptr_eq(gif.source(), clone.source()));
    assert_eq!(clone.total_frames(), gif.total_frames());
    assert_eq!(clone.duration_ms(), gif.duration_ms());
    shown(&scene, &gif, 2);
    shown(&scene, &clone, 0);
    gif.destroy(&mut scene, false).unwrap();
    clone.destroy(&mut scene, true).unwrap();
    assert_eq!((source.duration_ms(), source.total_frames()), (0., 0));
    assert!(scene.textures.is_empty());
    assert!(matches!(
        GifSprite::new(&mut scene, source),
        Err(AnimationError::Empty)
    ));
}

#[test]
fn clones_honor_manual_playback_speed_and_callback_order_even_across_whole_cycles() {
    let mut scene = Scene::new();
    let source = source(&mut scene);
    let options = AnimatedSpriteOptions {
        auto_play: false,
        looping: false,
        auto_update: false,
        animation_speed: 0.5,
        ..Default::default()
    };
    let mut original = GifSprite::with_options(&mut scene, source, options).unwrap();
    let events = Log::default();
    let sink = events.clone();
    original.on_frame_change(move |index| sink.add(("change", index)));
    let sink = events.clone();
    original.on_complete(move || sink.add(("done", 0)));
    let sink = events.clone();
    original.on_loop(move || sink.add(("loop", 0)));
    let mut clone = original.clone_in(&mut scene).unwrap();
    assert!(!clone.options.auto_update && !clone.options.auto_play && !clone.playing());
    assert!(!clone.options.looping);
    assert_eq!(clone.options.animation_speed, 0.5);
    clone.play();
    clone.update(&mut scene, 6.);
    shown(&scene, &clone, 1);
    assert_eq!(clone.progress(), 0.25);
    clone.update(&mut scene, 18.);
    shown(&scene, &clone, 4);
    assert!(!clone.playing());
    assert_eq!(clone.progress(), 1.);
    assert_eq!(events.take(), [("change", 1), ("change", 4), ("done", 0)]);
    clone.play();
    assert_eq!(clone.progress(), 0.);
    clone.update(&mut scene, 3.);
    shown(&scene, &clone, 0);
    assert_eq!(events.take(), [("change", 0)]);
    clone.options.looping = true;
    clone.update(&mut scene, 48.);
    assert_eq!(events.take(), [("loop", 0)]);
    clone.update(&mut scene, 20.4);
    clone.update(&mut scene, 6.);
    assert_eq!(events.take(), [("change", 4), ("change", 1), ("loop", 0)]);
    shown(&scene, &original, 0);
    assert!(!original.playing());
    clone.destroy(&mut scene, true).unwrap();
    assert!(matches!(
        original.clone_in(&mut scene),
        Err(AnimationError::Empty)
    ));
    assert_eq!(
        original.set_current_frame(&mut scene, 0),
        Err(AnimationError::Empty)
    );
    assert!(!original.playing());
}

#[test]
fn registration_prepares_all_frames_advances_once_at_high_priority_and_stops_on_destroy() {
    let mut stand = Stand::new();
    let changes = Log::default();
    let node = stand.app.with(|cx| {
        let source = source(cx.scene);
        let node = cx
            .gif_sprite(
                source.clone(),
                AnimatedSpriteOptions {
                    auto_play: true,
                    ..Default::default()
                },
            )
            .unwrap();
        cx.scene.add_child(cx.app.stage(), node).unwrap();
        assert!(cx.app.animations.remove(node).is_none());
        let gif = cx.app.animations.gif_mut(node).unwrap();
        gif.play();
        gif.play();
        let sink = changes.clone();
        gif.on_frame_change(move |i| sink.add(("frame", i)));
        assert_eq!(cx.app.ticker.count(), 0);
        let sink = changes.clone();
        cx.app.ticker.add_with(UpdatePriority::HIGH, move |cx, _| {
            if let Some(gif) = cx.app.animations.gif(node) {
                sink.add(("high", gif.current_frame()));
            }
        });
        let mut prepare = cx.prepare();
        prepare.add(node);
        assert_eq!(prepare.queue().len(), 5);
        for (item, texture) in prepare.queue().iter().zip(source.textures()) {
            assert!(matches!(item, PrepareItem::Texture(id) if *id == texture.source()));
        }
        node
    });
    stand.step(50.);
    assert_eq!(changes.take(), [("frame", 1), ("high", 1)]);
    stand
        .app
        .with(|cx| cx.app.animations.gif_mut(node).unwrap().options.auto_update = false);
    stand.step(50.);
    assert_eq!(changes.take(), [("high", 1)]);
    stand.app.with(|cx| {
        let gif = cx.app.animations.gif_mut(node).unwrap();
        gif.options.auto_update = true;
        gif.stop();
    });
    stand.step(50.);
    assert_eq!(changes.take(), [("high", 1)]);
    stand
        .app
        .with(|cx| cx.app.animations.gif_mut(node).unwrap().play());
    stand.step(50.);
    assert_eq!(changes.take(), [("frame", 3), ("high", 3)]);
    stand.app.with(|cx| {
        assert_eq!(cx.app.ticker.count(), 1);
        let gif = cx.app.animations.remove_gif(node).unwrap();
        assert!(gif.playing());
        gif.destroy(cx.scene, true).unwrap();
        assert_eq!(cx.app.ticker.count(), 1);
    });
    stand.step(50.);
    assert!(changes.take().is_empty());
    stand
        .app
        .with(|cx| assert!(cx.app.animations.gif(node).is_none()));
}

#[test]
fn unloading_drops_even_paused_registrations_on_the_next_tick() {
    let mut stand = Stand::new();
    let node = stand.app.with(|cx| {
        let source = source(cx.scene);
        let gif = GifSprite::with_options(
            cx.scene,
            source.clone(),
            AnimatedSpriteOptions {
                auto_update: false,
                ..Default::default()
            },
        )
        .unwrap();
        let node = cx.app.animations.insert_gif(gif);
        cx.scene.add_child(cx.app.stage(), node).unwrap();
        source.destroy(&mut cx.scene.textures);
        assert_eq!(
            cx.gif_sprite(source, Default::default()),
            Err(AnimationError::Empty)
        );
        node
    });
    stand.step(50.);
    stand.app.with(|cx| {
        assert!(cx.app.animations.gif(node).is_none());
        assert!(cx.scene.view::<Sprite>(node).unwrap().texture().is_none());
    });
}

#[test]
fn enabling_looping_after_completion_wraps_from_the_end_of_the_final_frame() {
    let mut scene = Scene::new();
    let source = source(&mut scene);
    let mut gif = GifSprite::new(&mut scene, source).unwrap();
    let events = Log::default();
    let sink = events.clone();
    gif.on_frame_change(move |frame| sink.add(("change", frame)));
    let sink = events.clone();
    gif.on_loop(move || sink.add(("loop", 0)));
    gif.options.looping = false;
    gif.update(&mut scene, 12.);
    assert_eq!(events.take(), [("change", 4)]);
    assert!(!gif.playing());
    gif.options.looping = true;
    gif.play();
    assert_eq!(gif.progress(), 1.);
    gif.update(&mut scene, 0.3);
    assert_eq!(events.take(), [("change", 0), ("loop", 0)]);
    shown(&scene, &gif, 0);
    assert_eq!(gif.progress(), 0.025);
}

#[test]
fn texture_ids_from_another_scene_cannot_be_used_or_released() {
    let mut scene = Scene::new();
    let mut other = Scene::new();
    let own = source(&mut scene);
    let foreign = source(&mut other);
    let mut gif = GifSprite::new(&mut scene, own.clone()).unwrap();
    let sentinel = GifSprite::new(&mut other, foreign.clone()).unwrap();
    own.destroy(&mut other.textures);
    assert_eq!(own.total_frames(), 5);
    assert!(matches!(
        gif.clone_in(&mut other),
        Err(AnimationError::Empty)
    ));
    assert_eq!(
        gif.set_current_frame(&mut other, 1),
        Err(AnimationError::Empty)
    );
    gif.update(&mut other, 3.);
    assert!(gif.destroy(&mut other, true).is_err());
    shown(&other, &sentinel, 0);
    for texture in foreign.textures() {
        assert!(other.textures.contains(texture.source()));
    }
    own.destroy(&mut scene.textures);
    assert_eq!(own.total_frames(), 0);
    assert_eq!(foreign.total_frames(), 5);
}

// Based on PixiJS v8.24.0 src/scene/sprite-animated/__tests__/AnimatedSprite.test.ts (MIT, see THIRD_PARTY_NOTICES.md).

use std::cell::{Cell, RefCell};
use std::rc::Rc;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

use super::*;
use crate::interface::{TextureDescriptor, TextureId};
use crate::math::Point;

fn textures(scene: &mut Scene) -> [Texture; 3] {
    [1, 2, 4].map(|width| {
        let id = scene
            .textures
            .create(
                TextureDescriptor::new(width, 1),
                vec![255; 4 * width as usize],
            )
            .unwrap();
        Texture::from(id)
    })
}

fn sprite() -> (Scene, AnimatedSprite) {
    let mut scene = Scene::new();
    let frames = AnimationFrames::new(textures(&mut scene)).unwrap();
    let sprite = AnimatedSprite::new(&mut scene, frames);
    (scene, sprite)
}

fn shown(scene: &Scene, node: NodeId) -> &Texture {
    scene.view::<Sprite>(node).unwrap().texture().unwrap()
}

#[test]
fn defaults_and_sprite_options() {
    let (mut scene, sprite) = sprite();
    assert_eq!(sprite.animation_speed, 1.0);
    assert!(!sprite.playing());
    assert!(sprite.looping && sprite.auto_update && !sprite.update_anchor);
    assert!(matches!(sprite.on_complete, Callback::None));
    assert!(matches!(sprite.on_loop, Callback::None));
    assert!(matches!(sprite.on_frame_change, Callback::None));
    let node = sprite.node();
    scene.set_position(node, Point::new(10.0, 20.0)).unwrap();
    scene.set_alpha(node, 0.5).unwrap();
    assert_eq!(scene.position(node), Point::new(10.0, 20.0));
    assert_eq!(scene.alpha(node), 0.5);
    assert!(shown(&scene, node).same_as(&sprite.textures()[0]));
    let frames = AnimationFrames::new(sprite.textures()).unwrap();
    let options = AnimatedSpriteOptions {
        animation_speed: 0.5,
        auto_play: true,
        looping: false,
        update_anchor: true,
        auto_update: false,
    };
    let mut sprite = AnimatedSprite::with_options(&mut scene, frames, options);
    assert_eq!(sprite.animation_speed, 0.5);
    assert!(sprite.playing() && !sprite.looping && !sprite.auto_update && sprite.update_anchor);
    sprite.auto_update = true;
    sprite.auto_update = false;
    assert!(!sprite.auto_update);
}

#[test]
fn play_and_stop_are_idempotent_and_keep_subframe_time() {
    let (mut scene, mut sprite) = sprite();
    sprite.stop();
    assert!(!sprite.playing());
    sprite.play();
    sprite.update(&mut scene, 0.5);
    sprite.play();
    assert!(sprite.playing());
    sprite.stop();
    sprite.stop();
    sprite.update(&mut scene, 1.0);
    assert_eq!(sprite.current_frame(), 0);
    sprite.play();
    sprite.update(&mut scene, 0.5);
    assert_eq!(sprite.current_frame(), 1);
}

#[test]
fn goto_and_play_seeks_then_finishes_on_the_last_texture() {
    let (mut scene, mut sprite) = sprite();
    sprite.looping = false;
    sprite.animation_speed = 0.5;
    let events = Rc::new(RefCell::new(Vec::new()));
    let sink = events.clone();
    sprite.on_frame_change(move |sprite, scene, frame| {
        assert!(shown(scene, sprite.node()).same_as(&sprite.textures()[frame]));
        sink.borrow_mut().push((Some(frame), sprite.playing()));
    });
    let sink = events.clone();
    sprite.on_complete(move |sprite, scene| {
        assert!(shown(scene, sprite.node()).same_as(&sprite.textures()[2]));
        sink.borrow_mut().push((None, sprite.playing()));
        sprite.clear_on_complete();
    });
    sprite.goto_and_play(&mut scene, 1).unwrap();
    assert!(sprite.playing());
    for _ in 0..4 {
        sprite.update(&mut scene, 1.0);
    }
    sprite.play();
    sprite.update(&mut scene, 2.0);
    assert_eq!(
        *events.borrow(),
        [(Some(1), false), (Some(2), true), (None, false)]
    );
}

#[test]
fn goto_and_stop_reports_only_changes_and_rejects_invalid_indices() {
    let (mut scene, mut sprite) = sprite();
    sprite.play();
    let changes = Rc::new(Cell::new(0));
    let count = changes.clone();
    sprite.on_frame_change(move |sprite, _, frame| {
        assert_eq!(frame, 1);
        assert!(!sprite.playing());
        count.set(count.get() + 1);
    });
    sprite.goto_and_stop(&mut scene, 1).unwrap();
    sprite.goto_and_stop(&mut scene, 1).unwrap();
    assert_eq!(changes.get(), 1);
    for frame in [usize::MAX, 3] {
        let error = Err(AnimationError::InvalidFrame { frame, total: 3 });
        assert_eq!(sprite.set_current_frame(&mut scene, frame), error);
        assert_eq!(sprite.goto_and_play(&mut scene, frame), error);
        assert_eq!(sprite.goto_and_stop(&mut scene, frame), error);
    }
    assert!(!sprite.playing());
    sprite.clear_on_frame_change();
    sprite.set_current_frame(&mut scene, 2).unwrap();
    assert_eq!(sprite.current_frame(), 2);
}

#[test]
fn frame_changes_forward_in_reverse_and_starting_in_the_middle() {
    for (start, speed, ticks, expected) in [
        (0, 0.5, 6, vec![1, 2]),
        (2, -1.0, 3, vec![1, 0]),
        (1, -1.0, 3, vec![0]),
    ] {
        let (mut scene, mut sprite) = sprite();
        sprite.looping = false;
        sprite.auto_update = false;
        sprite.animation_speed = speed;
        sprite.goto_and_play(&mut scene, start).unwrap();
        let frames = Rc::new(RefCell::new(Vec::new()));
        let sink = frames.clone();
        sprite.on_frame_change(move |_, _, frame| sink.borrow_mut().push(frame));
        sprite.on_loop(|_, _| panic!("looping is disabled"));
        let completed = Rc::new(Cell::new(false));
        let done = completed.clone();
        sprite.on_complete(move |_, _| done.set(true));
        for _ in 0..ticks {
            sprite.update(&mut scene, 1.0);
        }
        assert!(completed.get() && !sprite.playing());
        assert_eq!(*frames.borrow(), expected);
        assert_eq!(sprite.current_frame(), *expected.last().unwrap());
    }
}

#[test]
fn both_directions_notify_of_loops_before_replacing_the_texture() {
    for (start, speed, first, old) in [(0, 0.5, 5.0, 2), (2, -0.5, 4.0, 0)] {
        let (mut scene, mut sprite) = sprite();
        sprite.animation_speed = speed;
        sprite.goto_and_play(&mut scene, start).unwrap();
        let loops = Rc::new(Cell::new(0));
        let count = loops.clone();
        sprite.on_loop(move |sprite, scene| {
            assert_eq!(sprite.current_frame(), start);
            assert!(shown(scene, sprite.node()).same_as(&sprite.textures()[old]));
            count.set(count.get() + 1);
        });
        for (delta, expected) in [(first, 0), (1.0, 1), (5.0, 1), (1.0, 2)] {
            sprite.update(&mut scene, delta);
            assert_eq!(loops.get(), expected);
        }
    }
}

#[test]
fn changing_the_sequence_from_on_complete_replaces_even_frame_zero() {
    let (mut scene, mut sprite) = sprite();
    let frames = AnimationFrames::new(textures(&mut scene)).unwrap();
    let first = frames.textures()[0].clone();
    sprite.looping = false;
    sprite.on_complete(move |sprite, scene| {
        sprite.goto_and_stop(scene, 0).unwrap();
        sprite.set_frames(scene, frames.clone());
    });
    sprite.play();
    sprite.update(&mut scene, 3.0);
    assert_eq!(sprite.current_frame(), 0);
    assert!(!sprite.playing());
    assert!(shown(&scene, sprite.node()).same_as(&first));
}

#[test]
fn destruction_includes_the_current_texture_only_if_requested() {
    for destroy_sources in [true, false] {
        let (mut scene, mut sprite) = sprite();
        let node = sprite.node();
        let sources: Vec<_> = sprite.textures().iter().map(Texture::source).collect();
        sprite.goto_and_play(&mut scene, 1).unwrap();
        assert_eq!(shown(&scene, node).source(), sources[1]);
        sprite.destroy(&mut scene, destroy_sources).unwrap();
        assert!(!scene.contains(node));
        assert!(
            sources
                .iter()
                .all(|id| scene.textures.contains(*id) != destroy_sources)
        );
    }
}

fn timed(times: &[f64]) -> Result<AnimationFrames, AnimationError> {
    AnimationFrames::timed(times.iter().map(|&time_ms| FrameObject {
        texture: Texture::from(TextureId::default()),
        time_ms,
    }))
}

#[test]
fn reverse_timed_playback_keeps_the_fraction_already_played_across_zero() {
    let (mut scene, mut sprite) = sprite();
    sprite.set_frames(&mut scene, timed(&[100.0, 200.0, 300.0]).unwrap());
    sprite.play();
    sprite.animation_speed = -1.0;
    // PixiJS 8.24.0 alternates 2, 1 indefinitely at 50 ms per step.
    for expected in [2, 2, 2, 2, 2, 2, 1, 1, 1, 1, 0, 0, 2] {
        sprite.update(&mut scene, 3.0);
        assert_eq!(sprite.current_frame(), expected);
    }
}

#[test]
fn current_time_is_only_defined_for_timed_sequences() {
    let (mut scene, mut sprite) = sprite();
    sprite.play();
    sprite.update(&mut scene, 1.5);
    assert_eq!(sprite.current_time_ms(), None);
    sprite.set_frames(&mut scene, timed(&[40., 60.]).unwrap());
    assert_eq!(sprite.current_time_ms(), Some(0.));
    sprite.goto_and_play(&mut scene, 1).unwrap();
    assert_eq!(sprite.current_time_ms(), Some(40.));
    sprite.update(&mut scene, 1.5);
    assert_eq!(sprite.current_time_ms(), Some(65.));
    sprite.update(&mut scene, 3.);
    assert_eq!(sprite.current_time_ms(), Some(15.));
}

#[test]
fn timed_frames_respect_durations_and_speed_changes() {
    let (mut scene, mut sprite) = sprite();
    sprite.set_frames(&mut scene, timed(&[125.0, 250.0, 125.0]).unwrap());
    sprite.play();
    for (speed, expected) in [
        (0.5, 0),
        (0.5, 1),
        (1.0, 1),
        (0.0, 1),
        (1.0, 2),
        (1.0, 0),
        (10.0, 1),
    ] {
        sprite.animation_speed = speed;
        sprite.update(&mut scene, 7.5);
        assert_eq!(sprite.current_frame(), expected);
    }
}

#[test]
fn invalid_inputs_and_large_steps_cannot_hang_or_freeze_a_playing_animation() {
    assert_eq!(
        AnimationFrames::new(Vec::new()).unwrap_err(),
        AnimationError::Empty
    );
    assert_eq!(timed(&[]).unwrap_err(), AnimationError::Empty);
    for invalid in [0.0, -1.0, f64::INFINITY, f64::NAN] {
        assert_eq!(
            timed(&[1.0, invalid]).unwrap_err(),
            AnimationError::InvalidDuration(1)
        );
    }
    assert!(timed(&[f64::MAX; 2]).is_err());
    let (mut scene, mut sprite) = sprite();
    sprite.play();
    for invalid in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        sprite.update(&mut scene, invalid);
        assert_eq!(sprite.current_frame(), 0);
    }
    sprite.update(&mut scene, f64::MAX);
    let before = sprite.current_frame();
    sprite.update(&mut scene, 1.0);
    assert_eq!(sprite.current_frame(), (before + 1) % 3);

    sprite.set_frames(&mut scene, timed(&[125.0, 250.0, 125.0]).unwrap());
    sprite.play();
    sprite.update(&mut scene, 30_000_000_000_007.5);
    assert_eq!(sprite.current_frame(), 1);
    sprite.looping = false;
    sprite.update(&mut scene, 1e30);
    assert_eq!(sprite.current_frame(), 2);
    assert!(!sprite.playing());
    assert!(shown(&scene, sprite.node()).same_as(&sprite.textures()[2]));
}

#[test]
fn anchor_updates_only_if_requested_and_available_and_size_is_preserved() {
    let (mut scene, mut sprite) = sprite();
    let mut images = textures(&mut scene);
    let anchor = Point::new(0.5, 0.25);
    images[1] = Texture::with_defaults(images[1].source(), Default::default(), Some(anchor), None);
    sprite.set_frames(&mut scene, AnimationFrames::new(images).unwrap());
    let node = sprite.node();
    scene.set_width(node, 16.0).unwrap();
    scene.set_height(node, 20.0).unwrap();
    sprite.set_current_frame(&mut scene, 1).unwrap();
    assert_eq!(scene.view::<Sprite>(node).unwrap().anchor(), Point::ZERO);
    sprite.update_anchor = true;
    for (frame, expected) in [(0, Point::ZERO), (1, anchor), (2, anchor)] {
        sprite.set_current_frame(&mut scene, frame).unwrap();
        assert_eq!(scene.view::<Sprite>(node).unwrap().anchor(), expected);
        assert_eq!(scene.width(node).unwrap(), 16.0);
        assert_eq!(scene.height(node).unwrap(), 20.0);
    }
}

#[test]
fn a_reverse_step_to_an_exact_boundary_terminates_and_does_not_complete_early() {
    let (mut scene, mut sprite) = sprite();
    sprite.set_frames(&mut scene, timed(&[500.0, 500.0, 50.0, 50.0]).unwrap());
    sprite.looping = false;
    let completed = Rc::new(Cell::new(0));
    let count = completed.clone();
    sprite.on_complete(move |sprite, _| {
        assert_eq!(sprite.current_frame(), 0);
        assert!(!sprite.playing());
        count.set(count.get() + 1);
    });
    sprite.goto_and_play(&mut scene, 3).unwrap();
    sprite.animation_speed = -0.5;
    sprite.update(&mut scene, 1.0);
    sprite.animation_speed = -1.25;
    sprite.update(&mut scene, 2.0);
    assert_eq!(sprite.current_frame(), 2);
    sprite.update(&mut scene, 48.0);
    assert_eq!(sprite.current_frame(), 0);
    assert!(sprite.playing());
    assert_eq!(completed.get(), 0);
    sprite.update(&mut scene, 1.0);
    sprite.update(&mut scene, 1.0);
    assert_eq!(completed.get(), 1);
}

#[test]
fn jumping_past_the_end_still_installs_the_last_texture_before_completion() {
    let (mut scene, mut sprite) = sprite();
    sprite.looping = false;
    let events = Rc::new(RefCell::new(Vec::new()));
    let sink = events.clone();
    sprite.on_frame_change(move |_, _, frame| sink.borrow_mut().push(Some(frame)));
    let sink = events.clone();
    sprite.on_complete(move |sprite, scene| {
        assert!(shown(scene, sprite.node()).same_as(&sprite.textures()[2]));
        sink.borrow_mut().push(None);
    });
    sprite.play();
    sprite.update(&mut scene, 5.0);
    assert_eq!(*events.borrow(), [Some(2), None]);
}

#[test]
fn callback_changes_and_seeks_survive_nested_notifications() {
    let (mut scene, mut sprite) = sprite();
    let frames = Rc::new(RefCell::new(Vec::new()));
    let sink = frames.clone();
    sprite.on_frame_change(move |sprite, scene, frame| {
        sink.borrow_mut().push(frame);
        sprite.set_current_frame(scene, 2).unwrap();
        let next = sink.clone();
        sprite.on_frame_change(move |_, _, frame| next.borrow_mut().push(frame));
    });
    sprite.set_current_frame(&mut scene, 1).unwrap();
    assert_eq!(sprite.current_frame(), 2);
    assert!(shown(&scene, sprite.node()).same_as(&sprite.textures()[2]));
    sprite.on_loop(|sprite, scene| {
        sprite.goto_and_stop(scene, 1).unwrap();
        sprite.clear_on_loop();
    });
    sprite.play();
    sprite.update(&mut scene, 1.0);
    assert_eq!(*frames.borrow(), [1, 1]);
    assert!(!sprite.playing());
    assert_eq!(sprite.current_frame(), 1);
    assert!(shown(&scene, sprite.node()).same_as(&sprite.textures()[1]));
}

#[test]
fn reverse_boundary_and_next_step_agree_for_split_and_single_ticks() {
    for looping in [true, false] {
        for steps in [&[0.25, 11.75][..], &[12.0], &[0.25, 5.75, 6.0], &[6.0, 6.0]] {
            let (mut scene, mut sprite) = sprite();
            sprite.set_frames(&mut scene, timed(&[100.0; 3]).unwrap());
            sprite.animation_speed = -1.0;
            sprite.looping = looping;
            sprite.goto_and_play(&mut scene, 2).unwrap();
            let events = Rc::new(RefCell::new(Vec::new()));
            let sink = events.clone();
            sprite.on_loop(move |_, _| sink.borrow_mut().push("loop"));
            let sink = events.clone();
            sprite.on_complete(move |_, _| sink.borrow_mut().push("complete"));
            for delta in steps {
                sprite.update(&mut scene, *delta);
            }
            assert_eq!(sprite.current_frame(), 0, "{looping} {steps:?}");
            assert!(
                sprite.playing() && events.borrow().is_empty(),
                "{looping} {steps:?}"
            );
            sprite.update(&mut scene, 0.25);
            assert_eq!(sprite.current_frame(), if looping { 2 } else { 0 });
            assert_eq!(sprite.playing(), looping);
            assert_eq!(
                *events.borrow(),
                [if looping { "loop" } else { "complete" }]
            );
        }
    }
}

#[test]
fn reverse_playback_keeps_real_time_on_both_sides_of_the_boundary() {
    for (delta, expected) in [(11.75 - 1e-10, 0), (11.75 + 1e-10, 2)] {
        let (mut scene, mut sprite) = sprite();
        sprite.set_frames(&mut scene, timed(&[100.0; 3]).unwrap());
        sprite.animation_speed = -1.0;
        sprite.goto_and_play(&mut scene, 2).unwrap();
        sprite.update(&mut scene, 0.25);
        sprite.update(&mut scene, delta);
        assert_eq!(sprite.current_frame(), expected);
        sprite.update(&mut scene, 2e-10);
        assert_eq!(sprite.current_frame(), 2);
    }
}

#[test]
fn even_a_tiny_reverse_step_from_the_start_enters_the_previous_frame() {
    let (mut scene, mut sprite) = sprite();
    sprite.set_frames(&mut scene, timed(&[100.0; 3]).unwrap());
    sprite.animation_speed = -1.0;
    sprite.play();
    sprite.update(&mut scene, 1e-18);
    assert_eq!(sprite.current_frame(), 2);
    assert!(sprite.playing());
    sprite.goto_and_play(&mut scene, 2).unwrap();
    sprite.looping = false;
    sprite.update(&mut scene, 0.25);
    sprite.update(&mut scene, 11.75 + 1e-10);
    assert_eq!(sprite.current_frame(), 0);
    assert!(!sprite.playing());
}

#[test]
fn every_quarter_tick_split_arrives_at_zero_without_completing_or_wrapping() {
    let (mut scene, mut sprite) = sprite();
    sprite.animation_speed = -1.0;
    sprite.on_complete(|_, _| panic!("completed early"));
    sprite.on_loop(|_, _| panic!("wrapped early"));
    for looping in [true, false] {
        sprite.looping = looping;
        let mut tried = 0;
        for count in 2..=12 {
            sprite.set_frames(&mut scene, timed(&vec![100.0; count]).unwrap());
            for start in 1..count {
                let ticks = (start * 6) as f64;
                for quarter in 1..start * 24 {
                    let first = quarter as f64 * 0.25;
                    sprite.goto_and_play(&mut scene, start).unwrap();
                    sprite.update(&mut scene, first);
                    sprite.update(&mut scene, ticks - first);
                    assert_eq!(
                        sprite.current_frame(),
                        0,
                        "{looping} {count} {start} {first}"
                    );
                    assert!(sprite.playing());
                    assert!(shown(&scene, sprite.node()).same_as(&sprite.textures()[0]));
                    tried += 1;
                }
            }
        }
        assert_eq!(tried, 6798);
    }
}

#[test]
fn repeated_small_steps_match_the_same_elapsed_time_in_both_directions() {
    let (mut scene, mut sprite) = sprite();
    sprite.set_frames(&mut scene, timed(&[100.0; 5]).unwrap());
    sprite.looping = false;
    for divisions in [1, 4, 8, 10, 100] {
        let steps_per_frame = 6 * divisions;
        for reverse in [true, false] {
            sprite.animation_speed = if reverse { -1.0 } else { 1.0 };
            sprite
                .goto_and_play(&mut scene, if reverse { 4 } else { 0 })
                .unwrap();
            for step in 1..=4 * steps_per_frame {
                sprite.update(&mut scene, 1.0 / divisions as f64);
                let elapsed = if reverse {
                    4 * steps_per_frame - step
                } else {
                    step
                };
                assert_eq!(
                    sprite.current_frame(),
                    elapsed / steps_per_frame,
                    "{reverse} {step} {divisions}"
                );
                assert!(sprite.playing());
            }
        }
    }
    sprite.set_frames(&mut scene, timed(&[500.0, 100.0]).unwrap());
    sprite.play();
    for _ in 0..30 {
        sprite.update(&mut scene, 1.0);
    }
    assert_eq!(sprite.current_frame(), 1);
}

//! Numerical comparisons with the actual pinned GSAP package. Nothing from
//! the package goes into a build. Run scripts/fetch-reference.sh npm first.
#![cfg(not(target_arch = "wasm32"))]

use std::path::PathBuf;
use std::process::Command;

use demos::common::{Ease, Keyframes, Repeat, Stagger, Timing, random};

fn compare(name: &str, count: usize, mut check: impl FnMut(usize, &[f64])) {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let reference = std::env::var_os("RPIXI_REFERENCE_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| root.join("../../reference"));
    let dir = reference.join("npm/gsap");
    if !cfg!(target_os = "macos") && !dir.exists() {
        eprintln!("Skipping GSAP comparison {name}, reference/npm/gsap is missing");
        return;
    }
    let output = Command::new("node")
        .arg(root.join("tests/gsap.mjs"))
        .arg(
            dir.canonicalize()
                .expect("run scripts/fetch-reference.sh npm"),
        )
        .arg(name)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let rows: Vec<Vec<f64>> = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(rows.len(), count);
    for (i, values) in rows.iter().enumerate() {
        check(i, values);
    }
}

#[test]
fn curves_match_the_eases_used_in_the_demos() {
    use Ease::*;
    let curves = [
        None,
        Power1Out,
        Power2Out,
        Power3Out,
        Power4Out,
        Power1InOut,
        Power2InOut,
        Power3InOut,
        SineOut,
        SineInOut,
        Ease::BACK,
        BackOut(2.0),
        BackInOut(1.2),
        ElasticOut,
        ExpoOut,
    ];
    compare("curves", 421, |i, values| {
        assert_eq!(values.len(), curves.len());
        for (curve, &expected) in curves.iter().zip(values) {
            let actual = curve.sample(i as f64 / 420.0);
            assert!(
                (actual - expected).abs() < 1e-14,
                "{curve:?} at {i}, {actual} vs {expected}"
            );
        }
    });
}

fn check_frame(frame: usize, actual: &[f64], expected: &[f64]) {
    assert_eq!(actual.len(), expected.len());
    for (index, (&a, &b)) in actual.iter().zip(expected).enumerate() {
        // The sixth decimal can round either way when a transcendental
        // function lands a few ulps from a tie.
        assert!(
            (a - b).abs() <= 1.000001e-6,
            "frame {frame}, property {index}, {a} vs {b}"
        );
    }
}

#[test]
fn properties_match_on_every_step_including_reversals_and_delays() {
    let mut keyframes = Keyframes::new([0., 80., -10., 30., 0.]);
    keyframes.ease_each = Ease::Power2InOut;
    let boxes = Timing {
        repeat: Repeat::Forever,
        yoyo: true,
        ..Timing::new(5.6)
    };
    let pulse = Timing {
        repeat: Repeat::Times(3),
        repeat_delay: 0.15,
        yoyo: true,
        ..Timing::new(0.65)
    };
    compare("clips", 721, |frame, expected| {
        let elapsed = frame as f64 / 60.0;
        let time = boxes.at(elapsed).unwrap().time;
        let mut values = Vec::new();
        for i in 0..4 {
            let child = Timing {
                delay: Stagger::Each(0.2).offset(i, 4),
                ..Timing::new(5.)
            };
            let p = child.at(time).map_or(0.0, |p| p.progress);
            values.push(Ease::ElasticOut.value(0., std::f64::consts::PI, p));
            values.push(keyframes.value(p));
        }
        let at = pulse.at(elapsed).unwrap();
        values.extend([
            at.time,
            (at.iteration + 1) as f64,
            Ease::SineInOut.value(0., 1., at.progress),
        ]);
        for i in 0..40 {
            let bullet = Timing {
                delay: Stagger::Amount(5.3).offset(i, 40),
                ..Timing::new(0.25)
            };
            let progress = bullet.at(elapsed).map_or(0., |p| p.progress);
            values.push(Ease::default().value(0., 1., progress));
        }
        check_frame(frame, &values, expected);
    });
}

#[test]
fn choices_match_including_negative_random_angles() {
    compare("choices", 1000, |i, values| {
        let unit = values[0];
        let actual = [
            f64::from(random::integer(unit, 15, 30)),
            random::range(unit, 0.3, 1.),
            random::range(unit, -80., 80.),
            random::range(unit, 600., 850.),
            *random::choose(unit, &[4., 6., 8., 10.]),
        ];
        check_frame(i, &actual, &values[1..]);
    });
}

#[test]
fn a_repeat_starts_just_after_the_boundary() {
    let timing = Timing {
        delay: -0.2,
        repeat: Repeat::Times(2),
        repeat_delay: 0.1,
        ..Timing::new(0.3)
    };
    assert_eq!(timing.at(0.).unwrap().time, 0.2);
    assert_eq!(timing.at(0.2).unwrap().time, 0.3);
    assert_eq!(timing.at(0.2000001).unwrap().time, 0.0000001);
    assert_eq!(timing.at(0.6).unwrap().iteration, 1);
    assert!(timing.at(0.9).unwrap().complete);
    assert_eq!(Stagger::Amount(2.0).offset(0, 1), 0.0);
    let set = Timing::new(0.0).at(0.0).unwrap();
    assert!(set.complete);
    assert_eq!(set.progress, 1.0);
}

use demos::common::{At, Timeline, Tween};

#[test]
fn timeline_positions_defaults_labels_and_callbacks() {
    struct Object {
        x: f64,
        y: f64,
        rotation: f64,
        width: f64,
        opacity: f64,
        events: Vec<f64>,
    }
    type Move = Tween<Object>;
    let mut object = Object {
        x: 6.,
        y: 2.,
        rotation: 0.,
        width: 11.,
        opacity: 1.,
        events: Vec::new(),
    };
    let mut track = Timeline::<Object>::default();
    track
        .defaults(0.6, Ease::SineInOut)
        .on_complete(|o| o.events.push(5.));
    track.add(
        At::End,
        Move::to(|o| &mut o.x, 24.)
            .delay(0.1)
            .on_complete(|o| o.events.push(1.)),
    );
    track.label("turn", At::After(0.2));
    track.add(
        At::Label("turn", 0.),
        Move::to(|o| &mut o.x, 48.).ease(Ease::BackOut(2.)),
    );
    track.add(
        At::Together,
        Move::to(|o| &mut o.rotation, 90.)
            .duration(0.35)
            .ease(Ease::Power3Out),
    );
    track.add(
        At::Label("turn", 0.15),
        Move::from_to(None, |o| &mut o.width, -2., 10.).duration(0.5),
    );
    track.call(At::Label("turn", 0.25), |o| o.events.push(2.));
    track.add(At::After(0.15), Move::set(|o| &mut o.opacity, 0.75));
    track.add(
        At::End,
        Move::to_with(|o| &mut o.y, |o| o.x)
            .duration(0.2)
            .repeat(Repeat::Times(3), true, 0.)
            .ease(Ease::Power1InOut),
    );
    let mut child = Timeline::<Object>::default();
    child.add(
        At::End,
        Move::to(|o| &mut o.x, 1.)
            .duration(0.8)
            .ease(Ease::ExpoOut)
            .on_complete(|o| o.events.push(3.)),
    );
    child.add(
        At::End,
        Move::to(|o| &mut o.rotation, -30.)
            .duration(0.45)
            .ease(Ease::ElasticOut),
    );
    track.nested(At::After(0.2), child);
    track.call(At::End, |o| o.events.push(4.));
    compare("sequence", 300, |i, values| {
        track.advance(&mut object, 1. / 60.);
        let mut actual = vec![
            track.duration(),
            object.x,
            object.y,
            object.rotation,
            object.width,
            object.opacity,
        ];
        actual.extend_from_slice(&object.events);
        check_frame(i + 1, &actual, values);
    });
}

#[test]
fn deferred_properties_and_overlapping_values_rewind_in_reverse_order() {
    type Move = Tween<[f64; 4]>;
    let mut object = [2., 9., 0., 0.];
    let mut looping = Timeline::<[f64; 4]>::default();
    looping.repeat(Repeat::Times(3), false, 0.15);
    looping.add(
        At::Seconds(0.15),
        Move::from_to(None, |o| &mut o[0], -3., 20.)
            .ease(Ease::None)
            .duration(0.4),
    );
    looping.add(
        At::End,
        Move::to(|o| &mut o[1], 2.)
            .duration(0.25)
            .ease(Ease::Power2InOut),
    );
    let mut yoyo = Timeline::<[f64; 4]>::default();
    yoyo.repeat(Repeat::Forever, true, 0.2);
    yoyo.add(
        At::End,
        Move::to(|o| &mut o[2], 45.).ease(Ease::None).duration(0.4),
    );
    yoyo.add(
        At::End,
        Move::to(|o| &mut o[2], 90.)
            .ease(Ease::Power2Out)
            .duration(0.3),
    );
    yoyo.add(
        At::Together,
        Move::to(|o| &mut o[3], 5.)
            .ease(Ease::Power2Out)
            .duration(0.3),
    );
    compare("repeating", 300, |i, values| {
        looping.advance(&mut object, 1. / 60.);
        yoyo.advance(&mut object, 1. / 60.);
        check_frame(i + 1, &object, values);
    });
}

#[test]
fn controls_and_immediate_render() {
    type Move = Tween<[f64; 2]>;
    let mut state = [18., 0.];
    let mut pan = Timeline::default();
    pan.delay(0.4);
    pan.defaults(0.6, Ease::None);
    pan.add(At::End, Move::from(&mut state, |v| &mut v[0], 0.));
    pan.on_update(|v| v[1] += 1.);
    assert_eq!(state, [0., 0.]);
    pan.pause();
    pan.advance(&mut state, 1.);
    assert_eq!(state, [0., 0.]);
    pan.play();
    pan.set_time_scale(1.2);
    pan.advance(&mut state, 0.25);
    assert_eq!(state, [0., 0.]);
    pan.advance(&mut state, 0.25);
    assert_eq!(state, [6., 1.]);
    pan.advance(&mut state, 0.5);
    assert_eq!(state, [18., 2.]);
    pan.restart(&mut state);
    assert_eq!(state, [0., 2.]);
    pan.advance(&mut state, 0.25);
    assert_eq!(state, [9., 3.]);
    pan.kill();
    pan.advance(&mut state, 1.);
    assert_eq!(state, [9., 3.]);
}

#[test]
fn callbacks_at_and_between_turns() {
    // Public totalTime(t, false) on a quarter-second GSAP yoyo with an
    // interior call, a call on the end and completion on the first tween.
    type Move = Tween<(f64, String)>;
    let mut state = (2., String::new());
    let mut t = Timeline::default();
    t.repeat(Repeat::Times(2), true, 0.);
    t.add(
        At::End,
        Move::to(|v| &mut v.0, 10.)
            .duration(0.25)
            .ease(Ease::None)
            .on_complete(|v| v.1.push('C')),
    );
    t.call(At::Seconds(0.1), |v| v.1.push('A'));
    t.call(At::End, |v| v.1.push('Z'));
    t.on_update(|v| v.1.push('U'));
    t.on_complete(|v| v.1.push('F'));
    let mut last = 0.;
    for (time, events) in [
        (0.09, "U"),
        (0.10, "AU"),
        (0.21, "U"),
        (0.27, "CZUU"),
        (0.39, "U"),
        (0.40, "AU"),
        (0.41, "U"),
        (0.49, "U"),
        (0.51, "UU"),
        (0.60, "AU"),
        (0.80, "CZUF"),
        (0.81, ""),
    ] {
        t.advance(&mut state, time - last);
        assert_eq!(state.1, events, "at {time}");
        state.1.clear();
        last = time;
    }
}

#[test]
fn a_first_reference_creates_a_label_at_the_current_end() {
    // GSAP 3.14.2 timeline.labels and duration() after adding at "mark+=0.2".
    let mut track = Timeline::<f64>::default();
    track.add(At::End, Tween::to(|v| v, 1.).duration(2.));
    track.add(At::Label("mark", 0.2), Tween::to(|v| v, 2.).duration(1.));
    assert_eq!(track.duration(), 3.2);
    track.add(At::Label("mark", 0.), Tween::to(|v| v, 3.).duration(1.5));
    assert_eq!(track.duration(), 3.5);
}

use demos::common::{Inertia, Physics2D, PixiProperties, QuickTo};

#[test]
fn a_pointer_can_move_before_and_after_the_tween_ends() {
    let mut x = QuickTo::new(10., 0.6, Ease::Power3Out);
    compare("pointer", 240, |frame, row| {
        if row[0] != 0. {
            x.target(row[1]);
        }
        check_frame(frame, &[x.advance(1. / 60.)], &row[2..]);
    });
}

#[test]
fn physics_uses_local_seconds_and_reads_the_angle_at_launch() {
    type State = [PixiProperties; 3];
    let mut state = [PixiProperties::default(); 3];
    state[0].x = 1.;
    state[0].y = 10.;
    state[1].angle = 12.;
    state[2].x = 80.;
    state[2].y = 55.;
    let mut track = Timeline::<State>::default();
    track.defaults(2., Ease::Power1Out);
    let infinite = |tween: Tween<State>| tween.repeat(Repeat::Forever, false, 0.);
    track.add(
        At::End,
        infinite(Tween::<State>::physics_2d(
            |s| &mut s[0],
            |_| Physics2D::new(150., 45., 100.),
        )),
    );
    track.add(
        At::Together,
        infinite(Tween::<State>::to(|s| &mut s[0].scale_x, 0.1)),
    );
    track.add(
        At::Together,
        infinite(Tween::<State>::to(|s| &mut s[0].scale_y, 0.2)),
    );
    track.add(
        At::Together,
        infinite(Tween::<State>::to(|s| &mut s[0].alpha, 0.)),
    );
    track.add(
        At::Together,
        Tween::<State>::to(|s| &mut s[1].angle, -18.)
            .duration(1.3)
            .ease(Ease::Power1InOut),
    );
    track.add(
        At::Seconds(0.8),
        Tween::<State>::physics_2d(
            |s| &mut s[2],
            |s| Physics2D::new(712.5, 270. + s[1].angle, 600.),
        )
        .duration(5.3),
    );
    compare("particles", 400, |frame, expected| {
        track.advance(&mut state, 1. / 60.);
        let [p, g, b] = state;
        check_frame(
            frame,
            &[p.x, p.y, p.scale_x, p.scale_y, p.alpha, g.angle, b.x, b.y],
            expected,
        );
    });
}

#[test]
fn inertia_brings_the_sprite_home_while_it_rotates() {
    let mut tracks = Vec::new();
    compare("flings", 100, |frame, row| {
        assert_eq!(row.len(), 80);
        for (i, case) in row.as_chunks::<8>().0.iter().enumerate() {
            if frame == 0 {
                let state = PixiProperties {
                    x: case[0],
                    y: case[1],
                    ..Default::default()
                };
                let fling = Inertia::return_to_origin([state.x, state.y], [case[2], case[3]]);
                let mut track = Timeline::<PixiProperties>::default();
                track.set_time_scale(1.2);
                track.add(At::End, fling.tween(|p| p));
                track.add(
                    At::Together,
                    Tween::<PixiProperties>::to(|p| &mut p.angle, 12.)
                        .duration(0.4)
                        .repeat(Repeat::Times(1), true, 0.)
                        .ease(Ease::Power1InOut),
                );
                tracks.push((track, state));
            }
            let (track, p) = &mut tracks[i];
            track.advance(p, 1. / 60.);
            check_frame(frame, &[track.duration(), p.x, p.y, p.angle], &case[4..]);
        }
    });
}

#[test]
fn animated_pixi_properties_reach_the_node() {
    use rpixi_core::{interface::NodeKind, scene::Scene};
    let mut scene = Scene::new();
    let id = scene.create(NodeKind::Container);
    scene.set_position(id, [1., 3.]).unwrap();
    let mut state = PixiProperties::read(&scene, id);
    assert_eq!([state.x, state.y], [1., 3.]);
    state.scale_x = 0.125;
    state.scale_y = -0.5;
    state.angle = 90.;
    state.alpha = 0.75;
    state.x += 7.;
    state.y -= 11.;
    state.apply(&mut scene, id).unwrap();
    assert_eq!(PixiProperties::read(&scene, id), state);
    scene.destroy(id).unwrap();
    assert!(state.apply(&mut scene, id).is_err());
}

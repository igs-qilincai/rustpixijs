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

//! Checks against the upstream checkout that `scripts/fetch-reference.sh` provides. They fail when it
//! is missing, because every verdict on a scene depends on it.
#![cfg(not(target_arch = "wasm32"))]

use std::fs;

use rpixi_visual::compare::compare;
use rpixi_visual::frame::Frame;
use rpixi_visual::judge::read_manifest;
use rpixi_visual::manifest::{Baseline, Guard, Manifest};
use rpixi_visual::paths::Paths;
use rpixi_visual::upstream::{TestManifest, Upstream, for_each_parallel};

const BACKGROUND: [u8; 4] = [0x10, 0x99, 0xbb, 255];

fn scenes(paths: &Paths) -> Manifest {
    read_manifest(&paths.scene_manifest()).unwrap()
}

#[test]
fn lists_match_upstream() {
    let paths = Paths::from_env();
    let upstream = Upstream::open(&paths).unwrap();
    assert_eq!(upstream.scenes().len(), 303);
    assert_eq!(upstream.check_scenes(&scenes(&paths)), [""; 0]);

    assert_eq!(upstream.tests().len(), 240);
    let tests = fs::read_to_string(paths.test_manifest()).unwrap();
    let tests = TestManifest::parse(&tests).unwrap();
    assert_eq!(upstream.check_tests(&tests), [""; 0]);
}

/// Changes a picture in a way that a comparison must notice.
type Defect = fn(&Frame) -> Frame;

const DEFECTS: [(&str, Defect); 5] = [
    ("background only", |frame| {
        Frame::filled(frame.width(), frame.height(), BACKGROUND).unwrap()
    }),
    ("most frequent color only", |frame| {
        Frame::filled(frame.width(), frame.height(), frame.dominant_color()).unwrap()
    }),
    ("moved by 5 pixels", |frame| {
        frame.map(|x, y, _| {
            let source = x.checked_sub(5).zip(y.checked_sub(5));
            source
                .and_then(|(x, y)| frame.pixel(x, y))
                .unwrap_or(BACKGROUND)
        })
    }),
    ("inverted", |frame| {
        frame.map(|_, _, [r, g, b, a]| [255 - r, 255 - g, 255 - b, a])
    }),
    ("one row less", |frame| {
        let row = frame.width() as usize * 4;
        let rgba = frame.rgba()[row..].to_vec();
        Frame::new(frame.width(), frame.height() - 1, rgba).unwrap()
    }),
];

/// Runs every upstream picture against damaged copies of itself, with the limits of `scenes.toml`.
#[test]
fn every_reference_rejects_damaged_copies() {
    let paths = Paths::from_env();
    let scenes = scenes(&paths);
    let results = for_each_parallel(&scenes.scenes, |entry| {
        let mut results = Vec::new();
        if entry.baseline != Baseline::Upstream {
            return results;
        }
        for suffix in ["webgpu", "webgl2"] {
            let Ok(png) = fs::read(paths.snapshot(&entry.id, suffix)) else {
                continue; // `check_scenes` reports pictures that should exist.
            };
            let expected = Frame::from_png(&png).unwrap();
            // Stands for the control variant, which shows what the scene hides.
            let control = matches!(entry.guard, Some(Guard::Control { .. }))
                .then(|| expected.map(|_, _, [r, g, b, a]| [255 - r, 255 - g, 255 - b, a]));
            let rejects = |actual: &Frame, control: Option<&Frame>| {
                let guard = entry.guard.as_ref();
                let outcome = compare(&expected, actual, entry.max_diff, guard, control);
                !outcome.failures.is_empty()
            };
            if rejects(&expected, control.as_ref()) {
                results.push(format!("{} {suffix}: rejects itself", entry.id));
            }
            for (name, defect) in DEFECTS {
                let damaged = defect(&expected);
                // Some references have a single color, so that not every defect changes them.
                if damaged != expected && !rejects(&damaged, control.as_ref()) {
                    results.push(format!("{} {suffix}: accepts {name}", entry.id));
                }
            }
            if control.is_some() && !rejects(&expected, Some(&expected)) {
                results.push(format!("{} {suffix}: accepts an empty control", entry.id));
            }
        }
        results
    });
    assert!(results.is_empty(), "{}", results.join("\n"));
}

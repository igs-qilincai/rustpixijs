//! Checks against the upstream checkout that `scripts/fetch-reference.sh` provides. They fail when it
//! is missing, because every verdict on a scene depends on it.
#![cfg(not(target_arch = "wasm32"))]

use std::collections::BTreeMap;
use std::fs;

use rpixi_visual::compare::{Limits, Strict, compare};
use rpixi_visual::engine::Backend;
use rpixi_visual::frame::Frame;
use rpixi_visual::judge::{entries, read_manifest};
use rpixi_visual::manifest::{Baseline, DEFAULT_MAX_DIFF, Entry, Manifest, Milestone, Reference};
use rpixi_visual::parts::{Unnoticed, unnoticed};
use rpixi_visual::paths::Paths;
use rpixi_visual::runner::Suite;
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

const EXCLUDED: [&str; 3] = ["render-bundle", "skip-bind-groups", "compute-3d-texture"];

const OTHER_REFERENCE: [&str; 5] = [
    "cube-texture",
    "mrt-render-to-mip-level",
    "multiple-render-targets",
    "non-premultiplied-alpha",
    "render-to-cube-face-depth",
];

const NOT_ON_WEBGL2: [&str; 2] = ["copy-depth-canvas-region-msaa", "copy-depth-texture-msaa"];

const RAISED_LIMIT: [(&str, u32); 2] = [("cube-texture", 650), ("multiple-render-targets", 500)];

/// Strict limits that were settled by what PixiJS 8.24.0 really draws, because the reference shows
/// something else: tolerance and pixels. The entries explain it.
const CALIBRATED: [(&str, u8, u32); 8] = [
    ("ktx", 16, 100),
    ("cached-containers-advanced-blend-modes", 16, 250),
    ("clip-to-viewport", 32, 100),
    ("graphics-fill-texture-frame", 12, 100),
    ("graphics-fill-texture-rotated-frame", 32, 100),
    ("graphics-svg-gradient", 16, 100),
    ("nested-mask", 8, 100),
    ("non-premultiplied-alpha", 8, 100),
];

/// Strict limits below the default number of pixels, without which more shapes could be missing.
const TIGHTENED: [(&str, u32); 54] = [
    ("cache-as-texture", 10),
    ("display-status-visual", 10),
    ("visible-stage-control", 10),
    ("smooth-dashed-line", 50),
    ("smooth-scale", 60),
    ("graphics-lines-arc", 90),
    ("graphics-tile", 50),
    ("graphics-v7-compatibility-simple", 80),
    ("graphics-svg-export-roundtrip", 8),
    ("graphics-svg-fill-rule-comparison", 90),
    ("mesh-textures", 1),
    ("sprite-asset-sheet", 40),
    ("sprite-trim", 50),
    ("tiling-sprite-uvs", 50),
    ("bitmap-install-fill", 10),
    ("bitmap-install-layout-text", 10),
    ("bitmap-install-text", 10),
    ("bitmap-text-alignment", 10),
    ("bitmap-text-basic", 10),
    ("bitmap-text-bounds", 10),
    ("bitmap-text-break-all", 10),
    ("bitmap-text-break-word-at-start", 10),
    ("bitmap-text-break-word", 10),
    ("bitmap-text-drop-shadow-word-wrap", 10),
    ("bitmap-text-drop-shadow", 10),
    ("bitmap-text-dynamic-destroy", 10),
    ("bitmap-text-dynamic-scaling", 10),
    ("bitmap-text-dynamic-update", 10),
    ("bitmap-text-dynamic", 10),
    ("bitmap-text-emoji", 10),
    ("bitmap-text-fill", 10),
    ("bitmap-text-font-styles", 10),
    ("bitmap-text-font-weights", 10),
    ("bitmap-text-install", 10),
    ("bitmap-text-italics-large", 10),
    ("bitmap-text-italics", 10),
    ("bitmap-text-letter-spacing", 10),
    ("bitmap-text-line-height", 10),
    ("bitmap-text-lineheight", 10),
    ("bitmap-text-load-ttf-font", 10),
    ("bitmap-text-orient-texture", 60),
    ("bitmap-text-stroke-alpha", 10),
    ("bitmap-text-stroke-anchor", 10),
    ("bitmap-text-stroke-linejoin", 10),
    ("bitmap-text-stroke-shadow", 10),
    ("bitmap-text-stroke", 10),
    ("bitmap-text-whitespace", 10),
    ("bitmap-text-word-wrap-long", 10),
    ("bitmap-text-word-wrap", 10),
    ("bitmap-text-wrap", 10),
    ("bitmap-text", 10),
    ("dynamic-bitmap-text", 10),
    ("mipmap", 60),
    ("premultiplied-alpha", 30),
];

/// Text in fonts of the operating system, which look different on every machine.
const OWN_PICTURE: [&str; 41] = [
    "cache-as-texture",
    "display-status-visual",
    "visible-stage-control",
    "mesh-textures",
    "bitmap-install-fill",
    "bitmap-install-layout-text",
    "bitmap-install-text",
    "bitmap-text-alignment",
    "bitmap-text-basic",
    "bitmap-text-bounds",
    "bitmap-text-break-all",
    "bitmap-text-break-word-at-start",
    "bitmap-text-break-word",
    "bitmap-text-drop-shadow-word-wrap",
    "bitmap-text-drop-shadow",
    "bitmap-text-dynamic-destroy",
    "bitmap-text-dynamic-scaling",
    "bitmap-text-dynamic-update",
    "bitmap-text-dynamic",
    "bitmap-text-emoji",
    "bitmap-text-fill",
    "bitmap-text-font-styles",
    "bitmap-text-font-weights",
    "bitmap-text-install",
    "bitmap-text-italics-large",
    "bitmap-text-italics",
    "bitmap-text-letter-spacing",
    "bitmap-text-line-height",
    "bitmap-text-lineheight",
    "bitmap-text-load-ttf-font",
    "bitmap-text-stroke-alpha",
    "bitmap-text-stroke-anchor",
    "bitmap-text-stroke-linejoin",
    "bitmap-text-stroke-shadow",
    "bitmap-text-stroke",
    "bitmap-text-whitespace",
    "bitmap-text-word-wrap-long",
    "bitmap-text-word-wrap",
    "bitmap-text-wrap",
    "bitmap-text",
    "dynamic-bitmap-text",
];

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

/// The pictures a scene is compared with, by name.
fn references(paths: &Paths, suite: Suite, entry: &Entry) -> BTreeMap<&'static str, Frame> {
    let mut references = BTreeMap::new();
    for &backend in &entry.backends {
        let path = paths.baseline(suite, entry, backend);
        let name = match entry.baseline {
            Baseline::Upstream => entry.reference_for(backend).name(),
            Baseline::Own | Baseline::Excluded => "self",
        };
        // Pictures of our own exist once their milestone has drawn them.
        if entry.baseline == Baseline::Upstream || path.exists() {
            let png = fs::read(&path).unwrap();
            references.insert(name, Frame::from_png(&png).unwrap());
        }
    }
    references
}

/// Every scene the harness knows, with the suite it belongs to.
fn all_scenes(paths: &Paths) -> Vec<(Suite, Entry)> {
    let milestones = Milestone::ALL.iter().copied().map(Suite::Milestone);
    let suites = milestones.chain([Suite::Selftest]);
    suites
        .flat_map(|suite| {
            let scenes = entries(paths, suite).unwrap().scenes;
            scenes.into_iter().map(move |entry| (suite, entry))
        })
        .collect()
}

/// Runs every reference against damaged copies of itself, with the limits of the scene.
#[test]
fn every_reference_rejects_damaged_copies() {
    let paths = Paths::from_env();
    let results = for_each_parallel(&all_scenes(&paths), |(suite, entry)| {
        let mut results = Vec::new();
        for (name, expected) in references(&paths, *suite, entry) {
            // Stands for the control variant, which shows what the scene hides.
            let control = entry
                .control_min_diff
                .map(|_| expected.map(|_, _, [r, g, b, a]| [255 - r, 255 - g, 255 - b, a]));
            let rejects = |actual: &Frame, control: Option<&Frame>| {
                let outcome = compare(&expected, actual, &entry.limits(), control);
                !outcome.failures.is_empty()
            };
            if rejects(&expected, control.as_ref()) {
                results.push(format!("{} {name}: rejects itself", entry.id));
            }
            for (defect, apply) in DEFECTS {
                let damaged = apply(&expected);
                // Some references have a single color, so that not every defect changes them.
                if damaged != expected && !rejects(&damaged, control.as_ref()) {
                    results.push(format!("{} {name}: accepts {defect}", entry.id));
                }
            }
            if control.is_some() && !rejects(&expected, Some(&expected)) {
                results.push(format!("{} {name}: accepts an empty control", entry.id));
            }
        }
        results
    });
    assert!(results.is_empty(), "{}", results.join("\n"));
}

/// How many of the pictures pass although everything is one pixel further to the right, or further down.
/// The README quotes these numbers.
#[test]
fn some_pictures_may_move_by_one_pixel() {
    let paths = Paths::from_env();
    let results = for_each_parallel(&scenes(&paths).scenes, |entry| {
        let mut results = Vec::new();
        if entry.baseline != Baseline::Upstream {
            return results;
        }
        let limits = Limits {
            control: None,
            ..entry.limits()
        };
        let suite = Suite::Milestone(entry.milestone);
        for expected in references(&paths, suite, entry).values() {
            let passes = |right: u32, down: u32| {
                let moved = expected.map(|x, y, _| {
                    let source = x.checked_sub(right).zip(y.checked_sub(down));
                    source
                        .and_then(|(x, y)| expected.pixel(x, y))
                        .unwrap_or(BACKGROUND)
                });
                let outcome = compare(expected, &moved, &limits, None);
                outcome.failures.is_empty()
            };
            results.push((passes(1, 0), passes(0, 1)));
        }
        results
    });
    let right = results.iter().filter(|passes| passes.0).count();
    let down = results.iter().filter(|passes| passes.1).count();
    assert_eq!((results.len(), right, down), (505, 32, 30));
}

/// Takes every single shape and block of color out of every reference. The comparison has to notice,
/// except for the parts that the manifests list.
#[test]
fn missing_parts_are_noticed_or_listed() {
    let paths = Paths::from_env();
    let results = for_each_parallel(&all_scenes(&paths), |(suite, entry)| {
        let mut references: Vec<_> = references(&paths, *suite, entry).into_values().collect();
        references.dedup(); // Most scenes look the same on both upstream renderers.
        let found = references
            .iter()
            .map(|expected| unnoticed(expected, &entry.limits(), BACKGROUND))
            .fold(Unnoticed::default(), Unnoticed::worst);
        let Unnoticed {
            shapes,
            blocks,
            largest,
        } = found;
        let is_listed = references.is_empty() || found == entry.unnoticed;
        let line = format!(
            "{}: unnoticed = {{ shapes = {shapes}, blocks = {blocks}, largest = {largest} }}",
            entry.id
        );
        if is_listed { vec![] } else { vec![line] }
    });
    assert!(results.is_empty(), "\n{}", results.join("\n"));
}

/// Both upstream renderers draw a scene within its limits, so rpixi can as well. Where they contradict
/// each other, `reference` selects one picture for all backends.
#[test]
fn upstream_pictures_agree_unless_one_is_replaced() {
    let paths = Paths::from_env();
    let results = for_each_parallel(&scenes(&paths).scenes, |entry| {
        let read = |reference| fs::read(paths.snapshot(&entry.id, reference)).ok();
        let pictures = read(Reference::WebGpu).zip(read(Reference::WebGl2));
        let Some((a, b)) = pictures.filter(|_| entry.baseline == Baseline::Upstream) else {
            return vec![];
        };
        let limits = Limits {
            control: None,
            ..entry.limits()
        };
        let (a, b) = (Frame::from_png(&a).unwrap(), Frame::from_png(&b).unwrap());
        let agree = compare(&a, &b, &limits, None).failures.is_empty();
        vec![(entry.id.clone(), agree, entry.reference.is_empty())]
    });
    assert_eq!(results.len(), 253);
    let wrong: Vec<_> = results.iter().filter(|(_, a, b)| a != b).collect();
    assert!(wrong.is_empty(), "{wrong:?}");
}

/// Leaving a scene out, or comparing it with another picture than upstream does, weakens the
/// acceptance. This list makes sure that nobody does it in passing.
#[test]
fn exceptions_are_approved() {
    let scenes = scenes(&Paths::from_env()).scenes;
    let ids = |filter: fn(&Entry) -> bool| -> Vec<&str> {
        let found = scenes.iter().filter(|entry| filter(entry));
        found.map(|entry| entry.id.as_str()).collect()
    };
    assert_eq!(ids(|entry| entry.baseline == Baseline::Excluded), EXCLUDED);
    assert_eq!(ids(|entry| entry.baseline == Baseline::Own), OWN_PICTURE);
    assert_eq!(ids(|entry| !entry.reference.is_empty()), OTHER_REFERENCE);
    // Upstream has a picture for WebGL2 as well.
    let no_webgl2 = ids(|entry| {
        entry.baseline == Baseline::Upstream
            && !entry.backends.contains(&Backend::WebGl2)
            && entry.reason.is_some()
    });
    assert_eq!(no_webgl2, NOT_ON_WEBGL2);
    let raised: Vec<_> = scenes
        .iter()
        .filter(|entry| entry.max_diff > DEFAULT_MAX_DIFF)
        .map(|entry| (entry.id.as_str(), entry.max_diff))
        .collect();
    assert_eq!(raised, RAISED_LIMIT);
    let mut calibrated = Vec::new();
    let mut tightened = Vec::new();
    for entry in &scenes {
        let strict = entry.limits().strict;
        let default = Strict::default_for(entry.max_diff);
        if strict.tolerance > default.tolerance || strict.max_diff > default.max_diff {
            calibrated.push((entry.id.as_str(), strict.tolerance, strict.max_diff));
        } else if strict != default {
            assert_eq!(strict.tolerance, default.tolerance, "{}", entry.id);
            tightened.push((entry.id.as_str(), strict.max_diff));
        }
    }
    assert_eq!(calibrated, CALIBRATED);
    assert_eq!(tightened, TIGHTENED);
}

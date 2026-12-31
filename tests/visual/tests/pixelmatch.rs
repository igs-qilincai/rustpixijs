//! Compares the port of pixelmatch with results of the original, which `pixelmatch.mjs` recorded.
//! `RPIXI_PIXELMATCH_RESULTS` names another file with results.
#![cfg(not(target_arch = "wasm32"))]

use std::path::{Path, PathBuf};

use rpixi_visual::frame::Frame;
use rpixi_visual::paths::Paths;
use rpixi_visual::pixelmatch::{THRESHOLD, pixelmatch};
use rpixi_visual::upstream::for_each_parallel;
use serde::Deserialize;

#[derive(Deserialize)]
struct Results {
    patterns: Vec<Pattern>,
    snapshots: Vec<Snapshot>,
}

#[derive(Deserialize)]
struct Pattern {
    seed: u32,
    width: u32,
    height: u32,
    shift: u32,
    result: (usize, u32),
}

#[derive(Deserialize)]
struct Snapshot {
    left: String,
    right: String,
    result: (usize, u32),
}

fn results() -> Results {
    let path = std::env::var_os("RPIXI_PIXELMATCH_RESULTS").map_or_else(
        || Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/pixelmatch.json"),
        PathBuf::from,
    );
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

/// Number of different pixels and a hash (FNV-1a) of the difference picture.
fn run(a: &Frame, b: &Frame) -> (usize, u32) {
    let comparison = pixelmatch(a, b, THRESHOLD).unwrap();
    let hash = comparison
        .diff
        .rgba()
        .iter()
        .fold(0x811c_9dc5, |hash, byte| {
            (hash ^ u32::from(*byte)).wrapping_mul(0x0100_0193)
        });
    (comparison.different, hash)
}

fn noise(seed: u32, x: u32, y: u32) -> u32 {
    let hash = seed ^ x.wrapping_mul(374_761_393) ^ y.wrapping_mul(668_265_263);
    let hash = (hash ^ (hash >> 13)).wrapping_mul(1_274_126_177);
    hash ^ (hash >> 16)
}

/// Blocks of random colors with slight noise, every fourth one translucent.
fn pattern(seed: u32, width: u32, height: u32, shift: u32) -> Frame {
    let blank = Frame::filled(width, height, [0; 4]).unwrap();
    blank.map(|x, y, _| {
        let [r, g, b, a] = noise(seed, (x + shift) >> 2, y >> 2).to_le_bytes();
        let grain = (noise(seed + 1, x + shift, y) & 7) as u8;
        let [r, g, b] = [r, g, b].map(|channel| channel.saturating_add(grain));
        [r, g, b, if a % 4 == 0 { a } else { 255 }]
    })
}

#[test]
fn agrees_on_patterns() {
    let results = results();
    assert!(!results.patterns.is_empty());
    for p in results.patterns {
        let left = pattern(p.seed, p.width, p.height, 0);
        let right = pattern(p.seed, p.width, p.height, p.shift);
        let size = (p.width, p.height);
        assert_eq!(run(&left, &right), p.result, "{size:?} by {}", p.shift);
    }
}

#[test]
fn agrees_on_upstream_pictures() {
    let directory = Paths::from_env().upstream().join("tests/visual/snapshots");
    let snapshots = results().snapshots;
    assert!(!snapshots.is_empty());
    let read = |name: &str| Frame::from_png(&std::fs::read(directory.join(name)).unwrap()).unwrap();
    let wrong = for_each_parallel(&snapshots, |pair| {
        let result = run(&read(&pair.left), &read(&pair.right));
        let message = || format!("{} and {}: {result:?}", pair.left, pair.right);
        (result != pair.result).then(message).into_iter().collect()
    });
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

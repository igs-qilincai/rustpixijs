//! `m1-round-pixels` shows the same sprites with and without rounding. Its limits have to tell them apart.

#![cfg(not(target_arch = "wasm32"))]

use std::fs;

use rpixi_visual::compare::compare;
use rpixi_visual::engine::Backend;
use rpixi_visual::frame::Frame;
use rpixi_visual::judge::entries;
use rpixi_visual::manifest::Milestone;
use rpixi_visual::paths::Paths;
use rpixi_visual::runner::Suite;

const CELL: u32 = 24;

#[test]
fn the_limits_notice_every_sprite_that_is_not_rounded() {
    let suite = Suite::Milestone(Milestone::M1);
    let paths = Paths::from_env();
    let manifest = entries(&paths, suite).unwrap();
    let entry = manifest.get("m1-round-pixels").unwrap();
    let path = paths.baseline(suite, entry, Backend::Metal);
    let picture = Frame::from_png(&fs::read(path).unwrap()).unwrap();
    let limits = entry.limits();
    let cell = |column: u32, row: u32| {
        let start = |index| 4 + index * CELL;
        let positions = (0..CELL * CELL).map(|i| (start(column) + i % CELL, start(row) + i / CELL));
        let pixels = positions.flat_map(|(x, y)| picture.pixel(x, y).unwrap());
        Frame::new(CELL, CELL, pixels.collect()).unwrap()
    };
    for column in 0..5 {
        let outcome = compare(&cell(column, 0), &cell(column, 1), &limits, None);
        let off = outcome.off as u32;
        assert!(off > limits.strict.max_diff, "column {column}: {off}");
    }
}

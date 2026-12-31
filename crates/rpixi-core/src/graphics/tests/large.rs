//! Drawings that are as large as somebody could want. Nothing may be left out. The numbers of vertices and indices are
//! those of PixiJS v8.24.0.
//!
//! Without optimizations, they have a hundredth of the size. This also runs the rest, which needs about a minute:
//!
//! ```sh
//! cargo test --release -p rpixi-core --lib -- --include-ignored graphics::tests::large
//! node tests/visual/run.mjs test --release -p rpixi-core --lib -- --include-ignored graphics::tests::large
//! ```

use std::fmt::Write;

use crate::graphics::limits::with_limits;
use crate::graphics::{EarcutError, GraphicsContext, GraphicsPath, earcut};
use crate::interface::{Counters, TextureLibrary};

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const SCALE: usize = if cfg!(debug_assertions) { 100 } else { 1 };

fn counts(draw: impl FnOnce(&GraphicsContext)) -> [usize; 2] {
    counts_of(false, draw)
}

/// The number of vertices and indices
fn counts_of(is_smooth: bool, draw: impl FnOnce(&GraphicsContext)) -> [usize; 2] {
    let context = GraphicsContext::new();
    draw(&context);
    let mut library = TextureLibrary::default();
    let geometry = context.geometry(is_smooth, &mut library, &mut Counters::default());
    let runs = geometry.runs().iter();
    let counts = runs.map(|run| [run.vertices.len(), run.indices.len()]);
    counts.fold([0; 2], |[a, b], [c, d]| [a + c, b + d])
}

fn at(index: usize) -> [f32; 2] {
    [(index % 1000) as f32, (index / 1000) as f32]
}

#[test]
fn millions_of_rectangles_are_drawn() {
    let count = 2_500_000 / SCALE;
    let counts = counts(|context| {
        for [x, y] in (0..count).map(at) {
            context.rect(x, y, 1.0, 1.0);
        }
        context.fill("red");
    });
    assert_eq!(counts, [count * 4, count * 6]);
}

#[test]
fn many_circles_are_drawn() {
    let count = 200_000 / SCALE;
    let counts = counts(|context| {
        for [x, y] in (0..count).map(at) {
            context.circle(x, y, 10.0);
        }
        context.fill("red");
    });
    assert_eq!(counts, [count * 45, count * 132]);
}

#[test]
fn long_lines_are_drawn() {
    let count = 5_000_000 / SCALE;
    let counts = counts(|context| {
        context.move_to(0.0, 0.0);
        for index in 1..count {
            context.line_to(index as f32, (index % 2 * 9) as f32);
        }
        context.stroke("red");
    });
    assert_eq!(counts, [count * 2, (count - 1) * 6]);
}

/// The upper edge goes up and down, so that no point is in line with its neighbors.
fn coast(count: usize) -> impl Iterator<Item = [usize; 2]> {
    let edge = (0..count - 2).map(|index| [index, (index % 2 * 20) + (index * 7919 % 13)]);
    edge.chain([[count, 9000], [0, 9000]])
}

#[test]
fn outlines_can_have_very_many_points() {
    let count = 1_000_000 / SCALE;
    let counts = counts(|context| {
        let points = coast(count).flatten().map(|value| value as f32);
        context.poly(points.collect::<Vec<_>>(), true).fill("red");
    });
    assert_eq!(counts, [count, (count - 2) * 3]);
}

#[test]
fn maps_with_lakes_have_all_of_them() {
    for (points, lakes) in [(60_000, 100), (200_000, 400)] {
        let (points, lakes) = (points / SCALE, lakes / SCALE);
        let mut data = String::new();
        let mut add = |ring: &mut dyn Iterator<Item = [usize; 2]>| {
            for (index, [x, y]) in ring.enumerate() {
                let command = if index == 0 { 'M' } else { 'L' };
                write!(data, "{command}{x} {y}").unwrap();
            }
            data.push('Z');
        };
        add(&mut coast(points));
        for index in 0..lakes {
            let [left, top] = [(index % 40 * 70) + 40, (index / 40 * 200) + 100];
            let shore = (0..58).map(|index| [left + index, top + (index % 2 * 9) + (index % 3)]);
            add(&mut shore.chain([[left + 57, top + 99], [left, top + 90]]));
        }
        let mut path = GraphicsPath::from_svg(&data).unwrap();
        path.check_for_holes = true;
        let [vertices, indices] = counts(|context| _ = context.path(&path).fill("red"));
        let expected = points + (lakes * 60);
        assert_eq!(vertices, expected);
        assert_eq!(indices, (expected + (lakes * 2) - 2) * 3);
    }
}

/// A browser can use 4 GB, and 2 GB for a single list.
#[test]
#[ignore = "needs 3 GB"]
fn there_is_enough_memory_for_the_largest_drawings() {
    // With two colors, every vertex has one.
    let draw = |context: &GraphicsContext, count: usize| {
        for color in ["red", "blue"] {
            for [x, y] in (0..count / 2).map(at) {
                context.rect(x, y, 1.0, 1.0);
            }
            context.fill(color);
        }
    };
    let [vertices, _] = counts(|context| draw(context, 9_000_000));
    assert_eq!(vertices, 1 << 25);
    let [vertices, _] = counts_of(true, |context| draw(context, 1_800_000));
    assert_eq!(vertices, ((3 << 26) / 120 + 1) * 12);
}

#[test]
#[ignore = "takes up to a minute"]
fn dividing_a_polygon_does_not_take_forever() {
    // A test in Chrome may only take 30 seconds.
    let part = if cfg!(target_arch = "wasm32") { 4 } else { 1 };
    let mut value = 1_u32;
    let mut next = || {
        value = value.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        f64::from(value >> 16)
    };
    let points: Vec<_> = (0..300_000).map(|_| [next(), next()]).collect();
    let result = with_limits(
        |limits| limits.divide_steps /= part,
        || earcut(&points, &[]),
    );
    assert_eq!(result, Err(EarcutError::TooLong));
}

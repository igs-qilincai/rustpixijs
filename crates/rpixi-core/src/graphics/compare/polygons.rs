//! Compares the triangles of polygons with those of the version of earcut in PixiJS. They have to be the same.
//!
//! ```sh
//! node crates/rpixi-core/src/graphics/compare/polygons.mjs reference/npm/pixi.js/dist/pixi.mjs random /tmp/random.polygons
//! node crates/rpixi-core/src/graphics/compare/polygons.mjs reference/npm/pixi.js/dist/pixi.mjs large /tmp/large
//! RPIXI_POLYGONS=/tmp/random.polygons cargo test --release -p rpixi-core --lib -- --ignored --nocapture polygons::random
//! RPIXI_POLYGONS=/tmp/large cargo test --release -p rpixi-core --lib -- --ignored --nocapture polygons::large
//! ```

use std::time::Instant;

use crate::graphics::build::earcut::Earcut;
use crate::graphics::{EarcutError, GraphicsContext};
use crate::interface::{Counters, TextureLibrary};

struct Polygon {
    /// Whether PixiJS came to an end.
    is_done: bool,
    points: Vec<[f64; 2]>,
    holes: Vec<u32>,
    indices: Vec<u32>,
}

/// Reads one polygon after the other.
struct Reader<'a>(&'a [u8]);

impl Reader<'_> {
    fn numbers(&mut self, count: u32) -> Vec<u32> {
        let (numbers, rest) = self.0.split_at(count as usize * 4);
        self.0 = rest;
        let (numbers, _) = numbers.as_chunks();
        numbers.iter().copied().map(u32::from_le_bytes).collect()
    }
}

impl Iterator for Reader<'_> {
    type Item = Polygon;

    fn next(&mut self) -> Option<Polygon> {
        if self.0.is_empty() {
            return None;
        }
        let [is_done, points, holes, indices] = self.numbers(4)[..] else {
            unreachable!()
        };
        let [holes, indices] = [holes, indices].map(|count| self.numbers(count));
        let halves = self.numbers(points * 4);
        let double = |low, high| f64::from_bits(u64::from(low) | (u64::from(high) << 32));
        let points = halves.as_chunks().0.iter();
        Some(Polygon {
            is_done: is_done == 1,
            points: points
                .map(|[a, b, c, d]| [double(*a, *b), double(*c, *d)])
                .collect(),
            holes,
            indices,
        })
    }
}

fn path() -> std::path::PathBuf {
    std::env::var_os("RPIXI_POLYGONS")
        .expect("RPIXI_POLYGONS")
        .into()
}

#[test]
#[ignore = "needs the output of polygons.mjs"]
fn random_polygons_have_the_indices_of_upstream() {
    let bytes = std::fs::read(path()).unwrap();
    let mut earcut = Earcut::default();
    let mut indices = Vec::new();
    let (mut same, mut endless, mut other) = (0, 0, 0);
    for polygon in Reader(&bytes) {
        earcut.start_drawing();
        let result = earcut.divide(&polygon.points, &polygon.holes, &mut indices);
        match result {
            Ok(()) if polygon.is_done && indices == polygon.indices => same += 1,
            Err(EarcutError::Endless) if !polygon.is_done => endless += 1,
            result => {
                other += 1;
                if other <= 5 {
                    let Polygon {
                        is_done,
                        points,
                        holes,
                        indices: expected,
                    } = polygon;
                    println!("{result:?} with {indices:?}, upstream {is_done} with {expected:?}");
                    println!("    holes {holes:?} in {points:?}");
                }
            }
        }
    }
    println!("{same} are the same, {endless} never end upstream, {other} are different");
    assert_eq!(other, 0);
}

#[test]
#[ignore = "needs the output of polygons.mjs"]
fn large_drawings_have_the_indices_of_upstream() {
    let entries = std::fs::read_dir(path()).unwrap();
    let files = entries.map(|entry| entry.unwrap().path());
    let mut files: Vec<_> = files
        .filter(|file| {
            file.extension()
                .is_some_and(|extension| extension == "polygons")
        })
        .collect();
    files.sort();
    let mut different = 0;
    for file in files {
        let upstream = std::fs::read_to_string(file.with_extension("txt")).unwrap();
        let bytes = std::fs::read(&file).unwrap();
        let context = GraphicsContext::new();
        let mut expected = Vec::new();
        let mut first = 0;
        for polygon in Reader(&bytes) {
            let ends = polygon.holes.iter().skip(1).copied();
            let ends = ends.chain([polygon.points.len() as u32]);
            let narrow = |points: &[[f64; 2]]| -> Vec<f32> {
                points.iter().flatten().map(|value| *value as f32).collect()
            };
            let outline = polygon
                .holes
                .first()
                .map_or(polygon.points.len(), |hole| *hole as usize);
            context
                .poly(narrow(&polygon.points[..outline]), true)
                .fill(0xff_0000);
            for (start, end) in polygon.holes.iter().zip(ends) {
                context.poly(narrow(&polygon.points[*start as usize..end as usize]), true);
            }
            if !polygon.holes.is_empty() {
                context.cut();
            }
            expected.extend(polygon.indices.iter().map(|index| first + index));
            first += polygon.points.len() as u32;
        }
        let start = Instant::now();
        let mut library = TextureLibrary::default();
        let geometry = context.geometry(false, &mut library, &mut Counters::default());
        let duration = start.elapsed().as_secs_f64() * 1000.0;
        let run = &geometry.runs()[0];
        let is_same = geometry.indices(&run.indices) == expected;
        different += usize::from(!is_same);
        println!(
            "{}: {duration:.1} ms, upstream {upstream} ms, {} instead of {} indices{}",
            file.file_stem().unwrap().display(),
            run.indices.len(),
            expected.len(),
            if is_same { "" } else { ", DIFFERENT" },
        );
    }
    assert_eq!(different, 0);
}

//! Compares the graphics that SVG documents are turned into, and the textures of gradients, with those of PixiJS.
//!
//! ```sh
//! node crates/rpixi-core/src/graphics/compare/browser.mjs reference/npm/pixi.js/dist/pixi.js /tmp/images \
//!     reference/pixijs/examples/assets/tiger.svg reference/pixijs/tests/visual/assets/*.svg
//! RPIXI_GRAPHICS_IMAGES=/tmp/images cargo test --release -p rpixi-core --lib -- --ignored --nocapture compare::browser
//! ```

use std::path::PathBuf;

use super::{Expected, Report, check_batches, largest_difference};
use crate::graphics::{GraphicsContext, gradient};
use crate::interface::{
    ColorStop, Counters, Gradient, GradientKind, GradientOptions, TextureLibrary, TextureSpace,
    WrapMode,
};
use crate::math::Point;

fn directory() -> PathBuf {
    let variable = std::env::var("RPIXI_GRAPHICS_IMAGES");
    variable.expect("RPIXI_GRAPHICS_IMAGES is not set").into()
}

fn premultiplied(pixels: &[u8]) -> Vec<[f32; 4]> {
    let pixels = pixels.as_chunks::<4>().0.iter();
    let pixels = pixels.map(|pixel| {
        let [red, green, blue, alpha] = pixel.map(|value| f32::from(value) / 255.0);
        [red * alpha, green * alpha, blue * alpha, alpha]
    });
    pixels.collect()
}

struct Difference {
    /// Average over all channels, in percent
    mean: f32,
    /// Pixels of which a channel differs by more than a quarter, in percent
    wrong: f32,
}

fn compare(own: &[[f32; 4]], expected: &[[f32; 4]]) -> Difference {
    let mut sum = 0.0;
    let mut wrong = 0;
    for (own, expected) in own.iter().zip(expected) {
        let differences = [0, 1, 2, 3].map(|channel| (own[channel] - expected[channel]).abs());
        sum += differences.iter().sum::<f32>();
        wrong += usize::from(differences.iter().any(|difference| *difference > 0.25));
    }
    let count = own.len() as f32;
    Difference {
        mean: sum / count / 4.0 * 100.0,
        wrong: wrong as f32 / count * 100.0,
    }
}

#[test]
#[ignore = "needs the output of browser.mjs"]
fn documents_are_turned_into_graphics_like_upstream() {
    let directory = directory();
    let list = std::fs::read_to_string(directory.join("documents.txt")).unwrap();
    let mut report = Report::default();
    let mut failures = 0;
    for name in list.lines() {
        let text = std::fs::read_to_string(directory.join(format!("{name}.svg"))).unwrap();
        let wanted = std::fs::read_to_string(directory.join(format!("{name}.upstream"))).unwrap();
        let context = GraphicsContext::new();
        let result = context.svg(&text);
        if let Some(reason) = wanted.strip_prefix("failed") {
            println!("{name}: {result:?}, upstream:{reason}");
            failures += 1;
            continue;
        }
        if let Err(error) = result {
            report.differ(name, "error", &error.to_string());
            continue;
        }
        let lines: Vec<_> = wanted.lines().map(str::to_owned).collect();
        let mut expected = Expected {
            lines: lines.into_iter(),
        };
        let bounds = context.bounds();
        let own = [bounds.min_x, bounds.min_y, bounds.max_x, bounds.max_y];
        let wanted = expected.next("bounds");
        if largest_difference(&own, &wanted) > 0.01 {
            report.differ(name, "bounds", &format!("{own:?} instead of {wanted:?}"));
        }
        let mut counters = Counters::default();
        let geometry = context.geometry(false, &mut TextureLibrary::default(), &mut counters);
        check_batches(&mut report, name, &geometry, &mut expected, false);
    }
    println!("upstream failed {failures} times");
    report.print();
}

#[test]
#[ignore = "needs the output of browser.mjs"]
fn gradients_are_like_upstream() {
    let directory = directory();
    let list = std::fs::read_to_string(directory.join("gradients.txt")).unwrap();
    let mut failures = Vec::new();
    for (index, line) in list.lines().enumerate() {
        let words: Vec<_> = line.split(' ').collect();
        let v: Vec<f32> = words[3..]
            .iter()
            .map(|word| word.parse().unwrap())
            .collect();
        let options = GradientOptions {
            space: if words[1] == "global" {
                TextureSpace::Global
            } else {
                TextureSpace::Local
            },
            wrap: match words[2] {
                "repeat" => WrapMode::Repeat,
                "mirror-repeat" => WrapMode::MirrorRepeat,
                _ => WrapMode::ClampToEdge,
            },
            texture_size: v[0] as u32,
        };
        let point = |index: usize| Point::new(v[index], v[index + 1]);
        let (kind, stops) = if words[0] == "linear" {
            let kind = GradientKind::Linear {
                start: point(9),
                end: point(11),
            };
            (kind, 13)
        } else {
            let kind = GradientKind::Radial {
                center: point(9),
                inner_radius: v[11],
                outer_center: point(12),
                outer_radius: v[14],
                scale: v[15],
                rotation: v[16],
            };
            (kind, 17)
        };
        let stops = v[stops..].as_chunks::<5>().0.iter();
        let stops = stops.map(|[offset, red, green, blue, alpha]| ColorStop {
            offset: *offset,
            color: [*red, *green, *blue, *alpha],
        });
        let gradient = Gradient::new(kind, stops.collect(), options);

        let size = gradient::size(&gradient);
        if [size.x, size.y] != [v[7], v[8]] {
            failures.push(format!("{index}: size {size:?}"));
            continue;
        }
        let matrix = gradient::gradient_matrix(&gradient);
        let matrix = [matrix.a, matrix.b, matrix.c, matrix.d, matrix.tx, matrix.ty];
        let is_same = |(a, b): (&f32, &f32)| (a - b).abs() <= 1e-4 + (b.abs() * 1e-4);
        if !matrix.iter().zip(&v[1..7]).all(is_same) {
            failures.push(format!(
                "{index}: matrix {matrix:?} instead of {:?}",
                &v[1..7]
            ));
        }
        let path = directory.join(format!("gradient-{index}.rgba"));
        let expected = premultiplied(&std::fs::read(path).unwrap());
        let own = premultiplied(&gradient::pixels(&gradient));
        let Difference { mean, wrong } = compare(&own, &expected);
        let differences = own.as_flattened().iter().zip(expected.as_flattened());
        let differences = differences.map(|(own, expected)| (own - expected).abs() * 255.0);
        let largest = differences.fold(0.0, f32::max);
        println!(
            "{index} {} {}: {mean:.3} % on average, {largest:.1} of 255 at most, {wrong:.2} % wrong",
            words[0], words[3]
        );
        if mean > 0.5 || wrong > 0.5 {
            failures.push(format!("{index}: {mean:.3} % and {wrong:.2} %"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

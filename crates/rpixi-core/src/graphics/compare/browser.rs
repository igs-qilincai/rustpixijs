//! Compares images of SVG documents with those of Chrome, and textures of gradients with those of PixiJS.
//!
//! ```sh
//! node crates/rpixi-core/src/graphics/compare/browser.mjs reference/npm/pixi.js/dist/pixi.js /tmp/images \
//!     reference/pixijs/examples/assets/tiger.svg reference/pixijs/tests/visual/assets/*.svg
//! RPIXI_GRAPHICS_IMAGES=/tmp/images cargo test --release -p rpixi-core --lib -- --ignored --nocapture compare::browser
//! ```
//!
//! The images drawn here are written to the same directory as `*.own.rgba`.

use std::path::{Path, PathBuf};

use super::{Expected, Report, check_batches, largest_difference};
use crate::graphics::build::{GraphicsGeometry, Source};
use crate::graphics::{GraphicsContext, SvgDocument, gradient};
use crate::interface::{
    ColorStop, Counters, Gradient, GradientKind, GradientOptions, TextureLibrary, TextureSpace,
    WrapMode,
};
use crate::math::Point;

/// Samples of a pixel in each direction.
const SAMPLES: usize = 8;

fn directory() -> PathBuf {
    let variable = std::env::var("RPIXI_GRAPHICS_IMAGES");
    variable.expect("RPIXI_GRAPHICS_IMAGES is not set").into()
}

struct Sampler {
    pixels: Vec<u8>,
    size: [usize; 2],
    wrap: WrapMode,
}

impl Sampler {
    fn new(gradient: &Gradient) -> Self {
        let Point { x, y } = gradient::size(gradient);
        Self {
            pixels: gradient::pixels(gradient),
            size: [x as usize, y as usize],
            wrap: gradient.options().wrap,
        }
    }

    /// Linear filtering of premultiplied colors
    fn sample(&self, uv: [f32; 2]) -> [f32; 4] {
        let place = [0, 1].map(|axis| (uv[axis] * self.size[axis] as f32) - 0.5);
        let texel = |axis: usize, index: i64| {
            let size = self.size[axis] as i64;
            let index = match self.wrap {
                WrapMode::ClampToEdge => index.clamp(0, size - 1),
                WrapMode::Repeat => index.rem_euclid(size),
                WrapMode::MirrorRepeat => {
                    let index = index.rem_euclid(size * 2);
                    index.min((size * 2) - 1 - index)
                }
            };
            index as usize
        };
        let mut color = [0.0; 4];
        for corner in 0..4 {
            let offset = [corner % 2, corner / 2];
            let [x, y] = [0, 1].map(|axis| texel(axis, place[axis].floor() as i64 + offset[axis]));
            let weights = [0, 1].map(|axis| {
                let part = place[axis] - place[axis].floor();
                if offset[axis] == 1 { part } else { 1.0 - part }
            });
            let pixel = &self.pixels[((y * self.size[0]) + x) * 4..][..4];
            let alpha = f32::from(pixel[3]) / 255.0;
            for channel in 0..4 {
                let value = f32::from(pixel[channel]) / 255.0;
                let value = if channel == 3 { alpha } else { value * alpha };
                color[channel] += value * weights[0] * weights[1];
            }
        }
        color
    }
}

/// Draws triangles like a GPU with many samples per pixel. Returns premultiplied colors.
fn rasterize(geometry: &GraphicsGeometry, [width, height]: [usize; 2]) -> Vec<[f32; 4]> {
    let stride = width * SAMPLES;
    let mut samples = vec![[0.0_f32; 4]; stride * height * SAMPLES];
    for run in geometry.runs() {
        let sampler = match &run.source {
            Source::Gradient(gradient) => Some(Sampler::new(gradient)),
            _ => None,
        };
        let positions = geometry.positions(&run.vertices);
        let uvs = geometry.uvs(&run.vertices);
        let colors = geometry.colors(run);
        for triangle in geometry.indices(&run.indices).as_chunks::<3>().0 {
            let corner = |index: usize| {
                positions[triangle[index] as usize].map(|value| f64::from(value) * SAMPLES as f64)
            };
            let [mut a, mut b, c] = [corner(0), corner(1), corner(2)];
            let cross = |a: [f64; 2], b: [f64; 2], c: [f64; 2]| {
                ((b[0] - a[0]) * (c[1] - a[1])) - ((b[1] - a[1]) * (c[0] - a[0]))
            };
            let mut area = cross(a, b, c);
            let mut order = [0, 1, 2];
            if area < 0.0 {
                std::mem::swap(&mut a, &mut b);
                order.swap(0, 1);
                area = -area;
            }
            if area.is_nan() || area == 0.0 {
                continue;
            }
            // Samples on an edge belong to only one of the triangles beside it.
            let is_inside = |value: f64, from: [f64; 2], to: [f64; 2]| {
                let is_top_left = to[1] < from[1] || (to[1] == from[1] && to[0] > from[0]);
                value > 0.0 || (value == 0.0 && is_top_left)
            };
            let range = |axis: usize, limit: usize| {
                let low = a[axis].min(b[axis]).min(c[axis]) - 0.5;
                let high = a[axis].max(b[axis]).max(c[axis]) - 0.5;
                low.ceil().max(0.0) as usize..((high.floor() + 1.0).max(0.0) as usize).min(limit)
            };
            let color = |index: usize| {
                let index = triangle[order[index]] as usize;
                colors.unwrap_or_else(|colors| colors[index])
            };
            let [red, green, blue, alpha] = color(0);
            let color = [red * alpha, green * alpha, blue * alpha, alpha];
            for y in range(1, height * SAMPLES) {
                for x in range(0, stride) {
                    let point = [x as f64 + 0.5, y as f64 + 0.5];
                    let weights = [cross(b, c, point), cross(c, a, point), cross(a, b, point)];
                    if !(is_inside(weights[0], b, c)
                        && is_inside(weights[1], c, a)
                        && is_inside(weights[2], a, b))
                    {
                        continue;
                    }
                    let mut color = color;
                    if let Some(sampler) = &sampler {
                        let mut uv = [0.0; 2];
                        for (weight, index) in weights.iter().zip(order) {
                            let own = uvs[triangle[index] as usize];
                            uv[0] += own[0] * (weight / area) as f32;
                            uv[1] += own[1] * (weight / area) as f32;
                        }
                        let texel = sampler.sample(uv);
                        color = std::array::from_fn(|channel| color[channel] * texel[channel]);
                    }
                    let sample = &mut samples[(y * stride) + x];
                    for channel in 0..4 {
                        sample[channel] = color[channel] + (sample[channel] * (1.0 - color[3]));
                    }
                }
            }
        }
    }
    let pixel = |index: usize| {
        let (x, y) = (index % width * SAMPLES, index / width * SAMPLES);
        let mut sum = [0.0; 4];
        for row in y..y + SAMPLES {
            for sample in &samples[(row * stride) + x..][..SAMPLES] {
                for channel in 0..4 {
                    sum[channel] += sample[channel];
                }
            }
        }
        sum.map(|value| value / (SAMPLES * SAMPLES) as f32)
    };
    (0..width * height).map(pixel).collect()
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

fn write_image(path: &Path, pixels: &[[f32; 4]]) {
    let bytes = pixels.iter().flat_map(|[red, green, blue, alpha]| {
        let straight = |value: &f32| if *alpha > 0.0 { value / alpha } else { 0.0 };
        let color = [straight(red), straight(green), straight(blue), *alpha];
        color.map(|value| (value * 255.0).round().clamp(0.0, 255.0) as u8)
    });
    std::fs::write(path, bytes.collect::<Vec<_>>()).unwrap();
}

#[test]
#[ignore = "needs the output of browser.mjs"]
fn documents_look_like_in_chrome() {
    let directory = directory();
    let list = std::fs::read_to_string(directory.join("documents.txt")).unwrap();
    let mut failures = Vec::new();
    for line in list.lines() {
        let words: Vec<_> = line.split(' ').collect();
        let name = words[0];
        let numbers: Vec<usize> = words[1..]
            .iter()
            .map(|word| word.parse().unwrap())
            .collect();
        let size = [numbers[2], numbers[3]];
        let text = std::fs::read_to_string(directory.join(format!("{name}.svg"))).unwrap();
        let pixels = std::fs::read(directory.join(format!("{name}.rgba"))).unwrap();
        let expected = premultiplied(&pixels);

        let document = SvgDocument::parse(&text).unwrap();
        let own_size = document.size();
        let context: GraphicsContext = document.draw_image(size[0] as f32, size[1] as f32);
        let mut counters = Counters::default();
        let geometry = context.geometry(false, &mut TextureLibrary::default(), &mut counters);
        let own = rasterize(&geometry, size);
        write_image(&directory.join(format!("{name}.own.rgba")), &own);

        let Difference { mean, wrong } = compare(&own, &expected);
        let triangles: usize = geometry
            .runs()
            .iter()
            .map(|run| run.indices.len() / 3)
            .sum();
        println!("{name}: {mean:.3} % on average, {wrong:.3} % wrong, {triangles} triangles");
        if own_size != Point::new(numbers[0] as f32, numbers[1] as f32) {
            failures.push(format!(
                "{name}: size {own_size:?} instead of {:?}",
                &numbers[..2]
            ));
        }
        // Edges between repetitions are not smooth in Chrome.
        let most_wrong = if name == "radial-spread" { 1.5 } else { 0.5 };
        if mean > 0.8 || wrong > most_wrong {
            failures.push(format!("{name}: {mean:.3} % and {wrong:.3} %"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
#[ignore = "needs the output of browser.mjs"]
fn documents_are_turned_into_graphics_like_upstream() {
    let directory = directory();
    let list = std::fs::read_to_string(directory.join("documents.txt")).unwrap();
    let mut report = Report::default();
    let mut failures = 0;
    for line in list.lines() {
        let name = line.split(' ').next().unwrap();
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

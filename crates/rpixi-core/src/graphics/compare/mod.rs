//! Compares random graphics with PixiJS.
//!
//! These differences are expected, and the names of their kinds end with the reason:
//!
//! - (elliptical arcs): PixiJS divides half an ellipse into two or three curves, depending on the last bit.
//! - (NaN): what has no place is not drawn, but some of it is left out.
//! - (no area): the joins of a line without a width depend on rounding.
//! - "on an edge", "crosses itself": rounding decides about these points and polygons.
//!
//! ```sh
//! node crates/rpixi-core/src/graphics/compare/upstream.mjs reference/npm/pixi.js/dist/pixi.mjs /tmp/cases.txt 5000
//! RPIXI_GRAPHICS_CASES=/tmp/cases.txt cargo test --release -p rpixi-core --lib -- --ignored --nocapture graphics::compare
//! ```
//!
//! `RPIXI_GRAPHICS_CASE='case 1, batch 4'` prints the vertices and indices of that batch.

mod browser;
mod polygons;
mod speed;

use std::collections::BTreeMap;
use std::fmt::Write;
use std::io::{BufRead, BufReader};
use std::rc::Rc;

use super::build::{Batch, GraphicsGeometry, Source};
use super::{
    GraphicsContext, GraphicsInstruction, GraphicsPath, RoundedPoint, build_geometry_from_path,
};
use crate::interface::{
    ColorStop, Counters, FillStyle, Gradient, GradientKind, GradientOptions, LineCap, LineJoin,
    Paint, Pattern, StrokeStyle, Texture, TextureDescriptor, TextureFrame, TextureLibrary,
    TextureSpace, Topology, WrapMode,
};
use crate::math::{GroupD8, Matrix, Point};
use crate::shapes::Rectangle;

/// Of each case. The points after them are on edges.
const RANDOM_POINTS: usize = 24;

type Words<'a> = std::str::SplitAsciiWhitespace<'a>;

fn numbers(words: Words<'_>) -> Vec<f32> {
    words.map(number).collect()
}

fn number(word: &str) -> f32 {
    match word {
        "Infinity" => f32::INFINITY,
        "-Infinity" => f32::NEG_INFINITY,
        "undefined" => f32::NAN,
        word => word.parse().unwrap(),
    }
}

fn next(words: &mut Words<'_>) -> f32 {
    number(words.next().unwrap())
}

fn matrix(words: &mut Words<'_>) -> Option<Matrix> {
    let a = words.next().filter(|word| *word != "-")?;
    let [b, c, d, tx, ty] = std::array::from_fn(|_| next(words));
    Some(Matrix::new(number(a), b, c, d, tx, ty))
}

fn space(word: f32) -> TextureSpace {
    if word == 1.0 {
        TextureSpace::Global
    } else {
        TextureSpace::Local
    }
}

fn color(value: f32) -> [f32; 3] {
    let [_, r, g, b] = (value as u32).to_be_bytes();
    [r, g, b].map(|channel| f32::from(channel) / 255.0)
}

fn textures(library: &mut TextureLibrary) -> [Texture; 3] {
    let mut texture = |width, height, frame| {
        let pixels = vec![0; (width * height * 4) as usize];
        let id = library
            .create(TextureDescriptor::new(width, height), pixels)
            .unwrap();
        Texture::new(id, frame)
    };
    [
        texture(64, 32, TextureFrame::default()),
        texture(
            128,
            128,
            TextureFrame {
                frame: Some(Rectangle::new(16.0, 32.0, 40.0, 24.0)),
                ..TextureFrame::default()
            },
        ),
        texture(
            128,
            64,
            TextureFrame {
                frame: Some(Rectangle::new(8.0, 4.0, 20.0, 48.0)),
                orig: Some(Rectangle::new(0.0, 0.0, 48.0, 20.0)),
                rotate: GroupD8::from_index(2).unwrap(),
                ..TextureFrame::default()
            },
        ),
    ]
}

fn fill(words: &mut Words<'_>, textures: &[Texture; 3]) -> FillStyle {
    let kind = words.next().unwrap();
    let mut style = FillStyle::default();
    if matches!(kind, "color" | "texture") {
        style.color = color(words.next().unwrap().parse::<u32>().unwrap() as f32);
    }
    style.alpha = next(words);
    style.paint = match kind {
        "color" => Paint::Solid,
        "texture" => Paint::Texture {
            texture: textures[next(words) as usize].clone(),
            space: space(next(words)),
            matrix: matrix(words),
        },
        "pattern" => Paint::Pattern(Rc::new(Pattern {
            space: space(next(words)),
            transform: matrix(words).unwrap(),
            ..Pattern::new(textures[next(words) as usize].clone())
        })),
        _ => {
            let options = GradientOptions {
                space: space(next(words)),
                wrap: if next(words) == 1.0 {
                    WrapMode::Repeat
                } else {
                    WrapMode::ClampToEdge
                },
                texture_size: next(words) as u32,
            };
            let mut point = || Point::new(next(words), next(words));
            let kind = if kind == "linear" {
                GradientKind::Linear {
                    start: point(),
                    end: point(),
                }
            } else {
                GradientKind::Radial {
                    center: point(),
                    inner_radius: next(words),
                    outer_center: Point::new(next(words), next(words)),
                    outer_radius: next(words),
                    scale: 1.0,
                    rotation: 0.0,
                }
            };
            let stop = ColorStop {
                offset: 0.0,
                color: [1.0, 0.0, 0.0, 1.0],
            };
            Paint::Gradient(Rc::new(Gradient::new(kind, vec![stop], options)))
        }
    };
    style
}

fn stroke(words: &mut Words<'_>, textures: &[Texture; 3]) -> StrokeStyle {
    StrokeStyle {
        width: next(words),
        alignment: next(words),
        cap: match words.next().unwrap() {
            "round" => LineCap::Round,
            "square" => LineCap::Square,
            _ => LineCap::Butt,
        },
        join: match words.next().unwrap() {
            "round" => LineJoin::Round,
            "bevel" => LineJoin::Bevel,
            _ => LineJoin::Miter,
        },
        miter_limit: next(words),
        pixel_line: next(words) == 1.0,
        fill: fill(words, textures),
    }
}

fn draw_in_path(path: &mut GraphicsPath, name: &str, v: &[f32]) {
    _ = match name {
        "moveTo" => path.move_to(v[0], v[1]),
        "lineTo" => path.line_to(v[0], v[1]),
        "closePath" => path.close_path(),
        "rect" => path.rect(v[0], v[1], v[2], v[3]),
        "circle" => path.circle(v[0], v[1], v[2]),
        "ellipse" => path.ellipse(v[0], v[1], v[2], v[3]),
        "poly" => path.poly(&v[1..], v[0] == 1.0),
        "star" => path.star(v[0], v[1], v[2] as u32, v[3], v[4], v[5]),
        name => panic!("{name}"),
    };
}

/// Returns `false` if the line is no command. `paths` are those that were started, each inside of the one before.
fn draw(
    context: &GraphicsContext,
    paths: &mut Vec<GraphicsPath>,
    line: &str,
    textures: &[Texture; 3],
) -> bool {
    let mut words = line.split_ascii_whitespace();
    let name = words.next().unwrap();
    match name {
        "startPath" => {
            let mut path = GraphicsPath::new();
            path.check_for_holes = next(&mut words) == 1.0;
            paths.push(path);
            return true;
        }
        "endPath" => {
            let mut path = paths.pop().unwrap();
            let matrix = matrix(&mut words);
            if let Some(outer) = paths.last_mut() {
                outer.add_path(&path, matrix);
            } else {
                if let Some(matrix) = matrix {
                    path.transform(&matrix);
                }
                context.path(&path);
            }
            return true;
        }
        "fill" => {
            context.fill(fill(&mut words, textures));
            return true;
        }
        "stroke" => {
            context.stroke(stroke(&mut words, textures));
            return true;
        }
        "svgPath" => {
            let check_for_holes = next(&mut words) == 1.0;
            let matrix = matrix(&mut words);
            let (_, data) = line.split_at(line.find('M').unwrap());
            let mut path = GraphicsPath::from_svg(data).unwrap();
            path.check_for_holes = check_for_holes;
            if let Some(matrix) = matrix {
                path.transform(&matrix);
            }
            context.path(&path);
            return true;
        }
        "roundShape" => {
            let radius = next(&mut words);
            let use_quadratic = next(&mut words) == 1.0;
            let mut optional = || Some(words.next()?).filter(|word| *word != "-").map(number);
            let smoothness = optional();
            let mut points = Vec::new();
            while let Some(x) = words.next() {
                points.push(RoundedPoint {
                    x: number(x),
                    y: next(&mut words),
                    radius: words.next().filter(|word| *word != "-").map(number),
                });
            }
            context.round_shape(points, radius, use_quadratic, smoothness);
            return true;
        }
        "bounds" => return false,
        _ => {}
    }
    let smoothness = line
        .split_ascii_whitespace()
        .last()
        .filter(|last| *last != "-")
        .map(|last| last.parse().unwrap_or(0.0));
    let values = words.filter(|word| *word != "-").map(number);
    let v: Vec<f32> = values.collect();
    if let Some(path) = paths.last_mut() {
        draw_in_path(path, name, &v);
        return true;
    }
    // Some shapes can end with a matrix.
    let matrix_at = |start: usize| {
        let values = v.get(start..start + 6)?;
        Some(Matrix::new(
            values[0], values[1], values[2], values[3], values[4], values[5],
        ))
    };
    match name {
        "setTransform" => context.set_transform(matrix_at(0).unwrap()),
        "transform" => context.transform(&matrix_at(0).unwrap()),
        "resetTransform" => context.reset_transform(),
        "translate" => context.translate(v[0], v[1]),
        "scale" => context.scale(v[0], v[1]),
        "rotate" => context.rotate(v[0]),
        "save" => context.save(),
        "restore" => context.restore(),
        "moveTo" => context.move_to(v[0], v[1]),
        "lineTo" => context.line_to(v[0], v[1]),
        "quadraticCurveTo" => context.quadratic_curve_to(v[0], v[1], v[2], v[3], smoothness),
        "bezierCurveTo" => context.bezier_curve_to(v[0], v[1], v[2], v[3], v[4], v[5], smoothness),
        "arc" => context.arc(v[0], v[1], v[2], v[3], v[4], v[5] == 1.0),
        "arcTo" => context.arc_to(v[0], v[1], v[2], v[3], v[4]),
        "arcToSvg" => context.arc_to_svg(v[0], v[1], v[2], v[3] == 1.0, v[4] == 1.0, v[5], v[6]),
        "closePath" => context.close_path(),
        "rect" => context.rect(v[0], v[1], v[2], v[3]),
        "roundRect" => context.round_rect(v[0], v[1], v[2], v[3], v[4]),
        "circle" => context.circle(v[0], v[1], v[2]),
        "ellipse" => context.ellipse(v[0], v[1], v[2], v[3]),
        "poly" => context.poly(&v[1..], v[0] == 1.0),
        "regularPoly" => context.regular_poly(v[0], v[1], v[2], v[3] as u32, v[4], matrix_at(5)),
        "roundPoly" => context.round_poly(v[0], v[1], v[2], v[3] as u32, v[4], v[5]),
        "filletRect" => context.fillet_rect(v[0], v[1], v[2], v[3], v[4]),
        "chamferRect" => context.chamfer_rect(v[0], v[1], v[2], v[3], v[4], matrix_at(5)),
        "star" => context.star(v[0], v[1], v[2] as u32, v[3], v[4], v[5]),
        "cut" => context.cut(),
        "image" => {
            let size = |value: f32| Some(value).filter(|value| *value != 0.0);
            let texture = &textures[v[0] as usize];
            let tint = line.split_ascii_whitespace().nth(2).unwrap();
            let tint: u32 = tint.parse().unwrap();
            context.texture(texture, tint, v[2], v[3], size(v[4]), size(v[5]))
        }
        name => panic!("{name}"),
    };
    true
}

/// Whether two numbers are the same except for rounding.
fn is_close(a: f32, b: f32, scale: f32) -> bool {
    (a.is_nan() && b.is_nan()) || a == b || (a - b).abs() <= 2e-4 + (scale * 2e-5)
}

fn largest_difference(a: &[f32], b: &[f32]) -> f32 {
    let differences = a.iter().zip(b).map(|(a, b)| {
        if a.is_nan() && b.is_nan() || a == b {
            0.0
        } else if a.is_nan() || b.is_nan() {
            f32::INFINITY
        } else {
            (a - b).abs()
        }
    });
    differences.fold(0.0, f32::max)
}

fn covered_area(positions: &[f32], indices: &[u32]) -> f64 {
    let at = |index: u32| {
        let index = index as usize * 2;
        [positions[index], positions[index + 1]].map(f64::from)
    };
    let (triangles, _) = indices.as_chunks::<3>();
    let areas = triangles.iter().map(|triangle| {
        let [a, b, c] = triangle.map(at);
        (((b[0] - a[0]) * (c[1] - a[1])) - ((b[1] - a[1]) * (c[0] - a[0]))).abs() / 2.0
    });
    areas.sum()
}

/// Whether the edges cross or touch each other, or turn back. Holes count as part of the outline.
fn crosses_itself(points: &[[f32; 2]]) -> bool {
    let count = points.len();
    let point = |index: usize| points[index % count].map(f64::from);
    let side = |a: [f64; 2], b: [f64; 2], c: [f64; 2]| {
        ((b[0] - a[0]) * (c[1] - a[1])) - ((b[1] - a[1]) * (c[0] - a[0]))
    };
    (0..count).any(|i| {
        let (a, b) = (point(i), point(i + 1));
        let c = point(i + 2);
        let turn = ((b[0] - a[0]) * (c[0] - b[0])) + ((b[1] - a[1]) * (c[1] - b[1]));
        a.iter().any(|value| value.is_nan())
            || side(a, b, c).abs() <= -1e-5 * turn
            || (i + 2..count + usize::from(i > 0) - 1).any(|j| {
                let (c, d) = (point(j), point(j + 1));
                side(a, b, c) * side(a, b, d) <= 0.0 && side(c, d, a) * side(c, d, b) <= 0.0
            })
    })
}

/// Everything that a case is expected to give, by name.
struct Expected {
    lines: std::vec::IntoIter<String>,
}

impl Expected {
    /// Leaves out lines until one starts with this.
    fn skip_to(&mut self, start: &str) -> bool {
        let mut lines = self.lines.as_slice().iter();
        let position = lines.position(|line| line.starts_with(start));
        if let Some(count) = position {
            _ = self.lines.by_ref().take(count).count();
        }
        position.is_some()
    }

    fn next(&mut self, name: &str) -> Vec<f32> {
        let line = self.lines.next().unwrap();
        let mut words = line.split_ascii_whitespace();
        assert_eq!(words.next(), Some(name));
        numbers(words)
    }
}

#[derive(Default)]
struct Report {
    /// Upstream divides half an ellipse into two or three curves, depending on the last bit.
    has_elliptical_arcs: bool,
    /// Whether a shape of this case covers the same area with another number of points because of that.
    has_other_curves: bool,
    /// Tells apart what is known to depend on rounding.
    suffix: &'static str,
    /// How often each kind of difference was found, with the first few cases.
    differences: BTreeMap<String, (usize, String)>,
    batches: usize,
    vertices: usize,
    points: usize,
    meshes: usize,
    smooth_polygons: usize,
    same_indices: usize,
    largest_position_difference: f32,
}

impl Report {
    fn print(&self) {
        println!(
            "{} batches with {} vertices, {} with the same indices, {} points, {} meshes",
            self.batches, self.vertices, self.same_indices, self.points, self.meshes
        );
        println!(
            "largest difference of a position: {}",
            self.largest_position_difference
        );
        for (kind, (count, examples)) in &self.differences {
            println!("{kind}: {count}{examples}");
        }
    }

    const fn curve_suffix(&self) -> &'static str {
        if self.has_other_curves {
            " (elliptical arcs)"
        } else {
            ""
        }
    }

    fn differ(&mut self, case: &str, kind: &str, detail: &str) {
        let kind = format!("{kind}{}", self.suffix);
        let (count, examples) = self.differences.entry(kind).or_default();
        *count += 1;
        if *count <= 6 {
            write!(examples, "\n    {case}: {detail}").unwrap();
        }
    }
}

/// Whether to print everything about a batch.
fn is_wanted(case: &str) -> bool {
    std::env::var("RPIXI_GRAPHICS_CASE").is_ok_and(|wanted| wanted == case)
}

fn check_batches(
    report: &mut Report,
    case: &str,
    geometry: &GraphicsGeometry,
    expected: &mut Expected,
    is_smooth: bool,
) {
    let prefix = if is_smooth { "smooth " } else { "" };
    let count = expected.next(if is_smooth { "smooth" } else { "batches" })[0] as usize;
    let batches: Vec<(&super::build::Run, &Batch)> = geometry
        .runs()
        .iter()
        .flat_map(|run| {
            geometry
                .run_batches(run)
                .iter()
                .map(move |batch| (run, batch))
        })
        .collect();
    if batches.len() != count {
        let detail = format!("{} instead of {count}", batches.len());
        report.differ(case, &format!("{prefix}number of batches"), &detail);
        return;
    }
    for (index, (run, batch)) in batches.into_iter().enumerate() {
        report.suffix = report.curve_suffix();
        let case = format!("{case}, batch {index}");
        let line = expected.next("batch");
        report.batches += 1;
        let [red, green, blue] = color(line[1]);
        if largest_difference(&batch.color, &[red, green, blue, line[2]]) > 1e-6 {
            report.differ(&case, &format!("{prefix}color"), &format!("{line:?}"));
        }
        let first = batch.vertices.start - run.vertices.start;
        let actual = geometry.indices(&batch.indices).iter();
        let actual: Vec<u32> = actual.map(|index| index - first).collect();
        let own_positions = geometry.positions(&batch.vertices).as_flattened();
        report.vertices += batch.vertices.len();

        if is_smooth {
            let vertices = expected.next("vertices");
            let style = expected.next("style");
            let matrix = expected.next("matrix");
            let stride = if matrix.is_empty() { 10 } else { 16 };
            let range =
                batch.vertices.start - run.vertices.start..batch.vertices.end - run.vertices.start;
            let extras = geometry.extras(run);
            let mut wanted = Vec::new();
            for vertex in vertices.as_chunks::<10>().0 {
                let [
                    prev_x,
                    prev_y,
                    x1,
                    y1,
                    x2,
                    y2,
                    next_x,
                    next_y,
                    travel,
                    joint,
                ] = *vertex;
                wanted.push([
                    x1, y1, prev_x, prev_y, x2, y2, next_x, next_y, travel, joint,
                ]);
            }
            if vertices.iter().any(|value| value.is_nan()) {
                report.suffix = " (NaN)";
            }
            let packed = (1.0 - style[2]) + style[1].clamp(0.0, 0.999);
            let mut difference = 0.0_f32;
            if wanted.len() == range.len() {
                for (index, wanted) in wanted.iter().enumerate() {
                    let extra = &extras[(range.start as usize + index) * stride..][..stride];
                    let position = &own_positions[index * 2..][..2];
                    difference = difference
                        .max(largest_difference(position, &wanted[..2]))
                        .max(largest_difference(&extra[..8], &wanted[2..]))
                        .max(largest_difference(&extra[8..10], &[style[0], packed]));
                    if !matrix.is_empty() {
                        for (a, b) in extra[10..].iter().zip(&matrix) {
                            if !is_close(*a, *b, b.abs()) {
                                difference = f32::INFINITY;
                            }
                        }
                    }
                }
            }
            if is_wanted(&case) {
                println!("{case}, smooth: {actual:?}");
                for wanted in &wanted {
                    println!("expected {wanted:?}");
                }
                for (position, extra) in own_positions
                    .chunks(2)
                    .zip(extras.chunks(stride).skip(range.start as usize))
                {
                    println!("actual {position:?} {:?}", &extra[..8]);
                }
            }
            let largest = vertices
                .iter()
                .fold(0.0_f32, |max, value| max.max(value.abs()));
            let indices: Vec<_> = expected.next("indices").iter().map(|i| *i as u32).collect();
            if actual == indices {
                report.same_indices += 1;
            }
            // Joint 24 only appears in polygons that earcut divided.
            let is_cut = |vertex: &[f32; 10]| vertex[9] >= 384.0 && vertex[9] < 400.0;
            if wanted.first().is_some_and(is_cut) {
                report.smooth_polygons += 1;
                if actual.len() != indices.len() {
                    let detail = format!("{} instead of {}", actual.len(), indices.len());
                    report.differ(&case, "smooth triangles of a polygon", &detail);
                }
                continue;
            }
            if wanted.len() != range.len() {
                let detail = format!("{} instead of {}", range.len(), wanted.len());
                report.differ(&case, "smooth number of vertices", &detail);
            } else if difference > 0.01 + (largest * 1e-4) {
                report.differ(&case, "smooth vertices", &format!("by {difference}"));
            }
            if actual != indices && wanted.len() == range.len() {
                report.differ(&case, "smooth indices", "");
            }
            continue;
        }

        let positions = expected.next("positions");
        let uvs = expected.next("uvs");
        let indices: Vec<_> = expected.next("indices").iter().map(|i| *i as u32).collect();
        let is_line = line[0] == 1.0;
        if is_line != (run.topology == Topology::LineList) {
            report.differ(&case, "topology", "");
        }
        if is_wanted(&case) {
            println!("{case}: {own_positions:?}\n{actual:?}");
        }
        // Upstream leaves shapes in that have no place.
        if positions.iter().any(|value| value.is_nan()) {
            report.suffix = " (NaN)";
        }
        let difference = largest_difference(own_positions, &positions);
        if own_positions.len() != positions.len() || difference > 0.01 {
            let own = covered_area(own_positions, &actual);
            let wanted = covered_area(&positions, &indices);
            if report.has_elliptical_arcs && (own - wanted).abs() < 1.0 + (wanted * 0.05) {
                report.has_other_curves = true;
                report.suffix = report.curve_suffix();
            }
            // Rounding decides which join a line without a width has.
            if own.max(wanted) == 0.0 {
                report.suffix = " (no area)";
            }
        }
        if own_positions.len() != positions.len() {
            let detail = format!("{} instead of {}", own_positions.len(), positions.len());
            report.differ(&case, "number of positions", &detail);
            continue;
        }
        if difference.is_finite() {
            report.largest_position_difference = report.largest_position_difference.max(difference);
        }
        let largest = positions
            .iter()
            .fold(0.0_f32, |max, value| max.max(value.abs()));
        if difference > 0.001 + (largest * 1e-5) {
            report.differ(&case, "positions", &format!("by {difference} of {largest}"));
        }
        let own_uvs = geometry.uvs(&batch.vertices).as_flattened();
        let largest = uvs.iter().fold(0.0_f32, |max, value| max.max(value.abs()));
        let difference = largest_difference(own_uvs, &uvs);
        if difference > 1e-3 + (largest * 1e-4) {
            let source = match &run.source {
                Source::Solid => "solid",
                Source::Texture(_) => "texture",
                Source::Gradient(_) => "gradient",
            };
            let detail = format!("{source} by {difference} of {largest}");
            report.differ(&case, "texture coordinates", &detail);
        }
        if actual == indices {
            report.same_indices += 1;
            continue;
        }
        let (own, wanted) = if is_line {
            (0.0, 1.0)
        } else {
            (
                covered_area(own_positions, &actual),
                covered_area(&positions, &indices),
            )
        };
        if (own - wanted).abs() > 1.0 + (wanted * 1e-4) {
            let points: Vec<_> = positions.as_chunks::<2>().0.to_vec();
            let kind = if is_line {
                "indices of a line"
            } else if crosses_itself(&points) {
                "area, crosses itself"
            } else {
                "area"
            };
            let detail = format!(
                "area {own} instead of {wanted}, {} instead of {} indices",
                actual.len(),
                indices.len()
            );
            report.differ(&case, kind, &detail);
        }
    }
}

fn check_case(report: &mut Report, case: &str, lines: Vec<String>) {
    let mut library = TextureLibrary::default();
    let textures = textures(&mut library);
    let context = GraphicsContext::new();
    let mut paths = Vec::new();
    let count = lines
        .iter()
        .take_while(|line| draw(&context, &mut paths, line, &textures))
        .count();
    let has_arc = |line: &String| {
        line.starts_with("arcToSvg") || (line.starts_with("svgPath") && line.contains(['a', 'A']))
    };
    report.has_elliptical_arcs = lines.iter().any(has_arc);
    report.has_other_curves = false;
    let mut lines = lines.into_iter();
    _ = lines.by_ref().take(count).count();
    let mut expected = Expected { lines };
    let [wanted_bounds, points, hits] =
        ["bounds", "points", "hits"].map(|name| expected.next(name));

    let mut counters = Counters::default();
    let geometry = context.geometry(false, &mut library, &mut counters);
    check_batches(report, case, &geometry, &mut expected, false);
    report.suffix = report.curve_suffix();

    context.update_sizes(&library);
    let bounds = context.bounds();
    let actual = [bounds.min_x, bounds.min_y, bounds.max_x, bounds.max_y];
    let largest = wanted_bounds
        .iter()
        .fold(0.0_f32, |max, value| max.max(value.abs()));
    if largest_difference(&actual, &wanted_bounds) > 0.001 + (largest * 1e-4) {
        let detail = format!("{actual:?} instead of {wanted_bounds:?}");
        report.differ(case, "bounds", &detail);
    }
    for (index, ([x, y], hit)) in points.as_chunks::<2>().0.iter().zip(hits).enumerate() {
        report.points += 1;
        let hit = hit == 1.0;
        if context.contains_point(Point::new(*x, *y)) == hit {
            continue;
        }
        // Rounding decides about points on an edge.
        let is_on_edge = index >= RANDOM_POINTS
            || [[0.01, 0.0], [-0.01, 0.0], [0.0, 0.01], [0.0, -0.01]]
                .iter()
                .any(|[dx, dy]| context.contains_point(Point::new(x + dx, y + dy)) == hit);
        let kind = if is_on_edge {
            "hits on an edge"
        } else {
            "hits"
        };
        report.differ(case, kind, &format!("{x}, {y}: {hit}"));
    }

    if expected.skip_to("smooth ") {
        let geometry = context.geometry(true, &mut library, &mut counters);
        check_batches(report, case, &geometry, &mut expected, true);
        report.suffix = report.curve_suffix();
    }
    if expected.skip_to("mesh ") {
        let values = expected.next("mesh");
        let [a, b, c, d, tx, ty] = values[..] else {
            panic!("{values:?}");
        };
        let GraphicsInstruction::Fill { path, .. } = &context.instructions()[0] else {
            panic!("the first instruction is no fill");
        };
        let mesh = build_geometry_from_path(path, Some(&Matrix::new(a, b, c, d, tx, ty)));
        report.meshes += 1;
        for (name, own, limit) in [
            ("meshPositions", &mesh.positions, 1e-5),
            ("meshUvs", &mesh.uvs, 1e-4),
        ] {
            let wanted = expected.next(name);
            let largest = wanted
                .iter()
                .fold(0.0_f32, |max, value| max.max(value.abs()));
            let difference = largest_difference(own.as_flattened(), &wanted);
            if own.len() * 2 != wanted.len() {
                let detail = format!("{} instead of {}", own.len() * 2, wanted.len());
                // PixiJS adds triangles without a place for shapes without a size, see docs/DEVIATIONS.md.
                let is_empty = wanted.iter().any(|value| value.is_nan());
                if is_empty {
                    return;
                }
                report.differ(case, &format!("number of {name}"), &detail);
            } else if difference > 0.001 + (largest * limit) {
                report.differ(case, name, &format!("by {difference} of {largest}"));
            }
        }
        let indices = expected.next("meshIndices");
        if mesh.indices.len() != indices.len() && !crosses_itself(&mesh.positions) {
            let detail = format!("{} instead of {}", mesh.indices.len(), indices.len());
            report.differ(case, "number of meshIndices", &detail);
        }
    }
}

#[test]
#[ignore = "needs the output of upstream.mjs"]
fn random_graphics_are_like_upstream() {
    let path = std::env::var("RPIXI_GRAPHICS_CASES").expect("RPIXI_GRAPHICS_CASES");
    let mut report = Report::default();
    let mut lines = Vec::new();
    let (mut cases, mut failed) = (0, 0);
    let mut case = String::new();
    for line in BufReader::new(std::fs::File::open(path).unwrap()).lines() {
        let line = line.unwrap();
        if line.starts_with("case") {
            case = line;
        } else if line.starts_with("failed") {
            failed += 1;
            lines.clear();
        } else if line == "end" {
            if !lines.is_empty() {
                cases += 1;
                check_case(&mut report, &case, std::mem::take(&mut lines));
            }
        } else {
            lines.push(line);
        }
    }
    println!("{cases} cases compared, {failed} left out because upstream failed");
    report.print();
}

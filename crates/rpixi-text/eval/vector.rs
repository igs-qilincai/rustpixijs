//! Compares coverage masks with triangulated outlines, the two ways to draw a glyph.

use std::time::Instant;

use swash::scale::ScaleContext;
use swash::zeno::{Command, Format, Mask, PathData, Point};

/// Curves are split until they deviate less than this many pixels.
const TOLERANCE: f32 = 0.1;

/// Standard positions of the four samples of a pixel.
const SAMPLES: [(f32, f32); 4] = [
    (0.375, 0.125),
    (0.875, 0.375),
    (0.125, 0.625),
    (0.625, 0.875),
];

type Contour = Vec<[f32; 2]>;

fn flatten(path: impl PathData) -> Vec<Contour> {
    let mut contours: Vec<Contour> = Vec::new();
    let mut last = Point::new(0.0, 0.0);
    let curve = |contour: &mut Contour, deviation: f32, at: &dyn Fn(f32) -> [f32; 2]| {
        let steps = (deviation / TOLERANCE).sqrt().ceil().clamp(1.0, 64.0) as usize;
        contour.extend((1..=steps).map(|i| at(i as f32 / steps as f32)));
    };
    for command in path.commands() {
        if let Command::MoveTo(to) = command {
            contours.push(vec![[to.x, to.y]]);
            last = to;
            continue;
        }
        let Some(contour) = contours.last_mut() else {
            continue;
        };
        match command {
            Command::LineTo(to) => {
                contour.push([to.x, to.y]);
                last = to;
            }
            Command::QuadTo(c, to) => {
                let from = last;
                let bend = (from.x - 2.0 * c.x + to.x).hypot(from.y - 2.0 * c.y + to.y) / 4.0;
                curve(contour, bend, &|t| {
                    let (a, b, d) = ((1.0 - t) * (1.0 - t), 2.0 * t * (1.0 - t), t * t);
                    [
                        a * from.x + b * c.x + d * to.x,
                        a * from.y + b * c.y + d * to.y,
                    ]
                });
                last = to;
            }
            Command::CurveTo(c1, c2, to) => {
                let from = last;
                let first = (from.x - 2.0 * c1.x + c2.x).hypot(from.y - 2.0 * c1.y + c2.y);
                let second = (c1.x - 2.0 * c2.x + to.x).hypot(c1.y - 2.0 * c2.y + to.y);
                curve(contour, first.max(second) * 0.75, &|t| {
                    let s = 1.0 - t;
                    let (a, b, c, d) = (s * s * s, 3.0 * s * s * t, 3.0 * s * t * t, t * t * t);
                    [
                        a * from.x + b * c1.x + c * c2.x + d * to.x,
                        a * from.y + b * c1.y + c * c2.y + d * to.y,
                    ]
                });
                last = to;
            }
            Command::MoveTo(_) | Command::Close => {}
        }
    }
    for contour in &mut contours {
        contour.dedup();
        if contour.len() > 1 && contour.first() == contour.last() {
            contour.pop();
        }
    }
    contours.retain(|contour| contour.len() > 2);
    contours
}

fn area(contour: &Contour) -> f32 {
    let next = contour.iter().cycle().skip(1);
    contour
        .iter()
        .zip(next)
        .map(|(a, b)| a[0] * b[1] - b[0] * a[1])
        .sum::<f32>()
        / 2.0
}

fn winding(contours: &[Contour], x: f32, y: f32) -> i32 {
    let mut winding = 0;
    for contour in contours {
        for (a, b) in contour.iter().zip(contour.iter().cycle().skip(1)) {
            let crosses = (a[1] <= y) != (b[1] <= y);
            if crosses && a[0] + (y - a[1]) / (b[1] - a[1]) * (b[0] - a[0]) > x {
                winding += if b[1] > a[1] { 1 } else { -1 };
            }
        }
    }
    winding
}

/// Returns the number of vertices and triangles. A hole goes with the smallest outer contour
/// around it.
fn triangulate(contours: &[Contour]) -> (usize, usize) {
    let largest = contours
        .iter()
        .map(area)
        .max_by(|a, b| a.abs().total_cmp(&b.abs()));
    let sign = largest.unwrap_or(1.0).signum();
    let (outer, holes): (Vec<_>, Vec<_>) = contours.iter().partition(|c| area(c) * sign > 0.0);

    let (mut vertices, mut indices) = (0, 0);
    for contour in &outer {
        let mut points = (*contour).clone();
        let mut hole_starts: Vec<u32> = Vec::new();
        for hole in &holes {
            let inside =
                |c: &Contour| winding(std::slice::from_ref(c), hole[0][0], hole[0][1]) != 0;
            let parent = outer
                .iter()
                .filter(|c| inside(c))
                .min_by(|a, b| area(a).abs().total_cmp(&area(b).abs()));
            if parent.is_some_and(|parent| std::ptr::eq(*parent, *contour)) {
                hole_starts.push(points.len() as u32);
                points.extend_from_slice(hole);
            }
        }
        let points: Vec<_> = points.iter().map(|point| point.map(f64::from)).collect();
        // Glyphs without triangles only make the error larger.
        let triangles = rpixi_core::graphics::earcut(&points, &hole_starts).unwrap_or_default();
        vertices += points.len();
        indices += triangles.len();
    }
    (vertices, indices / 3)
}

pub fn compare(font: &[u8], text: &str) -> Result<(), Box<dyn std::error::Error>> {
    let font = swash::FontRef::from_index(font, 0).ok_or("not a font")?;
    let glyphs: Vec<u16> = text.chars().map(|c| font.charmap().map(c)).collect();
    let count = glyphs.len() as f64;
    let mut context = ScaleContext::new();

    println!("{} glyphs, averages per glyph", glyphs.len());
    for size in [14.0, 26.0, 60.0, 120.0] {
        let mut scaler = context.builder(font).size(size).build();
        let outlines: Vec<_> = glyphs
            .iter()
            .filter_map(|glyph| scaler.scale_outline(*glyph))
            .collect();

        let rounds = 50;
        let start = Instant::now();
        let mut pixels = 0;
        for _ in 0..rounds {
            pixels = 0;
            for outline in &outlines {
                pixels += Mask::new(outline.path())
                    .format(Format::Alpha)
                    .render()
                    .0
                    .len();
            }
        }
        let mask_time = start.elapsed().as_secs_f64() * 1e6 / f64::from(rounds) / count;

        let start = Instant::now();
        let (mut vertices, mut triangles) = (0, 0);
        for _ in 0..rounds {
            (vertices, triangles) = (0, 0);
            for outline in &outlines {
                let counts = triangulate(&flatten(outline.path()));
                vertices += counts.0;
                triangles += counts.1;
            }
        }
        let vector_time = start.elapsed().as_secs_f64() * 1e6 / f64::from(rounds) / count;

        // Error of four samples per pixel against exact coverage, over partly covered pixels.
        let (mut error, mut edge_pixels, mut worst) = (0.0, 0, 0.0_f64);
        for outline in &outlines {
            let contours = flatten(outline.path());
            let (mask, placement) = Mask::new(outline.path()).format(Format::Alpha).render();
            for (index, coverage) in mask.iter().enumerate() {
                let column = (index % placement.width as usize) as f32 + placement.left as f32;
                let row = (index / placement.width as usize) as f32 + placement.top as f32;
                let hits = SAMPLES
                    .iter()
                    .filter(|(x, y)| winding(&contours, column + x, row + y) != 0)
                    .count();
                let exact = f64::from(*coverage) / 255.0;
                let sampled = hits as f64 / 4.0;
                if (0.01..0.99).contains(&exact) {
                    edge_pixels += 1;
                    error += (exact - sampled).abs();
                    worst = worst.max((exact - sampled).abs());
                }
            }
        }

        println!(
            "{size} px: mask {:.0} bytes {mask_time:.1} us; triangles {:.0} vertices {:.0} \
             triangles {vector_time:.1} us; 4x MSAA error on edge pixels {:.3} mean {worst:.2} max",
            pixels as f64 / count,
            vertices as f64 / count,
            triangles as f64 / count,
            error / f64::from(edge_pixels),
        );
    }
    Ok(())
}

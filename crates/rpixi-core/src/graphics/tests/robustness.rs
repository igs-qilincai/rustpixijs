//! Whatever is drawn, nothing may panic, hang or use up the memory.

use super::new_texture;
use crate::graphics::build::GraphicsGeometry;
use crate::graphics::{GraphicsContext, RoundedPoint, build_geometry_from_path};
use crate::interface::{Counters, LineCap, LineJoin, StrokeStyle, TextureLibrary};
use crate::math::{Matrix, Point};

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const VALUES: [f32; 12] = [
    0.0,
    -0.0,
    1.0,
    -7.5,
    100.0,
    f32::MIN_POSITIVE,
    f32::EPSILON,
    f32::MAX,
    f32::MIN,
    f32::INFINITY,
    f32::NEG_INFINITY,
    f32::NAN,
];

/// Different values with every call, always in the same order.
struct Values(u32);

impl Values {
    fn next(&mut self) -> f32 {
        VALUES[self.number(VALUES.len() as u32) as usize]
    }

    fn number(&mut self, end: u32) -> u32 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (self.0 >> 16) % end
    }

    fn flag(&mut self) -> bool {
        self.number(2) == 0
    }

    fn array<const N: usize>(&mut self) -> [f32; N] {
        [(); N].map(|()| self.next())
    }
}

fn add_shape(context: &GraphicsContext, v: &mut Values) {
    let smoothness = v.flag().then(|| v.next());
    match v.number(20) {
        0 => _ = context.move_to(v.next(), v.next()),
        1 => _ = context.line_to(v.next(), v.next()),
        2 => {
            let [a, b, c, d] = v.array();
            context.quadratic_curve_to(a, b, c, d, smoothness);
        }
        3 => {
            let [a, b, c, d, e, f] = v.array();
            context.bezier_curve_to(a, b, c, d, e, f, smoothness);
        }
        4 => {
            let [x, y, radius, start, end] = v.array();
            context.arc(x, y, radius, start, end, v.flag());
        }
        5 => {
            let [a, b, c, d, radius] = v.array();
            context.arc_to(a, b, c, d, radius);
        }
        6 => {
            let [rx, ry, rotation, x, y] = v.array();
            context.arc_to_svg(rx, ry, rotation, v.flag(), v.flag(), x, y);
        }
        7 => _ = context.close_path(),
        8 => {
            let [a, b, c, d] = v.array();
            context.rect(a, b, c, d);
        }
        9 => {
            let [a, b, c, d, e] = v.array();
            context.round_rect(a, b, c, d, e);
        }
        10 => _ = context.circle(v.next(), v.next(), v.next()),
        11 => {
            let [a, b, c, d] = v.array();
            context.ellipse(a, b, c, d);
        }
        12 => _ = context.poly(v.array::<9>(), v.flag()),
        13 => {
            let [x, y, radius, rotation] = v.array();
            context.regular_poly(x, y, radius, v.number(12), rotation);
        }
        14 => {
            let [x, y, radius, corner, rotation] = v.array();
            context.round_poly(x, y, radius, v.number(12), corner, rotation);
        }
        15 => {
            let points = [(); 4].map(|()| RoundedPoint {
                x: v.next(),
                y: v.next(),
                radius: v.flag().then(|| v.next()),
            });
            context.round_shape(points, v.next(), v.flag(), smoothness);
        }
        16 => {
            let [a, b, c, d, e] = v.array();
            context.fillet_rect(a, b, c, d, e);
        }
        17 => {
            let [a, b, c, d, e] = v.array();
            context.chamfer_rect(a, b, c, d, e);
        }
        18 => {
            let [x, y, radius, inner, rotation] = v.array();
            context.star(x, y, v.number(12), radius, inner, rotation);
        }
        _ => {
            let [a, b, c, d, tx, ty] = v.array();
            context.set_transform(Matrix::new(a, b, c, d, tx, ty));
        }
    }
}

#[test]
fn any_number_can_be_drawn() {
    let mut library = TextureLibrary::default();
    let texture = new_texture(&mut library, 4, 4);
    let mut v = Values(1);
    let seeds = if cfg!(debug_assertions) { 15 } else { 4000 };
    for _ in 0..seeds {
        let context = GraphicsContext::new();
        for _ in 0..4 {
            for _ in 0..=v.number(4) {
                add_shape(&context, &mut v);
            }
            match v.number(5) {
                0 => _ = context.fill("red"),
                1 => _ = context.fill(&texture),
                2 => _ = context.cut(),
                3 => {
                    let size = v.flag().then(|| v.next());
                    context.texture(&texture, 0, v.next(), v.next(), size, None);
                }
                _ => {
                    let join = [LineJoin::Miter, LineJoin::Round, LineJoin::Bevel];
                    let cap = [LineCap::Butt, LineCap::Round, LineCap::Square];
                    context.stroke(StrokeStyle {
                        join: join[v.number(3) as usize],
                        cap: cap[v.number(3) as usize],
                        alignment: v.next(),
                        miter_limit: v.next(),
                        pixel_line: v.number(5) == 0,
                        ..StrokeStyle::new(v.next(), 0)
                    });
                }
            }
        }
        for is_smooth in [false, true] {
            let geometry = context.geometry(is_smooth, &mut library, &mut Counters::default());
            for run in geometry.runs() {
                let count = run.vertices.len() as u32;
                assert!(
                    geometry
                        .indices(&run.indices)
                        .iter()
                        .all(|index| *index < count)
                );
            }
        }
        _ = context.bounds();
        for point in [Point::ZERO, Point::splat(50.0), Point::splat(f32::NAN)] {
            context.contains_point(point);
        }
    }
}

/// Of vertices and indices.
fn counts(geometry: &GraphicsGeometry) -> [usize; 2] {
    let runs = geometry.runs().iter();
    let counts = runs.map(|run| [run.vertices.len(), run.indices.len()]);
    counts.fold([0; 2], |[a, b], [c, d]| [a + c, b + d])
}

#[test]
fn huge_counts_are_limited() {
    let context = GraphicsContext::new();
    context.regular_poly(0.0, 0.0, 10.0, u32::MAX, 0.0);
    context.star(0.0, 0.0, u32::MAX, 10.0, 5.0, 0.0);
    context.round_poly(0.0, 0.0, 1.0e30, 4, 1.0e30, 0.0);
    context.circle(0.0, 0.0, 1.0e30);
    context.arc(0.0, 0.0, 1.0e30, 0.0, 1.0e30, false);
    context.fill("red");
    let mut library = TextureLibrary::default();
    let geometry = context.geometry(false, &mut library, &mut Counters::default());
    assert!(counts(&geometry)[0] < 1_000_000);
}

#[test]
fn polygons_that_cross_themselves_often_are_divided() {
    let count = if cfg!(debug_assertions) { 1000 } else { 10_000 };
    let mut v = Values(7);
    let points: Vec<_> = (0..count).map(|_| v.number(1000) as f32).collect();
    let context = GraphicsContext::new();
    context.poly(points, true).fill("red");
    let mut library = TextureLibrary::default();
    let geometry = context.geometry(false, &mut library, &mut Counters::default());
    assert!(counts(&geometry)[1] > 0);
}

#[test]
fn meshes_can_be_built_from_paths() {
    let mut path = crate::graphics::GraphicsPath::new();
    path.rect(0.0, 0.0, 10.0, 20.0).circle(50.0, 50.0, 10.0);
    let matrix = Matrix::new(0.1, 0.0, 0.0, 0.05, 0.0, 0.0);
    let geometry = build_geometry_from_path(&path, Some(&matrix));
    assert_eq!(geometry.positions[..2], [[0.0, 0.0], [10.0, 0.0]]);
    assert_eq!(geometry.uvs[3], [1.0, 1.0]);
    assert_eq!(geometry.positions.len(), geometry.uvs.len());
    assert!(
        geometry
            .indices
            .iter()
            .all(|index| (*index as usize) < geometry.positions.len())
    );
    let geometry = build_geometry_from_path(&crate::graphics::GraphicsPath::new(), None);
    assert_eq!(geometry, crate::graphics::PathGeometry::default());
}

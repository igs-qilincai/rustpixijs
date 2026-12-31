//! Whatever is drawn, nothing may panic, hang or use up the memory.

use super::new_texture;
use crate::graphics::build::GraphicsGeometry;
use crate::graphics::limits::{Limits, with_limits};
use crate::graphics::{
    GraphicsContext, GraphicsInstruction, GraphicsPath, RoundedPoint, build_geometry_from_path,
};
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
            context.regular_poly(x, y, radius, v.number(12), rotation, None);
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
            context.chamfer_rect(a, b, c, d, e, None);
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

#[test]
fn large_polygons_can_have_holes_without_points() {
    for is_smooth in [false, true] {
        let triangles = |has_hole: bool| {
            let context = GraphicsContext::new();
            context.star(0.0, 0.0, 50, 100.0, 50.0, 0.0).fill("red");
            if has_hole {
                let none: [f32; 0] = [];
                context.poly(none, true).cut();
            }
            let mut library = TextureLibrary::default();
            let geometry = context.geometry(is_smooth, &mut library, &mut Counters::default());
            counts(&geometry)
        };
        assert_ne!(triangles(true), [0; 2]);
        assert_eq!(triangles(true), triangles(false));
    }
}

/// PixiJS never ends for the first polygon.
#[test]
fn holes_can_touch_the_outline_and_each_other() {
    let draw = |outline: &[f32], holes: &[Vec<f32>]| {
        for is_smooth in [false, true] {
            let mut path = GraphicsPath::new();
            path.poly(outline, true);
            let context = GraphicsContext::new();
            context.path(&path).fill("red");
            let mut path = GraphicsPath::new();
            for hole in holes {
                path.poly(&hole[..], true);
            }
            context.path(&path).cut();
            let mut library = TextureLibrary::default();
            let geometry = context.geometry(is_smooth, &mut library, &mut Counters::default());
            counts(&geometry);
        }
    };
    let holes = [vec![1.0, 1.0, 2.0, 2.0], vec![1.0, 2.0, 1.0, 2.0, 1.0, 2.0]];
    draw(&[0.0, 2.0, 0.0, 1.0, 2.0, 1.0, 2.0, 0.0], &holes);

    let holes = (0..60).map(|index| {
        let y = (index * 7 % 60) as f32;
        let x = if index % 3 == 0 { 50.0 } else { 60.0 };
        vec![
            50.0,
            50.0,
            x,
            if index % 3 == 0 { 50.0 } else { y },
            61.0,
            y,
        ]
    });
    let holes: Vec<_> = holes.collect();
    draw(&[0.0, 0.0, 90.0, 0.0, 90.0, 90.0, 0.0, 90.0], &holes);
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
    context.regular_poly(0.0, 0.0, 10.0, u32::MAX, 0.0, None);
    context.star(0.0, 0.0, u32::MAX, 10.0, 5.0, 0.0);
    context.round_poly(0.0, 0.0, 1.0e30, 4, 1.0e30, 0.0);
    context.circle(0.0, 0.0, 1.0e30);
    context.arc(0.0, 0.0, 1.0e30, 0.0, 1.0e30, false);
    context.fill("red");
    let geometry = || {
        let mut library = TextureLibrary::default();
        context.geometry(false, &mut library, &mut Counters::default())
    };
    // Dividing all of the star takes too long without optimizations.
    let lower = |limits: &mut Limits| {
        if cfg!(debug_assertions) {
            limits.divide_steps = 1 << 23;
        }
    };
    assert!(counts(&with_limits(lower, geometry))[0] < 1_000_000);
}

#[test]
fn polygons_that_cross_themselves_often_are_divided() {
    let count = if cfg!(debug_assertions) { 1000 } else { 2000 };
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

// PixiJS throws an exception or never ends in these cases, see docs/DEVIATIONS.md.
#[test]
fn drawing_goes_on_after_mistakes() {
    let is_hit = |context: &GraphicsContext, x, y| context.contains_point(Point::new(x, y));

    let context = GraphicsContext::new();
    context.move_to(5.0, 5.0).fill("red");
    context.rect(0.0, 0.0, 10.0, 10.0).cut();
    context.rect(0.0, 0.0, 10.0, 10.0).fill("red");
    assert!(is_hit(&context, 5.0, 5.0));

    context.clear().rect(0.0, 0.0, 10.0, 10.0).fill("no color");
    let mut library = TextureLibrary::default();
    context.texture(
        &new_texture(&mut library, 5, 5),
        "no color",
        20.0,
        0.0,
        Some(5.0),
        Some(5.0),
    );
    let instructions = context.instructions();
    let GraphicsInstruction::Fill { style, .. } = &instructions[0] else {
        panic!("the shape was not filled");
    };
    assert_eq!(style.color, [1.0; 3]);
    let GraphicsInstruction::Texture(texture) = &instructions[1] else {
        panic!("the texture was not drawn");
    };
    assert_eq!(texture.tint, [1.0; 3]);

    // Half circles from the origin and from the corner of a rectangle
    let arc = |x, y| {
        context
            .arc_to_svg(10.0, 10.0, 0.0, false, true, x, y)
            .fill("red")
    };
    context.clear();
    arc(20.0, 0.0);
    context.rect(30.0, 40.0, 5.0, 5.0);
    arc(50.0, 40.0);
    assert!(is_hit(&context, 10.0, -5.0) && !is_hit(&context, 10.0, 5.0));
    assert!(is_hit(&context, 40.0, 35.0) && !is_hit(&context, 40.0, 42.0));

    let path = GraphicsPath::from_svg("M0 0L5 5z 5").unwrap();
    assert_eq!(path.instructions().len(), 3);

    context.clear().circle(0.0, 0.0, f32::INFINITY).fill("red");
    assert_eq!(geometry_of(&context), [0, 0]);
}

#[test]
fn arcs_have_a_limited_number_of_lines() {
    let context = GraphicsContext::new();
    context.circle(0.0, 0.0, 1.0e6).fill("red");
    // One more for the center
    assert_eq!(geometry_of(&context)[0], 4097);
    context
        .clear()
        .regular_poly(0.0, 0.0, 10.0, 100_000, 0.0, None)
        .fill("red");
    assert_eq!(geometry_of(&context)[0], 16_384);
}

/// The number of vertices and indices.
fn geometry_of(context: &GraphicsContext) -> [usize; 2] {
    let mut library = TextureLibrary::default();
    counts(&context.geometry(false, &mut library, &mut Counters::default()))
}

#[test]
fn polygons_that_would_take_too_long_are_left_out() {
    let mut v = Values(7);
    let context = GraphicsContext::new();
    let points: Vec<_> = (0..20_000).map(|_| v.number(1000) as f32).collect();
    let arrow = [0.0, 0.0, 9.0, 0.0, 9.0, 9.0, 8.0, 1.0];
    context.rect(0.0, 0.0, 10.0, 10.0).fill("red");
    context.poly(points, true).fill("red");
    // Comes after the limit was reached
    context.poly(arrow, true).fill("red");
    context.rect(0.0, 0.0, 10.0, 10.0).fill("red");
    with_limits(
        |limits| limits.divide_steps = 1 << 20,
        || {
            let mut library = TextureLibrary::default();
            for (is_smooth, expected) in [(false, 12), (true, 24)] {
                let geometry = context.geometry(is_smooth, &mut library, &mut Counters::default());
                assert_eq!(counts(&geometry)[1], expected);
            }
            // The next drawing starts again.
            context.clear();
            context.poly(arrow, true).fill("red");
            assert_eq!(geometry_of(&context)[1], 6);
        },
    );
}

/// The steps of other drawings do not count.
#[test]
fn geometry_from_a_path_does_not_depend_on_drawings_before() {
    let mut path = GraphicsPath::new();
    path.poly([0.0, 0.0, 9.0, 0.0, 9.0, 9.0, 8.0, 1.0], true);
    let expected = build_geometry_from_path(&path, None);
    assert_eq!(expected.indices.len(), 6);
    with_limits(
        |limits| limits.divide_steps = 1 << 10,
        || {
            let context = GraphicsContext::new();
            context.star(0.0, 0.0, 50, 100.0, 50.0, 0.0).fill("red");
            geometry_of(&context);
            for _ in 0..100 {
                assert_eq!(build_geometry_from_path(&path, None), expected);
            }
        },
    );
}

#[test]
fn polygons_that_never_end_upstream_are_left_out() {
    let mut library = TextureLibrary::default();
    let mut draw = |has_first: bool, is_smooth: bool| {
        let context = GraphicsContext::new();
        if has_first {
            let outline = [1.0, 2.0, 0.0, 1.0, 1.0, 2.0, 2.0, 2.0];
            context.poly(outline, true).fill("red");
            context.poly([1.0, 2.0, 1.0, 1.0, 1.0, 2.0, 1.0, 1.0], true);
            context
                .poly([2.0, 0.0, 1.0, 2.0, 1.0, 1.0, 2.0, 1.0], true)
                .cut();
        }
        context.star(0.0, 0.0, 5, 10.0, 5.0, 0.0).fill("red");
        counts(&context.geometry(is_smooth, &mut library, &mut Counters::default()))[1]
    };
    for is_smooth in [false, true] {
        assert_eq!(draw(true, is_smooth), draw(false, is_smooth));
    }
}

/// Every join of this line would have 8194 vertices.
fn line_with_large_joins() -> GraphicsContext {
    let context = GraphicsContext::new();
    let points = (0..4000).map(|index| (index % 4 / 2 * 1000) as f32);
    let style = StrokeStyle {
        join: LineJoin::Round,
        ..StrokeStyle::new(1.0e8, "red")
    };
    context
        .poly(points.collect::<Vec<_>>(), false)
        .stroke(style);
    context
}

#[test]
fn drawings_have_a_limited_number_of_vertices() {
    with_limits(
        |limits| limits.vertices = 1 << 16,
        || {
            let context = GraphicsContext::new();
            for _ in 0..20 {
                context.circle(0.0, 0.0, 1.0e6);
            }
            context.fill("red");
            assert_eq!(geometry_of(&context)[0], 16 * 4097);

            let count = geometry_of(&line_with_large_joins())[0];
            assert!((1 << 16..(1 << 16) + 20_000).contains(&count));
        },
    );
}

/// Otherwise, a drawing that changes would reach the limit after a while.
#[test]
fn vertices_of_other_drawings_do_not_count() {
    let context = GraphicsContext::new();
    let mut library = TextureLibrary::default();
    let lower = |limits: &mut Limits| {
        limits.vertices = 1000;
        limits.extras = 10_000;
    };
    with_limits(lower, || {
        for is_smooth in [false, true] {
            let mut count = || {
                context.clear().star(0.0, 0.0, 9, 10.0, 5.0, 0.0);
                context.fill("red");
                let geometry = context.geometry(is_smooth, &mut library, &mut Counters::default());
                counts(&geometry)
            };
            let first = count();
            assert!((0..100).all(|_| count() == first));
        }
    });
}

#[test]
fn smooth_drawings_have_a_limited_number_of_vertices() {
    let mut v = Values(3);
    let mut numbers = |count| {
        (0..count)
            .map(|_| v.number(1000) as f32)
            .collect::<Vec<_>>()
    };
    let shapes = GraphicsContext::new();
    for _ in 0..1000 {
        shapes.rect(0.0, 0.0, 10.0, 10.0);
    }
    shapes.fill("red");
    let line = GraphicsContext::new();
    line.poly(numbers(10_000), false).stroke("red");
    let polygon = GraphicsContext::new();
    polygon.star(0.0, 0.0, 3000, 100.0, 50.0, 0.0).fill("red");
    let hole = GraphicsContext::new();
    // Both have fewer triangles than edges.
    hole.rect(0.0, 0.0, 100.0, 100.0).fill("red");
    hole.star(50.0, 50.0, 1000, 40.0, 30.0, 0.0).cut();

    let mut library = TextureLibrary::default();
    let mut count = |context: &GraphicsContext| {
        // Another list of instructions, because the triangles are kept otherwise
        let context = context.clone();
        context.rect(0.0, 0.0, 1.0, 1.0).fill("red");
        counts(&context.geometry(true, &mut library, &mut Counters::default()))[0]
    };
    for context in [&shapes, &line, &polygon, &hole] {
        assert!(count(context) > 6600);
        with_limits(
            // 10 numbers for each vertex
            |limits| limits.extras = 65_000,
            || {
                let count = count(context);
                assert!((6500..6600).contains(&count), "{count}");
            },
        );
    }
}

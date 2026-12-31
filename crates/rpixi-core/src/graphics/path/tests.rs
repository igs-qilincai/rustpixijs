// The first tests are ported from PixiJS v8.24.0
// src/scene/graphics/shared/__tests__/Graphics.AdaptiveBezierSmoothing.test.ts and GraphicsPath.transform.test.ts (MIT,
// see THIRD_PARTY_NOTICES.md).

use std::f32::consts::{PI, TAU};
use std::rc::Rc;

use super::*;

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn point_count(path: &GraphicsPath) -> usize {
    let shapes = path.shapes();
    match &shapes.shapes()[0].shape {
        Primitive::Polygon { points, .. } => points.len(),
        other => panic!("unexpected {other:?}"),
    }
}

#[test]
fn smoothness_adds_points_to_bezier_curves() {
    let (mut by_default, mut smooth) = (GraphicsPath::new(), GraphicsPath::new());
    by_default.bezier_curve_to(1.0, 2.0, 3.0, 4.0, 5.0, 6.0, None);
    smooth.bezier_curve_to(1.0, 2.0, 3.0, 4.0, 5.0, 6.0, Some(1.0));
    assert!(point_count(&smooth) > point_count(&by_default));
}

#[test]
fn smoothness_adds_points_to_quadratic_curves() {
    let corners = [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]].map(|[x, y]| RoundedPoint {
        x,
        y,
        radius: Some(10.0),
    });
    let (mut by_default, mut smooth) = (GraphicsPath::new(), GraphicsPath::new());
    by_default.round_shape(corners, 10.0, true, None);
    smooth.round_shape(corners, 10.0, true, Some(1.0));
    assert!(point_count(&smooth) > point_count(&by_default));
}

fn moved(x: f32, y: f32) -> Matrix {
    Matrix::new(1.0, 0.0, 0.0, 1.0, x, y)
}

#[test]
fn closed_paths_are_transformed() {
    let mut path = GraphicsPath::new();
    path.move_to(10.0, 20.0).line_to(30.0, 40.0).close_path();
    path.transform(&moved(5.0, 10.0));
    assert!(matches!(
        path.instructions(),
        [
            PathInstruction::MoveTo(Point { x: 15.0, y: 30.0 }),
            PathInstruction::LineTo(Point { x: 35.0, y: 50.0 }),
            PathInstruction::ClosePath
        ]
    ));
}

fn moved_bounds(draw: impl FnOnce(&mut GraphicsPath)) -> [Bounds; 2] {
    let mut path = GraphicsPath::new();
    draw(&mut path);
    let mut before = path.bounds();
    before.apply_matrix(&moved(10.0, 20.0));
    path.transform(&moved(10.0, 20.0));
    [before, path.bounds()]
}

#[test]
fn regular_polygons_are_transformed() {
    let [expected, actual] = moved_bounds(|path| {
        path.regular_poly(100.0, 100.0, 50.0, 5, 0.0, None);
    });
    assert_eq!(expected, actual);
}

#[test]
fn chamfer_rectangles_are_transformed() {
    let [expected, actual] = moved_bounds(|path| {
        path.chamfer_rect(0.0, 0.0, 100.0, 100.0, 10.0, None);
    });
    assert_eq!(expected, actual);
}

#[test]
fn the_identity_changes_nothing() {
    let mut path = GraphicsPath::new();
    path.move_to(10.0, 20.0).close_path();
    path.transform(&Matrix::IDENTITY);
    let start = &path.instructions()[0];
    assert!(matches!(
        start,
        PathInstruction::MoveTo(Point { x: 10.0, y: 20.0 })
    ));
}

// From here on not from PixiJS.

fn assert_close(bounds: &Bounds, expected: [f32; 4]) {
    let actual = [bounds.min_x, bounds.min_y, bounds.max_x, bounds.max_y];
    let is_close = |(a, b): (&f32, &f32)| (a - b).abs() < 0.05;
    assert!(
        actual.iter().zip(&expected).all(is_close),
        "{actual:?} instead of {expected:?}"
    );
}

#[test]
fn arcs_go_around_their_center() {
    let mut path = GraphicsPath::new();
    path.arc(100.0, 100.0, 50.0, 0.0, PI, false);
    assert_close(&path.bounds(), [50.0, 100.0, 150.0, 150.0]);
    path.clear();
    path.arc(100.0, 100.0, 50.0, 0.0, PI, true);
    assert_close(&path.bounds(), [50.0, 50.0, 150.0, 100.0]);
    path.clear();
    path.arc(0.0, 0.0, 50.0, 0.0, TAU, false);
    assert_close(&path.bounds(), [-50.0, -50.0, 50.0, 50.0]);
}

#[test]
fn elliptical_arcs_end_where_they_should() {
    for (large_arc, sweep, expected) in [
        (false, true, [0.0, -50.0, 100.0, 0.0]),
        (false, false, [0.0, 0.0, 100.0, 50.0]),
    ] {
        let mut path = GraphicsPath::new();
        path.move_to(0.0, 0.0);
        path.arc_to_svg(50.0, 50.0, 0.0, large_arc, sweep, 100.0, 0.0);
        assert_close(&path.bounds(), expected);
        assert_eq!(path.last_point(), Point::new(100.0, 0.0));
    }
}

#[test]
fn rounded_corners_stay_inside() {
    let mut path = GraphicsPath::new();
    path.move_to(0.0, 0.0)
        .arc_to(100.0, 0.0, 100.0, 100.0, 20.0);
    path.line_to(100.0, 100.0);
    assert_close(&path.bounds(), [0.0, 0.0, 100.0, 100.0]);
    let shapes = path.shapes();
    let Primitive::Polygon { points, .. } = &shapes.shapes()[0].shape else {
        panic!("not a polygon");
    };
    let is_corner = |point: &[f64; 2]| point[0] > 95.0 && point[1] < 5.0;
    assert!(!shapes.points(points).iter().any(is_corner));
}

#[test]
fn copies_of_a_path_follow_their_transform() {
    let mut inner = GraphicsPath::new();
    inner.rect(0.0, 0.0, 10.0, 10.0);
    let mut path = GraphicsPath::new();
    path.add_path(&inner, Some(moved(100.0, 0.0)));
    path.add_path(&inner, None);
    inner.rect(500.0, 500.0, 10.0, 10.0);
    assert_close(&path.bounds(), [0.0, 0.0, 110.0, 10.0]);
}

#[test]
fn paths_that_contain_each_other_too_often_are_left_out() {
    let mut path = GraphicsPath::new();
    path.rect(0.0, 0.0, 1.0, 1.0);
    for _ in 0..200 {
        let copy = path.clone();
        path.add_path(&copy, None);
    }
    // Without a limit, these would be 2^200 rectangles.
    assert!(path.size <= LARGEST_PATH);

    let mut deep = GraphicsPath::new();
    deep.rect(0.0, 0.0, 1.0, 1.0);
    for _ in 0..1000 {
        let mut outer = GraphicsPath::new();
        outer.push(PathInstruction::AddPath {
            path: Rc::new(deep),
            transform: None,
        });
        deep = outer;
    }
    _ = deep.shapes();
    deep.transform(&moved(1.0, 1.0));
}

#[test]
fn a_path_is_only_flattened_once() {
    let mut path = GraphicsPath::new();
    path.circle(0.0, 0.0, 10.0);
    let first: *const _ = path.shapes().shapes();
    assert_eq!(first, std::ptr::from_ref(path.shapes().shapes()));
    path.rect(50.0, 0.0, 10.0, 10.0);
    assert_eq!(path.shapes().shapes().len(), 2);
}

#[test]
fn paths_have_a_limited_number_of_points() {
    let mut path = GraphicsPath::new();
    // About 4000 points each
    for _ in 0..1200 {
        path.arc(0.0, 0.0, 1.0e10, 0.0, 6.0, false).close_path();
    }
    let shapes = path.shapes();
    assert!(shapes.shapes().len() < 1200);
    assert!((1 << 22..(1 << 22) + 5000).contains(&shapes.cost()));

    // Every corner can have as many.
    let corners: Vec<_> = (0..2000)
        .map(|index| RoundedPoint {
            x: index as f32 * 1.0e12,
            y: (index % 2) as f32 * 1.0e12,
            radius: Some(1.0e11),
        })
        .collect();
    let mut path = GraphicsPath::new();
    path.round_shape(corners, 0.0, false, None);
    assert!((1 << 22..(1 << 22) + 5000).contains(&path.shapes().cost()));
}

#[test]
fn many_holes_are_found_quickly() {
    let mut inner = GraphicsPath::new();
    inner.check_for_holes = true;
    inner.poly([0.0, 0.0, 1000.0, 0.0, 1000.0, 1000.0, 0.0, 1000.0], true);
    for index in 0..100_000 {
        let [x, y] = [index % 400 + 1, index / 400 + 1].map(|value| value as f32 * 2.0);
        inner.poly([x, y, x + 1.0, y, x + 1.0, y + 1.0], true);
    }
    let mut path = GraphicsPath::new();
    path.add_path(&inner, None);
    let shapes = path.shapes().shapes();
    assert_eq!(shapes.len(), 1);
    assert_eq!(shapes[0].holes.len(), 100_000);
}

#[test]
fn searching_for_holes_ends_after_a_while() {
    let mut inner = GraphicsPath::new();
    inner.check_for_holes = true;
    // One circle of 4097 points and 100 inside of it take too many steps.
    inner.arc(0.0, 0.0, 2.0e9, 0.0, TAU, false).close_path();
    for _ in 0..100 {
        inner.arc(0.0, 0.0, 1.0e9, 0.0, TAU, false).close_path();
    }
    let mut path = GraphicsPath::new();
    path.add_path(&inner, None);
    let shapes = path.shapes();
    assert_eq!(shapes.shapes()[0].holes.len(), 15);
    assert_eq!(shapes.shapes().len(), 101 - 15);
}

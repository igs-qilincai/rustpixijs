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

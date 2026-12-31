// The first tests are ported from PixiJS v8.24.0
// src/scene/graphics/shared/__tests__/Graphics.AdaptiveBezierSmoothing.test.ts and GraphicsPath.transform.test.ts (MIT,
// see THIRD_PARTY_NOTICES.md).

use std::f32::consts::{PI, TAU};
use std::rc::Rc;

use super::*;
use crate::graphics::limits::with_limits;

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

/// The points of the only shape, rounded to three decimal places
fn outline(draw: impl FnOnce(&mut GraphicsPath)) -> Vec<[f64; 2]> {
    let mut path = GraphicsPath::new();
    draw(&mut path);
    let shapes = path.shapes();
    let [shape] = shapes.shapes() else {
        panic!("unexpected {:?}", shapes.shapes());
    };
    let Primitive::Polygon { points, .. } = &shape.shape else {
        panic!("unexpected {shape:?}");
    };
    let round = |value: f64| (value * 1000.0).round() / 1000.0 + 0.0;
    let points = shapes.points(points).iter();
    points.map(|point| point.map(round)).collect()
}

#[test]
fn a_point_is_only_added_once() {
    let points = outline(|path| {
        path.move_to(0.0, 0.0).line_to(0.0, 0.0).line_to(10.0, 0.0);
        path.line_to(10.0, 0.0).line_to(0.0, 0.0);
    });
    assert_eq!(points, [[0.0, 0.0], [10.0, 0.0], [0.0, 0.0]]);
}

#[test]
fn regular_polygons_start_at_the_top_and_go_counterclockwise() {
    let square = |transform| {
        outline(|path| {
            path.regular_poly(0.0, 0.0, 10.0, 4, 0.0, transform);
        })
    };
    let corners = [[0.0, -10.0], [-10.0, 0.0], [0.0, 10.0], [10.0, 0.0]];
    assert_eq!(square(None), corners);
    // The transform is not a part of the points.
    assert_eq!(square(Some(moved(5.0, 5.0))), corners);
}

fn bounds_of(draw: impl FnOnce(&mut GraphicsPath)) -> [f32; 4] {
    let mut path = GraphicsPath::new();
    draw(&mut path);
    let bounds = path.bounds();
    [bounds.min_x, bounds.min_y, bounds.max_x, bounds.max_y]
}

#[test]
fn some_shapes_can_have_a_transform() {
    let transform = Some(Matrix::new(2.0, 0.0, 0.0, 1.0, 5.0, 6.0));
    let polygon = bounds_of(|path| {
        path.regular_poly(0.0, 0.0, 10.0, 4, 0.0, transform);
    });
    assert_eq!(polygon, [-15.0, -4.0, 25.0, 16.0]);
    let chamfer_rect = |chamfer| {
        bounds_of(|path| {
            path.chamfer_rect(0.0, 0.0, 20.0, 10.0, chamfer, transform);
        })
    };
    assert_eq!(chamfer_rect(2.0), [5.0, 6.0, 45.0, 16.0]);
    // Upstream forgets the transform here.
    assert_eq!(chamfer_rect(0.0), [0.0, 0.0, 20.0, 10.0]);
}

/// As upstream
#[test]
fn circles_and_ellipses_without_a_transform_cannot_be_moved() {
    let circle = bounds_of(|path| {
        path.circle(0.0, 0.0, 5.0).transform(&moved(100.0, 0.0));
    });
    assert_eq!(circle, [-5.0, -5.0, 5.0, 5.0]);
    let ellipse = bounds_of(|path| {
        path.ellipse(0.0, 0.0, 5.0, 2.0);
        path.transform(&moved(100.0, 0.0));
    });
    assert_eq!(ellipse, [-5.0, -2.0, 5.0, 2.0]);
}

#[test]
fn chamfer_rectangles_have_eight_corners() {
    let points = outline(|path| {
        path.chamfer_rect(0.0, 0.0, 20.0, 10.0, 2.0, None);
    });
    let top = [[2.0, 0.0], [18.0, 0.0], [20.0, 2.0], [20.0, 8.0]];
    let bottom = [[18.0, 10.0], [2.0, 10.0], [0.0, 8.0], [0.0, 2.0]];
    assert_eq!(points, [top, bottom].concat());
}

#[test]
fn fillet_rectangles_have_corners_that_go_outside_or_inside() {
    let corner = |fillet| {
        let points = outline(|path| {
            path.fillet_rect(0.0, 0.0, 20.0, 10.0, fillet);
        });
        assert_eq!(points.len(), 32);
        points[1..8].to_vec()
    };
    let rounded = [
        [0.0, 2.0],
        [0.068, 1.482],
        [0.268, 1.0],
        [0.586, 0.586],
        [1.0, 0.268],
        [1.482, 0.068],
        [2.0, 0.0],
    ];
    assert_eq!(corner(2.0), rounded);
    let cut_out = [
        [0.0, 2.0],
        [0.518, 1.932],
        [1.0, 1.732],
        [1.414, 1.414],
        [1.732, 1.0],
        [1.932, 0.518],
        [2.0, 0.0],
    ];
    assert_eq!(corner(-2.0), cut_out);
}

#[test]
fn fillet_rectangles_have_four_equal_corners() {
    for fillet in [2.0, -2.0] {
        let points = outline(|path| {
            path.fillet_rect(0.0, 0.0, 20.0, 10.0, fillet);
        });
        let has = |[x, y]: [f64; 2]| {
            let mut points = points.iter();
            points.any(|point| (point[0] - x).abs().max((point[1] - y).abs()) < 0.002)
        };
        for [x, y] in &points {
            assert!(
                has([20.0 - x, *y]) && has([*x, 10.0 - y]),
                "{fillet}: {points:?}"
            );
        }
    }
}

#[test]
fn rounded_polygons_never_round_a_whole_side() {
    let points = outline(|path| {
        path.round_poly(0.0, 0.0, 1.0, 4, 100.0, 0.0);
    });
    let top = [[-0.499, -0.501], [0.0, -0.75], [0.499, -0.501]];
    let right = [[0.501, -0.499], [0.75, 0.0], [0.501, 0.499]];
    assert_eq!(points[..6], [top, right].concat());
    assert_eq!(points.len(), 12);
}

#[test]
fn lines_go_on_from_the_position_of_the_last_shape() {
    let mut path = GraphicsPath::new();
    path.push(PathInstruction::Rect {
        rect: Rectangle::new(1.0, 2.0, 3.0, 4.0),
        transform: Some(Matrix::new(2.0, 0.0, 0.0, 1.0, 5.0, 6.0)),
    });
    path.line_to(20.0, 20.0);
    let shapes = path.shapes();
    let Primitive::Polygon { points, .. } = &shapes.shapes()[1].shape else {
        panic!("there is no line");
    };
    assert_eq!(shapes.points(points), [[7.0, 8.0], [20.0, 20.0]]);
}

#[test]
fn only_paths_that_check_for_holes_have_them() {
    let mut inner = GraphicsPath::from_svg(
        "M0 0H30V30H0ZM10 10H20V20H10ZM12 12H14V14H12ZM50 0H60V10H50ZM52 2H54V4H52Z",
    )
    .unwrap();
    for check_for_holes in [false, true] {
        inner.check_for_holes = check_for_holes;
        let mut path = GraphicsPath::new();
        path.add_path(&inner, None);
        let shapes = path.shapes().shapes().iter();
        let holes: Vec<_> = shapes.map(|shape| shape.holes.len()).collect();
        if check_for_holes {
            assert_eq!(holes, [2, 1]);
        } else {
            assert_eq!(holes, [0; 5]);
        }
    }
}

#[test]
fn elliptical_arcs_take_the_side_and_the_size_that_the_flags_say() {
    let arc = |large_arc, sweep| {
        outline(|path| {
            path.move_to(0.0, 0.0);
            path.arc_to_svg(10.0, 10.0, 0.0, large_arc, sweep, 10.0, 10.0);
        })
    };
    // The second point tells the direction, the middle one the size.
    for (large_arc, sweep, second, middle) in [
        (false, false, [0.052, 1.022], [4.411, 8.291]),
        (false, true, [1.022, 0.052], [8.291, 4.411]),
        (true, false, [-1.022, 0.052], [-5.589, 18.291]),
        (true, true, [0.052, -1.022], [18.291, -5.589]),
    ] {
        let points = arc(large_arc, sweep);
        assert_eq!(points.len(), if large_arc { 22 } else { 8 });
        assert_eq!(points[1], second);
        assert_eq!(points[points.len() / 2], middle);
        assert_eq!(points.last(), Some(&[10.0, 10.0]));
    }
}

/// Rounding can make them a little larger than a quarter.
#[test]
fn quarters_of_circles_are_a_single_curve() {
    // The distance of the control points for a radius of 1
    let distance = 0.551_915;
    for number in 1..200 {
        let radius = number as f32 * 0.37;
        let arc = outline(|path| {
            path.move_to(radius, 0.0);
            path.arc_to_svg(radius, radius, 0.0, false, true, 0.0, radius);
        });
        let curve = outline(|path| {
            path.move_to(radius, 0.0);
            let near = radius * distance;
            path.bezier_curve_to(radius, near, near, radius, 0.0, radius, None);
        });
        assert_eq!(arc.len(), curve.len(), "{radius}");
    }
}

#[test]
fn elliptical_arcs_grow_if_they_do_not_reach_the_end() {
    let arc = |ry| {
        outline(|path| {
            path.move_to(0.0, 0.0);
            path.arc_to_svg(1.0, ry, 0.0, false, true, 20.0, 0.0);
        })
    };
    // Half a circle with the radius 10, and half an ellipse that is twice as high
    assert_eq!(arc(1.0)[7], [10.0, -10.0]);
    assert_eq!(arc(1.0).len(), 15);
    assert_eq!(arc(2.0)[9], [10.0, -20.0]);
    assert_eq!(arc(2.0).len(), 19);
}

#[test]
fn arcs_round_corners_in_both_directions() {
    let corner = |y| {
        outline(|path| {
            path.move_to(0.0, 0.0);
            path.arc_to(10.0, 0.0, 10.0, y, 2.0);
        })
    };
    let expected = [
        [0.0, 0.0],
        [8.0, 0.0],
        [8.518, 0.068],
        [9.0, 0.268],
        [9.414, 0.586],
        [9.732, 1.0],
        [9.932, 1.482],
        [10.0, 2.0],
    ];
    assert_eq!(corner(10.0), expected);
    assert_eq!(corner(-10.0), expected.map(|[x, y]| [x, 0.0 - y]));
}

#[test]
fn arcs_round_corners_that_turn_only_slightly() {
    let points = outline(|path| {
        path.move_to(0.0, 0.0);
        path.arc_to(100.0, 0.0, 200.0, 0.5, 100.0);
    });
    assert_eq!(points.len(), 8);
    assert_eq!([points[1], points[7]], [[99.75, 0.0], [100.25, 0.001]]);
}

/// Upstream draws a tiny arc, see docs/DEVIATIONS.md.
#[test]
fn corners_that_are_nearly_straight_have_no_arc() {
    let points = outline(|path| {
        path.move_to(0.0, 0.0);
        path.arc_to(100.0, 0.0, 200.0, 0.000_05, 100.0);
    });
    assert_eq!(points, [[0.0, 0.0], [100.0, 0.0]]);
}

/// In PixiJS, the transform would also move the first path, see docs/DEVIATIONS.md.
#[test]
fn paths_do_not_change_after_they_were_added_to_another() {
    let mut line = GraphicsPath::new();
    line.move_to(0.0, 0.0).line_to(5.0, 5.0);
    let mut path = GraphicsPath::new();
    path.add_path(&line, None).transform(&moved(10.0, 0.0));
    assert_eq!(line.bounds(), Bounds::new(0.0, 0.0, 5.0, 5.0));
    assert_eq!(path.bounds(), Bounds::new(10.0, 0.0, 15.0, 5.0));
    line.line_to(50.0, 50.0);
    assert_eq!(path.bounds(), Bounds::new(10.0, 0.0, 15.0, 5.0));
}

/// An arc with a negative radius starts a polygon without a point, from which nothing can go on.
#[test]
fn arcs_do_not_start_at_the_shape_before() {
    let mut path = GraphicsPath::new();
    path.rect(0.0, 0.0, 10.0, 10.0);
    path.poly([20.0, 0.0, 30.0, 0.0, 30.0, 10.0], true);
    path.arc(0.0, 0.0, -5.0, 0.0, 1.0, false);
    path.arc_to(50.0, 0.0, 50.0, 50.0, 5.0);
    path.arc_to_svg(5.0, 5.0, 0.0, false, false, 60.0, 60.0);
    assert_eq!(path.shapes().shapes().len(), 2);
    assert_eq!(path.bounds(), Bounds::new(0.0, 0.0, 30.0, 10.0));
}

#[test]
fn curves_that_go_back_on_a_line_are_divided() {
    let points = outline(|path| {
        path.move_to(0.0, 0.0);
        path.bezier_curve_to(100.0, 0.0, -50.0, 0.0, 10.0, 0.0, None);
    });
    assert_eq!(points.len(), 21);
    let largest = points.iter().fold(0.0, |max: f64, [x, _]| max.max(*x));
    assert_eq!(largest, 35.283);
    // A curve that does not go back
    let points = outline(|path| {
        path.move_to(0.0, 0.0);
        path.bezier_curve_to(10.0, 0.0, 20.0, 0.0, 30.0, 0.0, None);
    });
    assert_eq!(points, [[0.0, 0.0], [7.5, 0.0], [22.5, 0.0], [30.0, 0.0]]);
}

fn square_corners() -> [RoundedPoint; 4] {
    [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]].map(|[x, y]| Point::new(x, y).into())
}

#[test]
fn arcs_of_rounded_corners_end_in_the_middle_of_the_edges() {
    let points = outline(|path| {
        path.round_shape(square_corners(), 100.0, false, None);
    });
    // A circle with the radius 5. Its first point is there twice.
    assert_eq!(points.len(), 29);
    assert_eq!(
        points[..4],
        [[0.0, 5.0], [0.0, 5.0], [0.17, 3.706], [0.67, 2.5]]
    );
    for (index, expected) in [(7, [5.0, 0.0]), (14, [10.0, 5.0]), (21, [5.0, 10.0])] {
        assert_eq!(points[index], expected);
    }
}

#[test]
fn curves_of_rounded_corners_end_in_the_middle_of_the_edges() {
    let points = outline(|path| {
        path.round_shape(square_corners(), 2.0, true, None);
    });
    // As upstream, the second corner comes first.
    let first = [[8.0, 0.0], [8.875, 0.125], [9.875, 1.125], [10.0, 2.0]];
    assert_eq!(points[..4], first);
    assert_eq!(points.len(), 16);

    let triangle = [[0.0, 0.0], [20.0, 0.0], [0.0, 10.0]];
    let triangle = triangle.map(|[x, y]| Point::new(x, y).into());
    let points = outline(|path| {
        path.round_shape(triangle, 100.0, true, None);
    });
    assert_eq!([points[0], points[5]], [[10.0, 0.0], [10.0, 5.0]]);
    assert_eq!([points[10], points[15]], [[0.0, 5.0], [10.0, 0.0]]);
}

#[test]
fn short_curves_mirror_the_last_control_point() {
    let mut path = GraphicsPath::new();
    path.move_to(0.0, 0.0);
    path.quadratic_curve_to(5.0, 10.0, 10.0, 0.0, None);
    path.quadratic_curve_to_short(20.0, 0.0, None);
    path.bezier_curve_to(20.0, 5.0, 30.0, 5.0, 30.0, 0.0, None);
    path.bezier_curve_to_short(40.0, 5.0, 40.0, 0.0, None);
    let controls = path.instructions().iter().filter_map(|instruction| {
        Some(match instruction {
            PathInstruction::QuadraticCurveTo { control, .. } => *control,
            PathInstruction::BezierCurveTo { control1, .. } => *control1,
            _ => return None,
        })
    });
    let expected = [[5.0, 10.0], [15.0, -10.0], [20.0, 5.0], [30.0, -5.0]];
    let expected = expected.map(|[x, y]| Point::new(x, y));
    assert_eq!(controls.collect::<Vec<_>>(), expected);
}

#[test]
fn stars_are_half_as_wide_between_their_points_by_default() {
    let star = |inner_radius| {
        outline(|path| {
            path.star(0.0, 0.0, 4, 10.0, inner_radius, 0.0);
        })
    };
    let first = [[0.0, -10.0], [3.536, -3.536], [10.0, 0.0], [3.536, 3.536]];
    assert_eq!(star(0.0)[..4], first);
    assert_eq!(star(5.0), star(0.0));
    assert_eq!(star(0.0).len(), 8);
}

#[test]
fn paths_can_contain_each_other_64_levels_deep() {
    let mut path = GraphicsPath::new();
    let mut counts = Vec::new();
    for _ in 0..67 {
        let mut outer = GraphicsPath::new();
        outer.rect(0.0, 0.0, 1.0, 1.0).add_path(&path, None);
        path = outer;
        counts.push(path.shapes().shapes().len());
    }
    // The first one contains an empty path.
    assert_eq!(counts[62..], [63, 64, 1, 2, 3]);
}

/// The hit test of upstream decides like this about points at the height of a corner.
#[test]
fn polygons_contain_their_upper_and_left_edges() {
    let square = [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]];
    let is_inside = |x, y| polygon::contains(&square, [x, y]);
    assert!(is_inside(5.0, 0.0) && is_inside(0.0, 5.0));
    assert!(!is_inside(5.0, 10.0) && !is_inside(10.0, 5.0));
}

#[test]
fn strokes_of_polygons_are_hit_on_the_side_where_they_are_drawn() {
    let clockwise = [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]];
    let others = [[0.0, 0.0], [0.0, 10.0], [10.0, 10.0], [10.0, 0.0]];
    for points in [clockwise, others] {
        for (alignment, outside, inside) in [(0.0, 2.0, 0.0), (0.25, 1.5, 0.5), (1.0, 0.0, 2.0)] {
            for distance in [0.1, 0.4, 0.6, 1.4, 1.6, 1.9, 2.1] {
                let is_hit = |x, y| polygon::stroke_contains(&points, true, [x, y], 2.0, alignment);
                assert_eq!(is_hit(5.0, -distance), distance < outside);
                assert_eq!(is_hit(5.0, distance), distance < inside);
                // The last edge of one and the first of the other
                assert_eq!(is_hit(-distance, 5.0), distance < outside);
                assert_eq!(is_hit(distance, 5.0), distance < inside);
            }
        }
    }
}

#[test]
fn strokes_of_open_polygons_are_not_hit_between_their_ends() {
    let points = [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0]];
    let is_hit = |closed| polygon::stroke_contains(&points, closed, [5.0, 5.0], 2.0, 0.5);
    assert!(is_hit(true) && !is_hit(false));
}

/// As upstream
#[test]
fn strokes_are_hit_at_their_edges_but_only_on_one_side_of_their_ends() {
    let line = [[0.0, 0.0], [10.0, 0.0]];
    let is_hit = |x, y, alignment| polygon::stroke_contains(&line, false, [x, y], 2.0, alignment);
    let below = [is_hit(5.0, 2.0, 0.0), is_hit(5.0, 2.0, 1.0)];
    let above = [is_hit(5.0, -2.0, 0.0), is_hit(5.0, -2.0, 1.0)];
    let ahead = [is_hit(12.0, 0.0, 0.0), is_hit(11.0, 0.0, 1.0)];
    assert_eq!([below, above], [[true, false], [false, true]]);
    assert_eq!(ahead, [true, false]);
    assert!(!is_hit(5.0, 2.1, 0.0) && !is_hit(12.1, 0.0, 0.0));
}

#[test]
fn only_closed_polygons_have_a_miter_at_their_first_point() {
    let points = [[0.0, 0.0], [10.0, 2.0], [10.0, -2.0]];
    let ratio = |closed| polygon::miter_ratio(&points, closed, 10.0);
    // 1 / sin(half of the angle)
    let expected = [
        1.0 / (0.2_f64).atan().sin(),
        1.0 / (10.0_f64.atan2(2.0) / 2.0).sin(),
    ];
    assert!((ratio(true) - expected[0]).abs() < 1.0e-9);
    assert!((ratio(false) - expected[1]).abs() < 1.0e-9);
    assert_eq!(polygon::miter_ratio(&points, true, 2.0), 2.0);
}

#[test]
fn paths_have_a_limited_number_of_points() {
    let shapes = |path: GraphicsPath| {
        with_limits(|limits| limits.points = 1 << 16, || path.shapes().clone())
    };
    let allowed = 1 << 16..(1 << 16) + 5000;
    let mut path = GraphicsPath::new();
    // About 4000 points each
    for _ in 0..30 {
        path.arc(0.0, 0.0, 1.0e10, 0.0, 6.0, false).close_path();
    }
    let arcs = shapes(path);
    assert_eq!(arcs.shapes().len(), 16);
    assert!(allowed.contains(&arcs.cost()));

    // Every corner can have as many.
    let corners: Vec<_> = (0..100)
        .map(|index| RoundedPoint {
            x: index as f32 * 1.0e12,
            y: (index % 2) as f32 * 1.0e12,
            radius: Some(1.0e11),
        })
        .collect();
    let mut path = GraphicsPath::new();
    path.round_shape(corners, 0.0, false, None);
    assert!(allowed.contains(&shapes(path).cost()));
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
    let holes = |steps: u64| {
        let mut path = GraphicsPath::new();
        path.add_path(&inner, None);
        with_limits(
            |limits| limits.hole_steps = steps,
            || {
                let shapes = path.shapes();
                let holes = shapes.shapes()[0].holes.len();
                assert_eq!(shapes.shapes().len(), 101 - holes);
                assert_eq!(shapes.cost(), (101 * 4097) + (steps / 1024) as usize);
                holes
            },
        )
    };
    let each = 4097 * 4097;
    assert_eq!(holes(1 << 26), 3);
    assert_eq!(holes(4 * each), 4);
    assert_eq!(holes((4 * each) - 1), 3);
}

/// An open line ends where another shape begins.
#[test]
fn polygons_are_not_added_to_an_open_line() {
    let square = [20.0, 0.0, 30.0, 0.0, 30.0, 10.0, 20.0, 10.0];
    let mut inner = GraphicsPath::new();
    inner.line_to(40.0, 0.0).line_to(50.0, 5.0);
    let draw: [fn(&mut GraphicsPath, [f32; 8], &GraphicsPath); 2] = [
        |path, square, _| _ = path.poly(square, true),
        |path, _, inner| _ = path.add_path(inner, None),
    ];
    for (draw, expected) in draw.into_iter().zip([4, 3]) {
        let mut path = GraphicsPath::new();
        path.move_to(0.0, 0.0)
            .line_to(10.0, 0.0)
            .line_to(10.0, 10.0);
        draw(&mut path, square, &inner);
        let shapes = path.shapes();
        let polygons = shapes.shapes().iter().map(|shape| match &shape.shape {
            Primitive::Polygon { points, closed } => (points.len(), *closed),
            other => panic!("unexpected {other:?}"),
        });
        let polygons: Vec<_> = polygons.collect();
        assert_eq!(polygons, [(3, false), (expected, expected == 4)]);
    }
}

#[test]
fn strokes_of_slanted_edges_are_hit_on_the_side_where_they_are_drawn() {
    // Clockwise and off the origin
    let points = [[10.0, 20.0], [40.0, 30.0], [20.0, 60.0]];
    let is_hit = |[x, y]: [f64; 2], alignment| {
        polygon::stroke_contains(&points, true, [x, y], 6.0, alignment)
    };
    for index in 0..3 {
        let ([x1, y1], [x2, y2]) = (points[index], points[(index + 1) % 3]);
        let length = (x2 - x1).hypot(y2 - y1);
        // To the outside
        let at = |distance: f64| {
            [
                f64::midpoint(x1, x2) + ((y2 - y1) / length * distance),
                f64::midpoint(y1, y2) - ((x2 - x1) / length * distance),
            ]
        };
        for (alignment, outside, inside) in [(0.0, 6.0, 0.0), (0.5, 3.0, 3.0), (1.0, 0.0, 6.0)] {
            for distance in [0.5, 2.5, 3.5, 5.5, 6.5] {
                assert_eq!(is_hit(at(distance), alignment), distance < outside);
                assert_eq!(is_hit(at(-distance), alignment), distance < inside);
            }
        }
    }
}

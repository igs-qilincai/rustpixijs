// Ported from PixiJS v8.24.0 src/math-extras/__tests__/{Point,Rectangle,floatEqual,
// lineIntersection,segmentIntersection}.test.ts (MIT, see THIRD_PARTY_NOTICES.md).

use super::*;

#[test]
fn point_arithmetic() {
    let a = Point::new(1.0, 2.0);
    let b = Point::new(3.0, 4.0);
    assert_eq!(a.add(b), Point::new(4.0, 6.0));
    assert_eq!(a.subtract(b), Point::splat(-2.0));
    assert_eq!(a.multiply(b), Point::new(3.0, 8.0));
    assert_eq!(a.multiply_scalar(3.0), Point::new(3.0, 6.0));
    assert_eq!(a.dot(b), 11.0);
    assert_eq!(a.cross(b), -2.0);
    assert_eq!(b.cross(a), 2.0);
    assert_eq!(b.magnitude(), 5.0);
    assert_eq!(b.magnitude_squared(), 25.0);
    assert_eq!(b.normalize(), Point::new(0.6, 0.8));
    assert_eq!(b.normalize().magnitude(), 1.0);
    assert_eq!(a.project(b), Point::new(33.0 / 25.0, 44.0 / 25.0));
    assert_eq!(a.reflect(b), Point::new(-65.0, -86.0));
}

#[test]
fn normalization_and_projection_use_the_full_precision_of_the_length() {
    for scale in [f32::MIN_POSITIVE, 1.0e32] {
        let p = Point::new(3.0, 4.0).multiply_scalar(scale);
        assert_eq!(p.normalize(), Point::new(0.6, 0.8));
        assert_eq!(p.project(p), p);
    }
    for p in [
        Point::ZERO.normalize(),
        Point::splat(1.0).project(Point::ZERO),
    ] {
        assert!(p.x.is_nan() && p.y.is_nan());
    }
}

#[test]
fn rotation_uses_both_original_coordinates() {
    let angle = std::f32::consts::FRAC_PI_4;
    let mut p = Point::new(2.0, 3.0);
    let rotated = p.rotate(angle);
    let root = std::f32::consts::FRAC_1_SQRT_2;
    assert!((rotated.x + root).abs() < 1.0e-6);
    assert!((rotated.y - 5.0 * root).abs() < 1.0e-6);
    p = p.rotate(angle);
    assert_eq!(rotated, p);
}

#[test]
fn only_empty_rectangles_must_be_strictly_inside() {
    let a = Rectangle::new(0.0, 0.0, 100.0, 100.0);
    let b = Rectangle::new(100.0, 0.0, 100.0, 100.0);
    let c = Rectangle::new(25.0, 25.0, 50.0, 50.0);
    let d = Rectangle::new(150.0, 50.0, 0.0, 0.0);
    assert!(a.contains_rect_strict(&c));
    assert!(!c.contains_rect_strict(&a));
    assert!(!a.contains_rect_strict(&b));
    assert!(b.contains_rect_strict(&d));
    for r in [a, b, c] {
        assert!(r.contains_rect_strict(&r));
    }
    assert!(!d.contains_rect_strict(&d));
    let on_edge = Rectangle::new(0.0, 50.0, 0.0, 20.0);
    assert!(a.contains_rect(&on_edge));
    assert!(!a.contains_rect_strict(&on_edge));
    assert!(!a.contains_rect_strict(&Rectangle::new(0.0, 50.0, 1.0, -5.0)));
    assert!(a.contains_rect_strict(&Rectangle::new(0.0, 50.0, 1.0, 5.0)));
}

#[test]
fn equality_intersection_and_union() {
    let a = Rectangle::new(0.0, 0.0, 100.0, 100.0);
    let copy = Rectangle::new(0.0, 0.0, 100.0, 100.0);
    let b = Rectangle::new(50.0, 50.0, 100.0, 100.0);
    let c = Rectangle::new(100.0, 100.0, 100.0, 100.0);
    let empty = Rectangle::new(75.0, 75.0, 0.0, 0.0);
    assert_eq!(a, copy);
    assert_ne!(a, b);
    assert_eq!(a.intersection(&b), Rectangle::new(50.0, 50.0, 50.0, 50.0));
    for (left, right) in [(a, c), (empty, a), (a, empty), (empty, empty)] {
        assert_eq!(left.intersection(&right), Rectangle::EMPTY);
    }
    assert_eq!(a.union(&b), Rectangle::new(0.0, 0.0, 150.0, 150.0));
    let mut enlarged = a;
    enlarged.enlarge(&b);
    assert_eq!(a.union(&b), enlarged);
}

#[test]
fn narrow_rectangles_keep_their_size_at_large_coordinates() {
    let x = 16_777_216.0;
    let one = Rectangle::new(x, x, 1.0, 1.0);
    let larger = Rectangle::new(x, x, 1.5, 1.5);
    let smaller = Rectangle::new(x, x, 0.5, 0.5);
    assert_eq!(one.intersection(&larger), one);
    assert_eq!(one.union(&smaller), one);
    assert!(one.contains_rect_strict(&smaller));
    assert!(!smaller.contains_rect_strict(&one));
}

#[test]
fn equality_has_a_strict_absolute_tolerance() {
    assert!(float_equal(0.1 + 0.2, 0.3, None));
    assert!(!float_equal(0.1 + 0.2 + 0.00001, 0.3, None));
    assert!(!float_equal(f64::EPSILON, 0.0, None));
    assert!(float_equal(1.0, 1.0, Some(0.0)));
    assert!(float_equal(0.01, 0.0, Some(0.02)));
    assert!(!float_equal(0.02, 0.0, Some(0.02)));
    assert!(float_equal(f64::INFINITY, f64::INFINITY, None));
    assert!(!float_equal(f64::NAN, f64::NAN, None));
}

#[test]
fn lines_extend_beyond_segments_and_parallel_lines_have_no_unique_intersection() {
    let a = Point::new(1.0, 2.0);
    let short = Point::new(3.0, 4.0);
    let long = Point::new(11.0, 12.0);
    let c = Point::new(5.0, 8.0);
    let d = Point::new(10.0, 5.0);
    let expected = Some(Point::new(6.25, 7.25));
    assert_eq!(line_intersection(a, short, c, d), expected);
    assert_eq!(segment_intersection(a, long, c, d), expected);
    assert_eq!(segment_intersection(a, short, c, d), None);
    assert_eq!(segment_intersection(c, d, a, short), None);
    let e = Point::new(5.0, 6.0);
    let f = Point::new(7.0, 8.0);
    assert_eq!(line_intersection(a, short, e, f), None);
    assert_eq!(segment_intersection(a, long, e, f), None);
    assert_eq!(segment_intersection(a, long, long, c), Some(long));
    assert_eq!(line_intersection(a, a, c, d), None);
}

// Ported from PixiJS v8.24.0 src/maths/misc/getOrientationOfPoints.ts (MIT, see THIRD_PARTY_NOTICES.md).
// Ported from PixiJS v8.24.0 src/maths/misc/squaredDistanceToLineSegment.ts (MIT, see THIRD_PARTY_NOTICES.md).
// Ported from PixiJS v8.24.0 src/maths/point/pointInTriangle.ts (MIT, see THIRD_PARTY_NOTICES.md).

use super::{Point, coordinate};

/// Returns -1 for a clockwise polygon (y axis pointing down) and 1 for a counter-clockwise one.
///
/// `points` is a flat `[x, y, x, y, ...]` list. Fewer than three points give 1.
pub fn orientation_of_points(points: &[f32]) -> f32 {
    let len = points.len();
    if len < 6 {
        return 1.0;
    }

    let mut area = 0.0;
    let mut x1 = coordinate(points, len - 2);
    let mut y1 = coordinate(points, len - 1);
    for i in (0..len).step_by(2) {
        let x2 = coordinate(points, i);
        let y2 = coordinate(points, i + 1);
        area += (x2 - x1) * (y2 + y1);
        x1 = x2;
        y1 = y2;
    }

    if area < 0.0 { -1.0 } else { 1.0 }
}

/// Squared distance from `(x, y)` to the segment between `(x1, y1)` and `(x2, y2)`.
pub fn squared_distance_to_line_segment(x: f32, y: f32, x1: f32, y1: f32, x2: f32, y2: f32) -> f32 {
    segment_distance_squared([x, y, x1, y1, x2, y2].map(f64::from)) as f32
}

pub(crate) fn segment_distance_squared([x, y, x1, y1, x2, y2]: [f64; 6]) -> f64 {
    let a = x - x1;
    let b = y - y1;
    let c = x2 - x1;
    let d = y2 - y1;
    let dot = (a * c) + (b * d);
    let length_squared = (c * c) + (d * d);
    let param = if length_squared == 0.0 {
        -1.0
    } else {
        dot / length_squared
    };

    let (nearest_x, nearest_y) = if param < 0.0 {
        (x1, y1)
    } else if param > 1.0 {
        (x2, y2)
    } else {
        (x1 + (param * c), y1 + (param * d))
    };

    let dx = x - nearest_x;
    let dy = y - nearest_y;
    (dx * dx) + (dy * dy)
}

/// Whether `point` lies in the triangle `a`, `b`, `c`. The edge opposite `a` is excluded.
pub fn point_in_triangle(point: Point, a: Point, b: Point, c: Point) -> bool {
    let from_a = |p: Point| {
        (
            f64::from(p.x) - f64::from(a.x),
            f64::from(p.y) - f64::from(a.y),
        )
    };
    let (v2x, v2y) = from_a(c);
    let (v1x, v1y) = from_a(b);
    let (v0x, v0y) = from_a(point);

    let dot00 = (v2x * v2x) + (v2y * v2y);
    let dot01 = (v2x * v1x) + (v2y * v1y);
    let dot02 = (v2x * v0x) + (v2y * v0y);
    let dot11 = (v1x * v1x) + (v1y * v1y);
    let dot12 = (v1x * v0x) + (v1y * v0y);

    let inverse_denominator = 1.0 / ((dot00 * dot11) - (dot01 * dot01));
    let u = ((dot11 * dot02) - (dot01 * dot12)) * inverse_denominator;
    let v = ((dot00 * dot12) - (dot01 * dot02)) * inverse_denominator;

    u >= 0.0 && v >= 0.0 && u + v < 1.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn orientation_follows_the_winding() {
        let clockwise = [0.0, 0.0, 100.0, 0.0, 100.0, 100.0, 0.0, 100.0];
        let counter_clockwise = [0.0, 0.0, 0.0, 100.0, 100.0, 100.0, 100.0, 0.0];
        assert_eq!(orientation_of_points(&clockwise), -1.0);
        assert_eq!(orientation_of_points(&counter_clockwise), 1.0);
        assert_eq!(orientation_of_points(&clockwise[..4]), 1.0);
        assert_eq!(orientation_of_points(&clockwise[..7]), 1.0);
    }

    #[test]
    fn segment_distance_clamps_to_the_ends() {
        let distance = |x, y| squared_distance_to_line_segment(x, y, 0.0, 0.0, 10.0, 0.0);
        assert_eq!(distance(5.0, 3.0), 9.0);
        assert_eq!(distance(-3.0, 4.0), 25.0);
        assert_eq!(distance(13.0, 4.0), 25.0);
        // A zero-length segment is a point.
        assert_eq!(
            squared_distance_to_line_segment(3.0, 4.0, 0.0, 0.0, 0.0, 0.0),
            25.0
        );
    }

    #[test]
    fn triangle_includes_two_edges_and_excludes_the_third() {
        let [a, b, c] = [(0.0, 0.0), (10.0, 0.0), (0.0, 10.0)].map(Point::from);
        assert!(point_in_triangle(Point::new(2.0, 2.0), a, b, c));
        assert!(point_in_triangle(Point::new(5.0, 0.0), a, b, c));
        assert!(point_in_triangle(Point::new(0.0, 5.0), a, b, c));
        assert!(!point_in_triangle(Point::new(5.0, 5.0), a, b, c));
        assert!(!point_in_triangle(Point::new(6.0, 6.0), a, b, c));
        // A degenerate triangle contains nothing.
        assert!(!point_in_triangle(a, a, a, a));
    }
}

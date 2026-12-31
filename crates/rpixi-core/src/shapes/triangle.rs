// Ported from PixiJS v8.24.0 src/maths/shapes/Triangle.ts (MIT, see THIRD_PARTY_NOTICES.md).

use super::Rectangle;
use crate::math::{max, min, segment_distance_squared};

/// A triangle given by its three corners.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Triangle {
    pub x: f32,
    pub y: f32,
    pub x2: f32,
    pub y2: f32,
    pub x3: f32,
    pub y3: f32,
}

impl Triangle {
    pub const fn new(x: f32, y: f32, x2: f32, y2: f32, x3: f32, y3: f32) -> Self {
        Self {
            x,
            y,
            x2,
            y2,
            x3,
            y3,
        }
    }

    /// Whether the point lies in the triangle, including its edges.
    ///
    /// As upstream, the first corner itself is excluded if the corners are in clockwise order.
    pub fn contains(&self, x: f32, y: f32) -> bool {
        let [x, y] = [x, y].map(f64::from);
        let [[x1, y1], [x2, y2], [x3, y3]] = self.corners();

        let s = ((x1 - x3) * (y - y3)) - ((y1 - y3) * (x - x3));
        let t = ((x2 - x1) * (y - y1)) - ((y2 - y1) * (x - x1));
        if (s < 0.0) != (t < 0.0) && s != 0.0 && t != 0.0 {
            return false;
        }

        let d = ((x3 - x2) * (y - y2)) - ((y3 - y2) * (x - x2));
        d == 0.0 || (d < 0.0) == (s + t <= 0.0)
    }

    /// See [`ShapePrimitive::stroke_contains`](super::ShapePrimitive::stroke_contains).
    ///
    /// As upstream, `alignment` is ignored and the stroke is always centered on the edge.
    pub fn stroke_contains(&self, x: f32, y: f32, stroke_width: f32, _alignment: f32) -> bool {
        let [x, y] = [x, y].map(f64::from);
        let half_width = f64::from(stroke_width) / 2.0;
        let [a, b, c] = self.corners();
        [(a, b), (b, c), (c, a)]
            .into_iter()
            .any(|([x1, y1], [x2, y2])| {
                segment_distance_squared([x, y, x1, y1, x2, y2]) <= half_width * half_width
            })
    }

    pub fn bounds(&self) -> Rectangle {
        let min_x = min(min(self.x, self.x2), self.x3);
        let max_x = max(max(self.x, self.x2), self.x3);
        let min_y = min(min(self.y, self.y2), self.y3);
        let max_y = max(max(self.y, self.y2), self.y3);
        Rectangle::new(min_x, min_y, max_x - min_x, max_y - min_y)
    }

    fn corners(&self) -> [[f64; 2]; 3] {
        [[self.x, self.y], [self.x2, self.y2], [self.x3, self.y3]]
            .map(|corner| corner.map(f64::from))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TRIANGLE: Triangle = Triangle::new(0.0, 0.0, 100.0, 20.0, 50.0, 100.0);

    #[test]
    fn stroke_contains_a_point_on_the_first_edge() {
        assert!(TRIANGLE.stroke_contains(50.0, 10.0, 4.0, 0.5));
    }

    #[test]
    fn stroke_does_not_contain_an_interior_point_far_from_every_edge() {
        assert!(!TRIANGLE.stroke_contains(50.0, 50.0, 4.0, 0.5));
    }

    #[test]
    fn stroke_reaches_half_its_width_from_every_edge() {
        for (x, y) in [(50.0, 10.0), (75.0, 60.0), (25.0, 50.0)] {
            assert!(TRIANGLE.stroke_contains(x, y, 4.0, 0.5), "({x}, {y})");
        }
        for (x, y) in [(50.0, 13.0), (72.0, 60.0), (28.0, 50.0)] {
            assert!(!TRIANGLE.stroke_contains(x, y, 4.0, 0.5), "({x}, {y})");
        }
    }

    #[test]
    fn stroke_ignores_alignment() {
        for alignment in [0.0, 0.5, 1.0] {
            assert!(TRIANGLE.stroke_contains(50.0, 11.0, 4.0, alignment));
            assert!(TRIANGLE.stroke_contains(50.0, 9.0, 4.0, alignment));
        }
    }

    #[test]
    fn contains_interior_corners_and_edges() {
        for (x, y) in [(50.0, 50.0), (100.0, 20.0), (50.0, 100.0), (50.0, 10.0)] {
            assert!(TRIANGLE.contains(x, y), "({x}, {y})");
        }
        for (x, y) in [(50.0, 9.0), (-1.0, 0.0), (99.0, 99.0), (0.0, 50.0)] {
            assert!(!TRIANGLE.contains(x, y), "({x}, {y})");
        }

        assert!(!TRIANGLE.contains(0.0, 0.0));
        let counter_clockwise = Triangle::new(0.0, 0.0, 50.0, 100.0, 100.0, 20.0);
        assert!(counter_clockwise.contains(0.0, 0.0));
    }

    #[test]
    fn returns_framing_rectangle() {
        assert_eq!(TRIANGLE.bounds(), Rectangle::new(0.0, 0.0, 100.0, 100.0));
        assert_eq!(
            Triangle::new(5.0, 9.0, -5.0, 3.0, 1.0, -7.0).bounds(),
            Rectangle::new(-5.0, -7.0, 10.0, 16.0)
        );
    }
}

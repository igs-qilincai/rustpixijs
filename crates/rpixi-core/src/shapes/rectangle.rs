// Ported from PixiJS v8.24.0 src/maths/shapes/Rectangle.ts (MIT, see THIRD_PARTY_NOTICES.md).

use crate::bounds::Bounds;
use crate::math::{Matrix, Point, max, min};

/// An axis-aligned rectangle given by its top left corner and size.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rectangle {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Rectangle {
    pub const EMPTY: Self = Self::new(0.0, 0.0, 0.0, 0.0);

    pub const fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    /// Converts the extents as they are. Use [`Bounds::rectangle`] to turn empty bounds into an
    /// empty rectangle.
    pub fn from_bounds(bounds: &Bounds) -> Self {
        Self::new(
            bounds.min_x,
            bounds.min_y,
            bounds.max_x - bounds.min_x,
            bounds.max_y - bounds.min_y,
        )
    }

    pub const fn left(&self) -> f32 {
        self.x
    }

    pub const fn right(&self) -> f32 {
        self.x + self.width
    }

    pub const fn top(&self) -> f32 {
        self.y
    }

    pub const fn bottom(&self) -> f32 {
        self.y + self.height
    }

    /// Whether either side has zero length. A negative size does not count as empty.
    pub fn is_empty(&self) -> bool {
        self.left() == self.right() || self.top() == self.bottom()
    }

    pub const fn set(&mut self, x: f32, y: f32, width: f32, height: f32) -> &mut Self {
        *self = Self::new(x, y, width, height);
        self
    }

    /// Whether the point lies in the rectangle. The right and bottom edges are excluded.
    pub fn contains(&self, x: f32, y: f32) -> bool {
        self.has_area() && x >= self.x && x < self.right() && y >= self.y && y < self.bottom()
    }

    /// See [`ShapePrimitive::stroke_contains`](super::ShapePrimitive::stroke_contains).
    pub fn stroke_contains(&self, x: f32, y: f32, stroke_width: f32, alignment: f32) -> bool {
        if !self.has_area() {
            return false;
        }
        let [x, y, stroke_width, alignment] = [x, y, stroke_width, alignment].map(f64::from);
        let outer_width = stroke_width * (1.0 - alignment);
        let inner_width = stroke_width - outer_width;
        let [left, top, right, bottom] = self.edges();

        let in_outer = x >= left - outer_width
            && x <= right + outer_width
            && y >= top - outer_width
            && y <= bottom + outer_width;
        let in_inner = x > left + inner_width
            && x < right - inner_width
            && y > top + inner_width
            && y < bottom - inner_width;
        in_outer && !in_inner
    }

    /// Whether the intersection with `other` has an area. Sharing an edge is not enough.
    pub fn intersects(&self, other: &Self) -> bool {
        let x0 = if self.x < other.x { other.x } else { self.x };
        let x1 = if self.right() > other.right() {
            other.right()
        } else {
            self.right()
        };
        if x1 <= x0 {
            return false;
        }

        let y0 = if self.y < other.y { other.y } else { self.y };
        let y1 = if self.bottom() > other.bottom() {
            other.bottom()
        } else {
            self.bottom()
        };
        y1 > y0
    }

    /// Whether the intersection with `other` transformed by `transform` has an area.
    pub fn intersects_transformed(&self, other: &Self, transform: &Matrix) -> bool {
        let [x0, y0, x1, y1] = self.edges();
        if x1 <= x0 || y1 <= y0 {
            return false;
        }
        if other.right() <= other.left() || other.bottom() <= other.top() {
            return false;
        }

        let determinant = (f64::from(transform.a) * f64::from(transform.d))
            - (f64::from(transform.b) * f64::from(transform.c));
        if determinant == 0.0 {
            return false;
        }
        let sign = determinant.signum();

        let corner = |x: f32, y: f32| {
            let Point { x, y } = transform.apply(Point::new(x, y));
            (f64::from(x), f64::from(y))
        };
        let left_top = corner(other.left(), other.top());
        let left_bottom = corner(other.left(), other.bottom());
        let right_top = corner(other.right(), other.top());
        let right_bottom = corner(other.right(), other.bottom());

        // Separating axis test: first the axes of `self`, then the two edge normals of `other`.
        let range = |values: [f64; 4]| {
            let [a, b, c, d] = values;
            (min(min(a, b), min(c, d)), max(max(a, b), max(c, d)))
        };
        let (low, high) = range([left_top.0, left_bottom.0, right_top.0, right_bottom.0]);
        if high <= x0 || low >= x1 {
            return false;
        }
        let (low, high) = range([left_top.1, left_bottom.1, right_top.1, right_bottom.1]);
        if high <= y0 || low >= y1 {
            return false;
        }

        let separated_along = |normal_x: f64, normal_y: f64| {
            let project = |(x, y): (f64, f64)| (normal_x * x) + (normal_y * y);
            let (low, high) = range([(x0, y0), (x1, y0), (x0, y1), (x1, y1)].map(project));
            high <= project(left_top) || low >= project(right_bottom)
        };
        !separated_along(
            sign * (left_bottom.1 - left_top.1),
            sign * (left_top.0 - left_bottom.0),
        ) && !separated_along(
            sign * (left_top.1 - right_top.1),
            sign * (right_top.0 - left_top.0),
        )
    }

    /// Whether `other` lies in this rectangle. Always false if this rectangle has no area.
    pub fn contains_rect(&self, other: &Self) -> bool {
        self.contains(other.left(), other.top())
            && other.right() >= self.left()
            && other.right() <= self.right()
            && other.bottom() >= self.top()
            && other.bottom() <= self.bottom()
    }

    /// Grows the rectangle on every side.
    pub fn pad(&mut self, padding_x: f32, padding_y: f32) -> &mut Self {
        self.x -= padding_x;
        self.y -= padding_y;
        self.width += padding_x * 2.0;
        self.height += padding_y * 2.0;
        self
    }

    /// Shrinks to the intersection with `rectangle`. The size is 0 if they do not overlap.
    pub fn fit(&mut self, rectangle: &Self) -> &mut Self {
        let x1 = max(self.x, rectangle.x);
        let x2 = min(self.right(), rectangle.right());
        let y1 = max(self.y, rectangle.y);
        let y2 = min(self.bottom(), rectangle.bottom());
        self.set(x1, y1, max(x2 - x1, 0.0), max(y2 - y1, 0.0))
    }

    /// Grows to include `rectangle`.
    pub fn enlarge(&mut self, rectangle: &Self) -> &mut Self {
        let x1 = min(self.x, rectangle.x);
        let x2 = max(self.right(), rectangle.right());
        let y1 = min(self.y, rectangle.y);
        let y2 = max(self.bottom(), rectangle.bottom());
        self.set(x1, y1, x2 - x1, y2 - y1)
    }

    /// Grows to the pixel grid of `resolution`, ignoring overlaps below 0.001.
    pub fn ceil(&mut self, resolution: f32) -> &mut Self {
        self.ceil_f64(f64::from(resolution), 0.001)
    }

    /// Like [`Rectangle::ceil`] with a custom tolerance.
    pub fn ceil_with_eps(&mut self, resolution: f32, eps: f32) -> &mut Self {
        self.ceil_f64(f64::from(resolution), f64::from(eps))
    }

    // An `f32` sum would lose the tolerance for coordinates above about 8000.
    fn ceil_f64(&mut self, resolution: f64, eps: f64) -> &mut Self {
        let snap = |start: f32, size: f32| {
            let start = f64::from(start);
            let end = ((start + f64::from(size) - eps) * resolution).ceil() / resolution;
            let start = ((start + eps) * resolution).floor() / resolution;
            (start as f32, (end - start) as f32)
        };
        (self.x, self.width) = snap(self.x, self.width);
        (self.y, self.height) = snap(self.y, self.height);
        self
    }

    /// Multiplies position and size.
    pub fn scale(&mut self, x: f32, y: f32) -> &mut Self {
        self.x *= x;
        self.y *= y;
        self.width *= x;
        self.height *= y;
        self
    }

    pub const fn bounds(&self) -> Self {
        *self
    }

    fn has_area(&self) -> bool {
        // Negated so that a NaN size behaves as upstream: it is not rejected here.
        !(self.width <= 0.0 || self.height <= 0.0)
    }

    fn edges(&self) -> [f64; 4] {
        [self.left(), self.top(), self.right(), self.bottom()].map(f64::from)
    }
}

#[cfg(test)]
mod tests {
    use std::f32::consts::PI;

    use super::*;

    #[track_caller]
    fn assert_edges(rectangle: &Rectangle, left: f32, top: f32, right: f32, bottom: f32) {
        assert_eq!(rectangle.left(), left);
        assert_eq!(rectangle.top(), top);
        assert_eq!(rectangle.right(), right);
        assert_eq!(rectangle.bottom(), bottom);
    }

    #[test]
    fn creates_a_new_rectangle() {
        assert_edges(&Rectangle::new(5.0, 5.0, 1.0, 1.0), 5.0, 5.0, 6.0, 6.0);
        assert_edges(&Rectangle::EMPTY, 0.0, 0.0, 0.0, 0.0);
    }

    #[test]
    fn checks_if_point_is_within_rectangle() {
        let rectangle = Rectangle::new(10.0, 10.0, 10.0, 10.0);
        for (x, y) in [(10.0, 10.0), (10.0, 19.0), (19.0, 10.0), (15.0, 15.0)] {
            assert!(rectangle.contains(x, y), "({x}, {y})");
        }
        for (x, y) in [
            (10.0, 9.0),
            (9.0, 10.0),
            (10.0, 20.0),
            (20.0, 10.0),
            (21.0, 21.0),
        ] {
            assert!(!rectangle.contains(x, y), "({x}, {y})");
        }

        let flat = Rectangle::new(10.0, 10.0, 10.0, 0.0);
        for (x, y) in [
            (10.0, 10.0),
            (20.0, 20.0),
            (15.0, 15.0),
            (10.0, 9.0),
            (9.0, 10.0),
            (21.0, 21.0),
        ] {
            assert!(!flat.contains(x, y), "({x}, {y})");
        }
    }

    /// Checks every position on the horizontal and on the vertical line through (50, 50).
    #[track_caller]
    fn assert_stroke(positions: [f32; 4], width: f32, alignment: f32, expected: bool) {
        let rectangle = Rectangle::new(10.0, 10.0, 100.0, 100.0);
        for position in positions {
            for (x, y) in [(position, 50.0), (50.0, position)] {
                assert_eq!(
                    rectangle.stroke_contains(x, y, width, alignment),
                    expected,
                    "({x}, {y}), width {width}, alignment {alignment}"
                );
            }
        }
    }

    #[test]
    fn stroke_contains_with_alignment_0() {
        assert_stroke([10.0, 110.0, 10.0, 110.0], 1.0, 0.0, true);
        assert_stroke([8.0, 10.0, 110.0, 112.0], 20.0, 0.0, true);
        assert_stroke([4.0, 11.0, 109.0, 116.0], 5.0, 0.0, false);
    }

    #[test]
    fn stroke_contains_with_alignment_1() {
        assert_stroke([10.0, 110.0, 10.0, 110.0], 1.0, 1.0, true);
        assert_stroke([10.0, 12.0, 108.0, 110.0], 20.0, 1.0, true);
        assert_stroke([9.0, 16.0, 104.0, 111.0], 5.0, 1.0, false);
    }

    #[test]
    fn stroke_contains_with_alignment_0_5() {
        assert_stroke([10.0, 110.0, 10.0, 110.0], 1.0, 0.5, true);
        assert_stroke([8.0, 12.0, 108.0, 112.0], 20.0, 0.5, true);
        assert_stroke([7.0, 13.0, 107.0, 113.0], 5.0, 0.5, false);
    }

    #[test]
    fn stroke_contains_near_and_beyond_the_edge() {
        let rectangle = Rectangle::new(10.0, 10.0, 100.0, 100.0);
        for (x, y) in [(107.0, 58.0), (117.0, 70.0), (14.0, 111.0)] {
            assert!(rectangle.stroke_contains(x, y, 20.0, 0.5), "({x}, {y})");
        }
        for (x, y) in [(5.0, 5.0), (115.0, 10.0), (10.0, 115.0)] {
            assert!(!rectangle.stroke_contains(x, y, 4.0, 0.5), "({x}, {y})");
        }
    }

    #[test]
    fn enlarges_rectangle() {
        let mut rectangle = Rectangle::new(10.0, 10.0, 10.0, 10.0);
        rectangle.enlarge(&Rectangle::new(15.0, 15.0, 10.0, 10.0));
        assert_edges(&rectangle, 10.0, 10.0, 25.0, 25.0);

        let mut rectangle = Rectangle::new(10.0, 10.0, 10.0, 10.0);
        rectangle.enlarge(&Rectangle::EMPTY);
        assert_edges(&rectangle, 0.0, 0.0, 20.0, 20.0);
    }

    #[test]
    fn pads_rectangle() {
        for (x, y, [left, top, right, bottom]) in [
            (10.0, 10.0, [0.0, 0.0, 30.0, 30.0]),
            (0.0, 0.0, [10.0, 10.0, 20.0, 20.0]),
            (0.0, 10.0, [10.0, 0.0, 20.0, 30.0]),
        ] {
            let mut rectangle = Rectangle::new(10.0, 10.0, 10.0, 10.0);
            rectangle.pad(x, y);
            assert_edges(&rectangle, left, top, right, bottom);
        }
    }

    #[test]
    fn fits_rectangle() {
        for (rectangle, other, [left, top, right, bottom]) in [
            (
                Rectangle::new(-10.0, -10.0, 5.0, 5.0),
                Rectangle::new(0.0, 0.0, 10.0, 10.0),
                [0.0, 0.0, 0.0, 0.0],
            ),
            (
                Rectangle::new(0.0, 0.0, 20.0, 20.0),
                Rectangle::new(10.0, 0.0, 20.0, 20.0),
                [10.0, 0.0, 20.0, 20.0],
            ),
            (
                Rectangle::new(10.0, 10.0, 20.0, 25.0),
                Rectangle::new(22.0, 24.0, 20.0, 20.0),
                [22.0, 24.0, 30.0, 35.0],
            ),
            (
                Rectangle::new(11.0, 10.0, 20.0, 25.0),
                Rectangle::new(10.0, 9.0, 13.0, 10.0),
                [11.0, 10.0, 23.0, 19.0],
            ),
        ] {
            let mut fitted = rectangle;
            fitted.fit(&other);
            assert_edges(&fitted, left, top, right, bottom);
        }
    }

    // The example values are from the upstream documentation.
    #[test]
    fn aligns_to_the_pixel_grid() {
        let mut rectangle = Rectangle::new(10.2, 10.6, 100.8, 100.4);
        rectangle.ceil(1.0);
        assert_eq!(rectangle, Rectangle::new(10.0, 10.0, 101.0, 101.0));

        let mut rectangle = Rectangle::new(10.2, 10.6, 100.0, 100.0);
        rectangle.ceil(2.0);
        assert_eq!(rectangle, Rectangle::new(10.0, 10.5, 100.5, 100.5));

        // Overlaps below the tolerance do not add a pixel, even far from the origin.
        let mut rectangle = Rectangle::new(20000.0, 5.9995, 100.0, 10.001);
        rectangle.ceil(1.0);
        assert_eq!(rectangle, Rectangle::new(20000.0, 6.0, 100.0, 10.0));

        let mut rectangle = Rectangle::new(0.0, 0.0, 10.05, 10.2);
        rectangle.ceil_with_eps(1.0, 0.1);
        assert_eq!(rectangle, Rectangle::new(0.0, 0.0, 10.0, 11.0));
    }

    #[test]
    fn emptiness_ignores_negative_sizes() {
        assert!(Rectangle::new(5.0, 5.0, 0.0, 10.0).is_empty());
        assert!(!Rectangle::new(5.0, 5.0, 1.0, 1.0).is_empty());
        assert!(!Rectangle::new(5.0, 5.0, -1.0, 1.0).is_empty());
    }

    #[test]
    fn converts_bounds_without_clamping() {
        let bounds = Bounds::new(10.0, 20.0, 5.0, 50.0);
        assert_eq!(
            Rectangle::from_bounds(&bounds),
            Rectangle::new(10.0, 20.0, -5.0, 30.0)
        );
    }

    #[test]
    fn intersects_if_the_shared_area_is_not_empty() {
        let a = Rectangle::new(0.0, 0.0, 100.0, 100.0);
        let b = Rectangle::new(100.0, 0.0, 100.0, 100.0);
        let c = Rectangle::new(0.0, 100.0, 100.0, 100.0);
        let d = Rectangle::new(100.0, 100.0, 100.0, 100.0);
        let e = Rectangle::new(50.0, 50.0, 100.0, 100.0);
        let f = Rectangle::new(150.0, 175.0, 0.0, 0.0);

        for (first, second, expected) in [
            (e, a, true),
            (e, b, true),
            (e, c, true),
            (e, d, true),
            (a, e, true),
            (b, e, true),
            (c, e, true),
            (d, e, true),
            // Sharing a side or a point is not intersecting.
            (a, b, false),
            (b, d, false),
            (c, b, false),
            // Without area there is no intersection, not even with itself.
            (f, d, false),
            (f, f, false),
            (a, a, true),
            (b, b, true),
            (c, c, true),
            (d, d, true),
            (e, e, true),
        ] {
            assert_eq!(first.intersects(&second), expected, "{first:?} {second:?}");
            assert_eq!(
                first.intersects_transformed(&second, &Matrix::IDENTITY),
                expected,
                "{first:?} {second:?}"
            );
        }
    }

    #[test]
    fn intersects_with_a_transform() {
        let a = Rectangle::new(0.0, 0.0, 100.0, 100.0);
        for (x, y, expected) in [(0.0, 1.0, false), (0.5, 0.5, true), (2.0, 2.0, true)] {
            let mut matrix = Matrix::IDENTITY;
            matrix.scale(x, y);
            assert_eq!(a.intersects_transformed(&a, &matrix), expected);
        }

        let mut rotated = Matrix::IDENTITY;
        rotated.translate(-50.0, -50.0).rotate(PI / 4.0);
        let mut mirrored = rotated;
        mirrored.scale(-1.0, 1.0);
        for matrix in [rotated, mirrored] {
            for (x, y, expected) in [
                (-35.0, -35.0, true),
                (-36.0, -36.0, false),
                (135.0, -35.0, true),
                (136.0, -36.0, false),
                (-35.0, 135.0, true),
                (-36.0, 136.0, false),
                (135.0, 135.0, true),
                (136.0, 136.0, false),
            ] {
                let mut moved = matrix;
                moved.translate(x, y);
                assert_eq!(a.intersects_transformed(&a, &moved), expected, "({x}, {y})");
            }
        }
    }

    #[test]
    fn contains_rect() {
        let outer = Rectangle::new(0.0, 0.0, 100.0, 100.0);
        for (outer, inner, expected) in [
            (outer, Rectangle::new(25.0, 25.0, 50.0, 50.0), true),
            (outer, Rectangle::new(50.0, 50.0, 100.0, 100.0), false),
            (
                Rectangle::new(0.0, 0.0, 50.0, 50.0),
                Rectangle::new(100.0, 100.0, 50.0, 50.0),
                false,
            ),
            (
                Rectangle::new(0.0, 0.0, 0.0, 100.0),
                Rectangle::new(0.0, 0.0, 50.0, 50.0),
                false,
            ),
            (
                Rectangle::new(0.0, 0.0, 100.0, 0.0),
                Rectangle::new(0.0, 0.0, 50.0, 50.0),
                false,
            ),
            // Touching the edges from the inside.
            (outer, Rectangle::new(0.0, 0.0, 50.0, 50.0), true),
            (outer, Rectangle::new(0.0, 25.0, 50.0, 50.0), true),
            (outer, Rectangle::new(25.0, 0.0, 50.0, 50.0), true),
            (outer, Rectangle::new(50.0, 25.0, 50.0, 50.0), true),
            (outer, Rectangle::new(25.0, 50.0, 50.0, 50.0), true),
            (outer, Rectangle::new(50.0, 50.0, 50.0, 50.0), true),
            (outer, outer, true),
        ] {
            assert_eq!(outer.contains_rect(&inner), expected, "{inner:?}");
        }
    }
}

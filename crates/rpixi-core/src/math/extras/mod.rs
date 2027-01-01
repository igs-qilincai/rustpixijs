//! Vector arithmetic, rectangle operations and intersections from `pixi.js/math-extras`.
//!
//! Import the extension traits where these methods are needed.
//! ```
//! use rpixi_core::math::{Point, extras::PointExtras};
//!
//! let velocity = Point::new(3.0, 4.0);
//! assert_eq!(velocity.magnitude(), 5.0);
//! ```

// Ported from PixiJS v8.24.0 src/math-extras/{pointExtras,rectangleExtras,util}.ts
// (MIT, see THIRD_PARTY_NOTICES.md).

use super::Point;
use crate::shapes::Rectangle;

#[cfg(test)]
mod tests;

/// Operations on two-dimensional vectors. Each operation returns a new value.
pub trait PointExtras: Sized {
    fn add(self, other: Self) -> Self;
    fn subtract(self, other: Self) -> Self;
    /// Multiplies corresponding coordinates.
    fn multiply(self, other: Self) -> Self;
    fn multiply_scalar(self, scalar: f32) -> Self;
    fn dot(self, other: Self) -> f32;
    /// The z component of the cross product.
    fn cross(self, other: Self) -> f32;
    /// Returns a vector of length one. Both coordinates are NaN for a zero vector.
    fn normalize(self) -> Self;
    fn magnitude(self) -> f32;
    fn magnitude_squared(self) -> f32;
    /// Projects onto another vector. Projecting onto a zero vector gives two NaNs.
    fn project(self, onto: Self) -> Self;
    /// Reflects the vector about a surface. The caller supplies a unit normal.
    fn reflect(self, normal: Self) -> Self;
    /// Rotates about the origin. Positive angles are clockwise when y points down.
    fn rotate(self, radians: f32) -> Self;
}

fn dot(a: Point, b: Point) -> f64 {
    f64::from(a.x) * f64::from(b.x) + f64::from(a.y) * f64::from(b.y)
}

impl PointExtras for Point {
    fn add(self, other: Self) -> Self {
        Self::new(self.x + other.x, self.y + other.y)
    }

    fn subtract(self, other: Self) -> Self {
        Self::new(self.x - other.x, self.y - other.y)
    }

    fn multiply(self, other: Self) -> Self {
        Self::new(self.x * other.x, self.y * other.y)
    }

    fn multiply_scalar(self, scalar: f32) -> Self {
        Self::new(self.x * scalar, self.y * scalar)
    }

    fn dot(self, other: Self) -> f32 {
        dot(self, other) as f32
    }

    fn cross(self, other: Self) -> f32 {
        dot(self, Self::new(other.y, -other.x)) as f32
    }

    fn normalize(self) -> Self {
        let length = dot(self, self).sqrt();
        let unit = |x| (f64::from(x) / length) as f32;
        Self::new(unit(self.x), unit(self.y))
    }

    fn magnitude(self) -> f32 {
        dot(self, self).sqrt() as f32
    }

    fn magnitude_squared(self) -> f32 {
        dot(self, self) as f32
    }

    fn project(self, onto: Self) -> Self {
        let factor = dot(self, onto) / dot(onto, onto);
        let project = |x| (f64::from(x) * factor) as f32;
        Self::new(project(onto.x), project(onto.y))
    }

    fn reflect(self, normal: Self) -> Self {
        let factor = 2.0 * dot(self, normal);
        let reflect = |x, n| (f64::from(x) - factor * f64::from(n)) as f32;
        Self::new(reflect(self.x, normal.x), reflect(self.y, normal.y))
    }

    fn rotate(self, radians: f32) -> Self {
        let (sin, cos) = f64::from(radians).sin_cos();
        let [x, y] = [self.x, self.y].map(f64::from);
        Self::new((x * cos - y * sin) as f32, (x * sin + y * cos) as f32)
    }
}

/// Additional operations on rectangles. Use `==` for equality.
pub trait RectangleExtras: Sized {
    /// PixiJS's math-extras version of `containsRect`. When either size of `other`
    /// is non-positive, all four edge comparisons are strict. This differs from
    /// [`Rectangle::contains_rect`] on the boundary.
    fn contains_rect_strict(&self, other: &Self) -> bool;
    /// The common area, or [`Rectangle::EMPTY`] when the edges only touch or do not meet.
    fn intersection(&self, other: &Self) -> Self;
    /// The smallest axis-aligned rectangle covering both.
    fn union(&self, other: &Self) -> Self;
}

impl RectangleExtras for Rectangle {
    fn contains_rect_strict(&self, other: &Self) -> bool {
        let inside = |a, b| {
            if other.width <= 0.0 || other.height <= 0.0 {
                a < b
            } else {
                a <= b
            }
        };
        inside(self.x, other.x)
            && inside(self.y, other.y)
            && inside(other.right(), self.right())
            && inside(other.bottom(), self.bottom())
    }

    fn intersection(&self, other: &Self) -> Self {
        let mut result = *self;
        result.fit(other);
        if result.width <= 0.0 || result.height <= 0.0 {
            Self::EMPTY
        } else {
            result
        }
    }

    fn union(&self, other: &Self) -> Self {
        let mut result = *self;
        result.enlarge(other);
        result
    }
}

/// Tests exact equality or an absolute difference strictly below `epsilon`.
/// `None` uses [`f64::EPSILON`], JavaScript's `Number.EPSILON`.
pub fn float_equal(a: f64, b: f64, epsilon: Option<f64>) -> bool {
    a == b || (a - b).abs() < epsilon.unwrap_or(f64::EPSILON)
}

/// The unique intersection of the two infinite lines, if any.
pub fn line_intersection(a: Point, b: Point, c: Point, d: Point) -> Option<Point> {
    crossing(a, b, c, d, false)
}

/// Where segments AB and CD intersect, including their endpoints. Parallel or
/// coincident segments have no unique line intersection and give `None`.
pub fn segment_intersection(a: Point, b: Point, c: Point, d: Point) -> Option<Point> {
    crossing(a, b, c, d, true)
}

fn crossing(a: Point, b: Point, c: Point, d: Point, bounded: bool) -> Option<Point> {
    let [ax, ay, bx, by, cx, cy, dx, dy] = [a.x, a.y, b.x, b.y, c.x, c.y, d.x, d.y].map(f64::from);
    let (ab_x, ab_y) = (bx - ax, by - ay);
    let (cd_x, cd_y) = (dx - cx, dy - cy);
    let det = ab_x * cd_y - ab_y * cd_x;
    if float_equal(det, 0.0, None) {
        return None;
    }
    let (x, y) = (ax - cx, ay - cy);
    let t = (cd_x * y - cd_y * x) / det;
    let u = (ab_x * y - ab_y * x) / det;
    if bounded && (!(0.0..=1.0).contains(&t) || !(0.0..=1.0).contains(&u)) {
        return None;
    }
    Some(Point::new((ax + t * ab_x) as f32, (cy + u * cd_y) as f32))
}

// Ported from PixiJS v8.24.0 src/maths/shapes/Circle.ts (MIT, see THIRD_PARTY_NOTICES.md).

use super::Rectangle;

/// A circle given by its center and radius.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Circle {
    pub x: f32,
    pub y: f32,
    pub radius: f32,
}

impl Circle {
    pub const fn new(x: f32, y: f32, radius: f32) -> Self {
        Self { x, y, radius }
    }

    /// Whether the point lies in the circle, including its edge.
    pub fn contains(&self, x: f32, y: f32) -> bool {
        if self.radius <= 0.0 {
            return false;
        }
        let radius = f64::from(self.radius);
        self.distance_squared(x, y) <= radius * radius
    }

    /// See [`ShapePrimitive::stroke_contains`](super::ShapePrimitive::stroke_contains).
    pub fn stroke_contains(&self, x: f32, y: f32, stroke_width: f32, alignment: f32) -> bool {
        if self.radius == 0.0 {
            return false;
        }
        let radius = f64::from(self.radius);
        let width = f64::from(stroke_width);
        let outer_width = (1.0 - f64::from(alignment)) * width;
        let inner_radius = radius - (width - outer_width);
        let distance = self.distance_squared(x, y).sqrt();
        distance <= radius + outer_width && (inner_radius <= 0.0 || distance > inner_radius)
    }

    pub fn bounds(&self) -> Rectangle {
        Rectangle::new(
            self.x - self.radius,
            self.y - self.radius,
            self.radius * 2.0,
            self.radius * 2.0,
        )
    }

    fn distance_squared(&self, x: f32, y: f32) -> f64 {
        let dx = f64::from(self.x) - f64::from(x);
        let dy = f64::from(self.y) - f64::from(y);
        (dx * dx) + (dy * dy)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn creates_a_new_circle() {
        assert_eq!(Circle::default(), Circle::new(0.0, 0.0, 0.0));

        let circle = Circle::new(10.0, 10.0, 5.0);
        assert_eq!(circle.x, 10.0);
        assert_eq!(circle.y, 10.0);
        assert_eq!(circle.radius, 5.0);
    }

    #[test]
    fn checks_if_point_is_within_circle() {
        let circle = Circle::new(10.0, 10.0, 5.0);
        for (x, y) in [
            (10.0, 10.0),
            (10.0, 15.0),
            (15.0, 10.0),
            (5.0, 10.0),
            (6.0, 7.0),
            (7.0, 6.0),
            (7.0, 7.0),
            (13.0, 14.0),
            (14.0, 13.0),
        ] {
            assert!(circle.contains(x, y), "({x}, {y})");
        }
        for (x, y) in [(14.0, 14.0), (10.0, 16.0), (11.0, 15.0), (0.0, 0.0)] {
            assert!(!circle.contains(x, y), "({x}, {y})");
        }

        assert!(!Circle::new(10.0, 10.0, 0.0).contains(10.0, 10.0));
    }

    #[test]
    fn checks_if_point_is_within_circle_stroke() {
        let circle = Circle::new(10.0, 10.0, 5.0);
        for (x, y, width, alignment, expected) in [
            (10.0 + 5.0, 10.0, 4.0, 0.5, true),
            (10.0 - 5.0, 10.0, 4.0, 0.5, true),
            (10.0, 10.0 + 5.0, 4.0, 0.5, true),
            (10.0, 10.0 - 5.0, 4.0, 0.5, true),
            (10.0 + 5.0, 10.0, 2.0, 0.5, true),
            (10.0 - 5.0, 10.0, 2.0, 0.5, true),
            (20.0 + 5.0, 10.0, 4.0, 0.5, false),
            (10.0, 20.0 + 5.0, 4.0, 0.5, false),
            // outer stroke
            (10.0 + 5.0 + 0.0, 10.0, 2.0, 0.0, false),
            (10.0 + 5.0 + 0.1, 10.0, 2.0, 0.0, true),
            (10.0 + 5.0 + 2.0, 10.0, 2.0, 0.0, true),
            // center stroke
            (10.0 + 5.0 - 1.0, 10.0, 2.0, 0.5, false),
            (10.0 + 5.0 - 0.9, 10.0, 2.0, 0.5, true),
            (10.0 + 5.0 + 1.0, 10.0, 2.0, 0.5, true),
            (10.0 + 5.0 + 1.1, 10.0, 2.0, 0.5, false),
            // inner stroke
            (10.0 + 5.0 - 2.0, 10.0, 2.0, 1.0, false),
            (10.0 + 5.0 - 1.9, 10.0, 2.0, 1.0, true),
            (10.0 + 5.0 + 0.0, 10.0, 2.0, 1.0, true),
            (10.0 + 5.0 + 0.1, 10.0, 2.0, 1.0, false),
        ] {
            assert_eq!(
                circle.stroke_contains(x, y, width, alignment),
                expected,
                "({x}, {y}), width {width}, alignment {alignment}"
            );
        }
    }

    #[test]
    fn includes_the_center_once_the_stroke_fills_the_circle() {
        let circle = Circle::new(10.0, 20.0, 5.0);
        assert!(!circle.stroke_contains(10.0, 20.0, 9.0, 0.5));
        assert!(circle.stroke_contains(10.0, 20.0, 10.0, 0.5));
        assert!(circle.stroke_contains(10.0, 20.0, 11.0, 0.5));
        assert!(circle.stroke_contains(10.0, 20.0, 5.0, 1.0));
        assert!(!circle.stroke_contains(16.0, 20.0, 5.0, 1.0));
    }

    #[test]
    fn returns_framing_rectangle() {
        let bounds = Circle::new(10.0, 10.0, 5.0).bounds();
        assert_eq!(bounds.left(), 5.0);
        assert_eq!(bounds.top(), 5.0);
        assert_eq!(bounds.right(), 15.0);
        assert_eq!(bounds.bottom(), 15.0);
    }
}

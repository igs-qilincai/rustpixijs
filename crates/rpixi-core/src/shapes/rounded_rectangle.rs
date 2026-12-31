// Ported from PixiJS v8.24.0 src/maths/shapes/RoundedRectangle.ts (MIT, see THIRD_PARTY_NOTICES.md).

use super::Rectangle;
use crate::math::{max, min};

/// A rectangle with rounded corners.
///
/// A radius above half of the shorter side is drawn, and hit tested, as half of the shorter side.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RoundedRectangle {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub radius: f32,
}

impl Default for RoundedRectangle {
    /// An empty rectangle with a radius of 20.
    fn default() -> Self {
        Self::new(0.0, 0.0, 0.0, 0.0, 20.0)
    }
}

impl RoundedRectangle {
    pub const fn new(x: f32, y: f32, width: f32, height: f32, radius: f32) -> Self {
        Self {
            x,
            y,
            width,
            height,
            radius,
        }
    }

    pub const fn bounds(&self) -> Rectangle {
        Rectangle::new(self.x, self.y, self.width, self.height)
    }

    /// Whether the point lies in the shape, including its edge.
    pub fn contains(&self, x: f32, y: f32) -> bool {
        if self.width <= 0.0 || self.height <= 0.0 {
            return false;
        }
        let bounds = self.bounds();
        if !(x >= self.x && x <= bounds.right() && y >= self.y && y <= bounds.bottom()) {
            return false;
        }

        let radius = self.drawn_radius();
        let [x, y] = [x, y].map(f64::from);
        let Corners {
            left,
            top,
            right,
            bottom,
        } = self.corners(radius);
        if (y >= top && y <= bottom) || (x >= left && x <= right) {
            return true;
        }
        [(left, top), (right, top), (right, bottom), (left, bottom)]
            .into_iter()
            .any(|(corner_x, corner_y)| {
                let dx = x - corner_x;
                let dy = y - corner_y;
                (dx * dx) + (dy * dy) <= radius * radius
            })
    }

    /// See [`ShapePrimitive::stroke_contains`](super::ShapePrimitive::stroke_contains).
    pub fn stroke_contains(&self, x: f32, y: f32, stroke_width: f32, alignment: f32) -> bool {
        let radius = self.drawn_radius();
        let [x, y, stroke_width, alignment] = [x, y, stroke_width, alignment].map(f64::from);
        let outer_width = stroke_width * (1.0 - alignment);
        let inner_width = stroke_width - outer_width;

        let bounds = self.bounds();
        let [left_edge, top_edge, right_edge, bottom_edge] =
            [bounds.left(), bounds.top(), bounds.right(), bounds.bottom()].map(f64::from);
        let Corners {
            left,
            top,
            right,
            bottom,
        } = self.corners(radius);

        let near_vertical_edge = (x >= left_edge - outer_width && x <= left_edge + inner_width)
            || (x >= right_edge - inner_width && x <= right_edge + outer_width);
        if near_vertical_edge && y >= top && y <= bottom {
            return true;
        }
        let near_horizontal_edge = (y >= top_edge - outer_width && y <= top_edge + inner_width)
            || (y >= bottom_edge - inner_width && y <= bottom_edge + outer_width);
        if near_horizontal_edge && x >= left && x <= right {
            return true;
        }

        let near_corner = |corner_x: f64, corner_y: f64| {
            let dx = x - corner_x;
            let dy = y - corner_y;
            let distance = ((dx * dx) + (dy * dy)).sqrt();
            distance >= radius - inner_width && distance <= radius + outer_width
        };
        (x < left && y < top && near_corner(left, top))
            || (x > right && y < top && near_corner(right, top))
            || (x > right && y > bottom && near_corner(right, bottom))
            || (x < left && y > bottom && near_corner(left, bottom))
    }

    fn drawn_radius(&self) -> f64 {
        let shorter_side = f64::from(min(self.width, self.height));
        max(0.0, min(f64::from(self.radius), shorter_side / 2.0))
    }

    /// Centers of the corner arcs.
    fn corners(&self, radius: f64) -> Corners {
        let bounds = self.bounds();
        Corners {
            left: f64::from(bounds.left()) + radius,
            top: f64::from(bounds.top()) + radius,
            right: f64::from(bounds.right()) - radius,
            bottom: f64::from(bounds.bottom()) - radius,
        }
    }
}

struct Corners {
    left: f64,
    top: f64,
    right: f64,
    bottom: f64,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn creates_a_new_rounded_rectangle() {
        assert_eq!(RoundedRectangle::default().radius, 20.0);

        let rectangle = RoundedRectangle::new(5.0, 6.0, 1.0, 2.0, 40.0);
        assert_eq!(rectangle.x, 5.0);
        assert_eq!(rectangle.y, 6.0);
        assert_eq!(rectangle.width, 1.0);
        assert_eq!(rectangle.height, 2.0);
        assert_eq!(rectangle.radius, 40.0);
    }

    #[test]
    fn checks_if_point_is_within_rounded_rectangle() {
        let rectangle = RoundedRectangle::new(0.0, 0.0, 200.0, 200.0, 50.0);
        for (x, y) in [
            (50.0, 50.0),
            (5.0, 100.0),
            (100.0, 5.0),
            (195.0, 100.0),
            (100.0, 195.0),
            (20.0, 20.0),
            (180.0, 20.0),
            (180.0, 180.0),
            (20.0, 180.0),
        ] {
            assert!(rectangle.contains(x, y), "({x}, {y})");
        }
        for (x, y) in [(10.0, 10.0), (190.0, 10.0), (190.0, 190.0), (10.0, 190.0)] {
            assert!(!rectangle.contains(x, y), "({x}, {y})");
        }

        assert!(!RoundedRectangle::new(0.0, 0.0, 10.0, 0.0, 1.0).contains(0.0, 0.0));
        assert!(!RoundedRectangle::new(0.0, 0.0, 0.0, 10.0, 1.0).contains(0.0, 0.0));
        assert!(RoundedRectangle::new(0.0, 0.0, 10.0, 10.0, 1000.0).contains(5.0, 5.0));
    }

    #[test]
    fn stroke_contains_follows_alignment() {
        let rectangle = RoundedRectangle::new(0.0, 0.0, 100.0, 100.0, 10.0);
        for (position, alignment, expected) in [
            (-9.0, 0.0, true),
            (0.0, 0.0, true),
            (10.0, 0.0, false),
            (12.0, 0.0, false),
            (-9.0, 0.5, false),
            (0.0, 0.5, true),
            (10.0, 0.5, true),
            (12.0, 0.5, false),
            (-9.0, 1.0, false),
            (0.0, 1.0, false),
            (10.0, 1.0, true),
            (12.0, 1.0, true),
            (25.0, 1.0, false),
        ] {
            assert_eq!(
                rectangle.stroke_contains(position, position, 20.0, alignment),
                expected,
                "{position}, alignment {alignment}"
            );
        }
    }

    #[test]
    fn nan_radius_contains_nothing() {
        let rectangle = RoundedRectangle::new(5.5, -9.5, 7.5, 7.0, f32::NAN);
        assert!(!rectangle.contains(7.5, -7.5));
        assert!(!rectangle.stroke_contains(5.5, -6.0, 4.0, 0.5));
    }

    #[test]
    fn stroke_follows_every_corner_arc() {
        let rectangle = RoundedRectangle::new(0.0, 0.0, 100.0, 80.0, 20.0);
        for (offset, expected) in [(3.0, false), (6.0, true), (10.0, false)] {
            for (x, y) in [
                (offset, offset),
                (100.0 - offset, offset),
                (100.0 - offset, 80.0 - offset),
                (offset, 80.0 - offset),
            ] {
                assert_eq!(
                    rectangle.stroke_contains(x, y, 4.0, 0.5),
                    expected,
                    "({x}, {y})"
                );
            }
        }
    }

    #[test]
    fn stroke_clamps_the_radius_to_half_of_the_shortest_side() {
        for radius in [20.0, 50.0, 1000.0] {
            let pill = RoundedRectangle::new(0.0, 0.0, 100.0, 40.0, radius);
            for (x, y, expected) in [
                (30.0, 0.0, true),
                (70.0, 40.0, true),
                (0.0, 20.0, true),
                (100.0, 20.0, true),
                (20.0, 10.0, false),
                (50.0, 20.0, false),
            ] {
                assert_eq!(
                    pill.stroke_contains(x, y, 4.0, 0.5),
                    expected,
                    "({x}, {y}), radius {radius}"
                );
            }
        }
    }
}

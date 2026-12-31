// Ported from PixiJS v8.24.0 src/maths/shapes/Ellipse.ts (MIT, see THIRD_PARTY_NOTICES.md).

use super::Rectangle;

/// An ellipse given by its center and half axes.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Ellipse {
    pub x: f32,
    pub y: f32,
    pub half_width: f32,
    pub half_height: f32,
}

impl Ellipse {
    pub const fn new(x: f32, y: f32, half_width: f32, half_height: f32) -> Self {
        Self {
            x,
            y,
            half_width,
            half_height,
        }
    }

    /// Whether the point lies in the ellipse, including its edge.
    pub fn contains(&self, x: f32, y: f32) -> bool {
        if self.half_width <= 0.0 || self.half_height <= 0.0 {
            return false;
        }
        let x = (f64::from(x) - f64::from(self.x)) / f64::from(self.half_width);
        let y = (f64::from(y) - f64::from(self.y)) / f64::from(self.half_height);
        (x * x) + (y * y) <= 1.0
    }

    /// See [`ShapePrimitive::stroke_contains`](super::ShapePrimitive::stroke_contains).
    pub fn stroke_contains(&self, x: f32, y: f32, stroke_width: f32, alignment: f32) -> bool {
        if self.half_width <= 0.0 || self.half_height <= 0.0 {
            return false;
        }
        let half_width = f64::from(self.half_width);
        let half_height = f64::from(self.half_height);
        let stroke_width = f64::from(stroke_width);
        let outer_width = stroke_width * (1.0 - f64::from(alignment));
        let inner_width = stroke_width - outer_width;
        let inner_horizontal = half_width - inner_width;
        let inner_vertical = half_height - inner_width;

        let x = f64::from(x) - f64::from(self.x);
        let y = f64::from(y) - f64::from(self.y);
        let position_in = |horizontal: f64, vertical: f64| {
            ((x * x) / (horizontal * horizontal)) + ((y * y) / (vertical * vertical))
        };

        if position_in(half_width + outer_width, half_height + outer_width) > 1.0 {
            return false;
        }
        // Once the stroke reaches the center on either axis no unstroked interior is left. Squaring
        // a negative half axis below would bring it back as a smaller ellipse.
        if inner_horizontal <= 0.0 || inner_vertical <= 0.0 {
            return true;
        }
        position_in(inner_horizontal, inner_vertical) > 1.0
    }

    pub fn bounds(&self) -> Rectangle {
        Rectangle::new(
            self.x - self.half_width,
            self.y - self.half_height,
            self.half_width * 2.0,
            self.half_height * 2.0,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn creates_a_new_ellipse() {
        assert_eq!(Ellipse::default(), Ellipse::new(0.0, 0.0, 0.0, 0.0));

        let ellipse = Ellipse::new(10.0, 10.0, 5.0, 5.0);
        assert_eq!(ellipse.x, 10.0);
        assert_eq!(ellipse.y, 10.0);
        assert_eq!(ellipse.half_width, 5.0);
        assert_eq!(ellipse.half_height, 5.0);
    }

    #[test]
    fn checks_if_point_is_within_ellipse() {
        let ellipse = Ellipse::new(10.0, 10.0, 5.0, 5.0);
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
            assert!(ellipse.contains(x, y), "({x}, {y})");
        }
        for (x, y) in [(14.0, 14.0), (10.0, 16.0), (11.0, 15.0), (0.0, 0.0)] {
            assert!(!ellipse.contains(x, y), "({x}, {y})");
        }

        assert!(!Ellipse::new(10.0, 10.0, 0.0, 0.0).contains(10.0, 10.0));
    }

    #[track_caller]
    fn assert_stroke(ellipse: Ellipse, width: f32, alignment: f32, points: &[(f32, f32, bool)]) {
        for &(x, y, expected) in points {
            assert_eq!(
                ellipse.stroke_contains(x, y, width, alignment),
                expected,
                "({x}, {y}), width {width}, alignment {alignment}"
            );
        }
    }

    #[test]
    fn stroke_contains_outside() {
        assert_stroke(
            Ellipse::new(2.0, 2.0, 10.0, 10.0),
            3.0,
            0.0,
            &[
                (-11.0, 0.0, false),
                (-10.0, 0.0, true),
                (-9.0, 0.0, true),
                (-8.0, 0.0, true),
                (-7.0, 0.0, false),
                (11.0, 0.0, false),
                (12.0, 0.0, true),
                (13.0, 0.0, true),
                (14.0, 0.0, true),
                (15.0, 0.0, false),
            ],
        );
    }

    #[test]
    fn stroke_contains_center() {
        assert_stroke(
            Ellipse::new(2.0, 2.0, 10.0, 10.0),
            3.0,
            0.5,
            &[
                (-10.0, 0.0, false),
                (-9.0, 0.0, true),
                (-8.0, 0.0, true),
                (-7.0, 0.0, true),
                (-6.0, 0.0, false),
                (10.0, 0.0, false),
                (11.0, 0.0, true),
                (12.0, 0.0, true),
                (13.0, 0.0, true),
                (14.0, 0.0, false),
            ],
        );
    }

    #[test]
    fn stroke_contains_inside() {
        assert_stroke(
            Ellipse::new(2.0, 2.0, 10.0, 10.0),
            3.0,
            1.0,
            &[
                (-8.0, 0.0, false),
                (-7.0, 0.0, true),
                (-6.0, 0.0, true),
                (-5.0, 0.0, true),
                (-4.0, 0.0, false),
                (12.0, 0.0, false),
                (11.0, 0.0, true),
                (10.0, 0.0, true),
                (9.0, 0.0, true),
                (8.0, 0.0, false),
            ],
        );
    }

    #[test]
    fn strokes_the_whole_shape_when_the_stroke_reaches_past_the_center() {
        assert_stroke(
            Ellipse::new(2.0, 2.0, 10.0, 10.0),
            40.0,
            1.0,
            &[
                (2.0, 2.0, true),
                (8.0, 2.0, true),
                (2.0, 11.0, true),
                (12.0, 2.0, true),
                (13.0, 2.0, false),
                (2.0, -9.0, false),
            ],
        );
    }

    #[test]
    fn strokes_the_whole_shape_when_the_stroke_reaches_exactly_the_center() {
        assert_stroke(
            Ellipse::new(0.0, 0.0, 10.0, 10.0),
            20.0,
            0.5,
            &[
                (0.0, 0.0, true),
                (5.0, 0.0, true),
                (0.0, 5.0, true),
                (5.0, 5.0, true),
                (20.0, 0.0, true),
                (21.0, 0.0, false),
            ],
        );
    }

    #[test]
    fn strokes_the_whole_shape_when_only_the_shorter_axis_is_covered() {
        assert_stroke(
            Ellipse::new(0.0, 0.0, 50.0, 10.0),
            30.0,
            0.5,
            &[
                (0.0, 0.0, true),
                (20.0, 0.0, true),
                (64.0, 0.0, true),
                (66.0, 0.0, false),
            ],
        );
    }

    #[test]
    fn returns_framing_rectangle() {
        let bounds = Ellipse::new(10.0, 10.0, 5.0, 5.0).bounds();
        assert_eq!(bounds.left(), 5.0);
        assert_eq!(bounds.top(), 5.0);
        assert_eq!(bounds.right(), 15.0);
        assert_eq!(bounds.bottom(), 15.0);
    }
}

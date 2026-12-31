// Ported from PixiJS v8.24.0 src/maths/point/Point.ts (MIT, see THIRD_PARTY_NOTICES.md).

/// A location or vector in 2D space.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

impl Point {
    pub const ZERO: Self = Self::new(0.0, 0.0);

    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    /// Creates a point with both coordinates set to `value`.
    pub const fn splat(value: f32) -> Self {
        Self::new(value, value)
    }

    pub const fn set(&mut self, x: f32, y: f32) -> &mut Self {
        self.x = x;
        self.y = y;
        self
    }
}

impl From<[f32; 2]> for Point {
    fn from([x, y]: [f32; 2]) -> Self {
        Self::new(x, y)
    }
}

impl From<(f32, f32)> for Point {
    fn from((x, y): (f32, f32)) -> Self {
        Self::new(x, y)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn creates_a_new_point() {
        let point = Point::default();
        assert_eq!(point.x, 0.0);
        assert_eq!(point.y, 0.0);
    }

    #[test]
    fn copies_a_point() {
        let p1 = Point::new(10.0, 20.0);
        assert_eq!(p1.x, 10.0);
        assert_eq!(p1.y, 20.0);

        let mut p2 = p1;
        assert_eq!(p1, p2);

        p2.x = 1.0;
        assert_eq!(p1.x, 10.0);
        assert_ne!(p1, p2);
    }

    #[test]
    fn sets_a_new_value() {
        let mut p1 = Point::splat(1.0);
        assert_eq!(p1, Point::new(1.0, 1.0));

        p1.set(1.0, 0.0);
        assert_eq!(p1, Point::new(1.0, 0.0));
    }
}

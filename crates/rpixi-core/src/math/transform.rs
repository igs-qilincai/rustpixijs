// Ported from PixiJS v8.24.0 src/utils/misc/Transform.ts (MIT, see THIRD_PARTY_NOTICES.md).

use super::{Matrix, Point};

/// The components a [`Matrix`] is built from and decomposed into. Angles are in radians.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Transform {
    pub position: Point,
    pub scale: Point,
    pub pivot: Point,
    pub skew: Point,
    pub rotation: f32,
}

impl Default for Transform {
    fn default() -> Self {
        Self {
            position: Point::ZERO,
            scale: Point::splat(1.0),
            pivot: Point::ZERO,
            skew: Point::ZERO,
            rotation: 0.0,
        }
    }
}

impl Transform {
    pub fn matrix(&self) -> Matrix {
        let mut matrix = Matrix::IDENTITY;
        matrix.set_transform(
            self.position,
            self.pivot,
            self.scale,
            self.rotation,
            self.skew,
        );
        matrix
    }

    /// Sets every component except `pivot`, which is kept and compensated for in `position`.
    pub fn set_from_matrix(&mut self, matrix: &Matrix) {
        matrix.decompose(self);
    }
}

#[cfg(test)]
mod tests {
    use std::f32::consts::PI;

    use super::*;

    // Upstream passes 1e-3 to `toBeCloseTo` as a digit count, which accepts errors up to 0.5. The
    // evident intent is an epsilon.
    #[track_caller]
    fn assert_close(actual: f32, expected: f32) {
        assert!((actual - expected).abs() < 1e-3, "{actual} != {expected}");
    }

    #[test]
    fn decomposes_negative_scale_into_rotation() {
        let transform = Transform {
            position: Point::new(20.0, 10.0),
            scale: Point::new(-2.0, -3.0),
            rotation: PI / 6.0,
            ..Transform::default()
        };
        let mut other = Transform::default();
        other.set_from_matrix(&transform.matrix());

        assert_close(other.position.x, 20.0);
        assert_close(other.position.y, 10.0);
        assert_close(other.scale.x, 2.0);
        assert_close(other.scale.y, 3.0);
        assert_eq!(other.skew, Point::ZERO);
        assert_close(other.rotation, -5.0 * PI / 6.0);
    }

    #[test]
    fn decomposes_mirror_into_rotation_and_negative_scale() {
        let transform = Transform {
            position: Point::new(20.0, 10.0),
            scale: Point::new(2.0, -3.0),
            rotation: PI / 6.0,
            ..Transform::default()
        };
        let mut other = Transform::default();
        other.set_from_matrix(&transform.matrix());

        assert_close(other.position.x, 20.0);
        assert_close(other.position.y, 10.0);
        assert_close(other.scale.x, -2.0);
        assert_close(other.scale.y, 3.0);
        assert_eq!(other.skew, Point::ZERO);
        assert_close(other.rotation, -5.0 * PI / 6.0);
    }

    #[test]
    fn applies_skew_before_scale() {
        let transform = Transform {
            position: Point::new(387.8, 313.95),
            scale: Point::new(0.572, 4.101),
            skew: Point::new(-0.873, 0.175),
            ..Transform::default()
        };
        let matrix = transform.matrix();
        assert_close(matrix.a, 0.563);
        assert_close(matrix.b, 0.100);
        assert_close(matrix.c, -3.1422);
        assert_close(matrix.d, 2.635);
        assert_close(matrix.tx, 387.8);
        assert_close(matrix.ty, 313.95);

        let mut other = Transform::default();
        other.set_from_matrix(&matrix);
        assert_close(other.position.x, 387.8);
        assert_close(other.position.y, 313.95);
        assert_close(other.scale.x, 0.572);
        assert_close(other.scale.y, 4.101);
        assert_close(other.skew.x, -0.873);
        assert_close(other.skew.y, 0.175);
        assert_eq!(other.rotation, 0.0);
    }
}

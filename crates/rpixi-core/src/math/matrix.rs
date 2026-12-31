// Ported from PixiJS v8.24.0 src/maths/matrix/Matrix.ts (MIT, see THIRD_PARTY_NOTICES.md).

use std::f64::consts::{PI, TAU};

use super::{Point, Transform};

/// A 2D affine transform.
///
/// ```text
/// | a | c | tx |
/// | b | d | ty |
/// | 0 | 0 | 1  |
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Matrix {
    pub a: f32,
    pub b: f32,
    pub c: f32,
    pub d: f32,
    pub tx: f32,
    pub ty: f32,
}

impl Default for Matrix {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl Matrix {
    pub const IDENTITY: Self = Self::new(1.0, 0.0, 0.0, 1.0, 0.0, 0.0);

    pub const fn new(a: f32, b: f32, c: f32, d: f32, tx: f32, ty: f32) -> Self {
        Self { a, b, c, d, tx, ty }
    }

    /// Creates a matrix from `[a, b, tx, c, d, ty]`.
    ///
    /// This is not the inverse of [`Matrix::to_array`], which puts `c` before `b`.
    pub const fn from_array([a, b, tx, c, d, ty]: [f32; 6]) -> Self {
        Self::new(a, b, c, d, tx, ty)
    }

    /// Returns the 3x3 matrix in row-major order, or in column-major order if `transpose` is set.
    pub const fn to_array(&self, transpose: bool) -> [f32; 9] {
        let Self { a, b, c, d, tx, ty } = *self;
        if transpose {
            [a, b, 0.0, c, d, 0.0, tx, ty, 1.0]
        } else {
            [a, c, tx, b, d, ty, 0.0, 0.0, 1.0]
        }
    }

    pub const fn set(&mut self, a: f32, b: f32, c: f32, d: f32, tx: f32, ty: f32) -> &mut Self {
        *self = Self::new(a, b, c, d, tx, ty);
        self
    }

    /// Transforms a point from local to parent space.
    pub fn apply(&self, point: Point) -> Point {
        let Point { x, y } = point;
        Point::new(
            (self.a * x) + (self.c * y) + self.tx,
            (self.b * x) + (self.d * y) + self.ty,
        )
    }

    /// Transforms a point from parent to local space. The result is not finite if the matrix is
    /// not invertible.
    pub fn apply_inverse(&self, point: Point) -> Point {
        let [a, b, c, d, tx, ty] = self.widened();
        let id = 1.0 / ((a * d) + (c * -b));
        let x = f64::from(point.x);
        let y = f64::from(point.y);
        Point::new(
            ((d * id * x) + (-c * id * y) + (((ty * c) - (tx * d)) * id)) as f32,
            ((a * id * y) + (-b * id * x) + (((-ty * a) + (tx * b)) * id)) as f32,
        )
    }

    /// Translates in parent space.
    pub fn translate(&mut self, x: f32, y: f32) -> &mut Self {
        self.tx += x;
        self.ty += y;
        self
    }

    /// Scales in parent space, so the translation is scaled as well.
    pub fn scale(&mut self, x: f32, y: f32) -> &mut Self {
        self.a *= x;
        self.d *= y;
        self.c *= x;
        self.b *= y;
        self.tx *= x;
        self.ty *= y;
        self
    }

    /// Rotates in parent space by `angle` radians, so the translation is rotated as well.
    pub fn rotate(&mut self, angle: f32) -> &mut Self {
        let (sin, cos) = f64::from(angle).sin_cos();
        let [a, b, c, d, tx, ty] = self.widened();
        self.a = ((a * cos) - (b * sin)) as f32;
        self.b = ((a * sin) + (b * cos)) as f32;
        self.c = ((c * cos) - (d * sin)) as f32;
        self.d = ((c * sin) + (d * cos)) as f32;
        self.tx = ((tx * cos) - (ty * sin)) as f32;
        self.ty = ((tx * sin) + (ty * cos)) as f32;
        self
    }

    /// Sets `self` to `self * matrix`: `matrix` is applied first.
    pub fn append(&mut self, matrix: &Self) -> &mut Self {
        *self = Self::product(self, matrix);
        self
    }

    /// Sets `self` to `b * a`: `a` is applied first, then `b`.
    pub fn append_from(&mut self, a: &Self, b: &Self) -> &mut Self {
        *self = Self::product(b, a);
        self
    }

    /// Sets `self` to `matrix * self`: `matrix` is applied last.
    pub fn prepend(&mut self, matrix: &Self) -> &mut Self {
        *self = Self::product(matrix, self);
        self
    }

    fn product(outer: &Self, inner: &Self) -> Self {
        Self {
            a: (inner.a * outer.a) + (inner.b * outer.c),
            b: (inner.a * outer.b) + (inner.b * outer.d),
            c: (inner.c * outer.a) + (inner.d * outer.c),
            d: (inner.c * outer.b) + (inner.d * outer.d),
            tx: (inner.tx * outer.a) + (inner.ty * outer.c) + outer.tx,
            ty: (inner.tx * outer.b) + (inner.ty * outer.d) + outer.ty,
        }
    }

    /// Builds the matrix from transform components. Angles are in radians.
    pub fn set_transform(
        &mut self,
        position: Point,
        pivot: Point,
        scale: Point,
        rotation: f32,
        skew: Point,
    ) -> &mut Self {
        let rotation = f64::from(rotation);
        let scale_x = f64::from(scale.x);
        let scale_y = f64::from(scale.y);
        let pivot_x = f64::from(pivot.x);
        let pivot_y = f64::from(pivot.y);
        let (sin_y, cos_y) = (rotation + f64::from(skew.y)).sin_cos();
        let (sin_x, cos_x) = (rotation - f64::from(skew.x)).sin_cos();

        let a = cos_y * scale_x;
        let b = sin_y * scale_x;
        let c = -sin_x * scale_y;
        let d = cos_x * scale_y;
        let tx = f64::from(position.x) - ((pivot_x * a) + (pivot_y * c));
        let ty = f64::from(position.y) - ((pivot_x * b) + (pivot_y * d));
        *self = Self::narrowed([a, b, c, d, tx, ty]);
        self
    }

    /// Splits the matrix into `transform`, reading its `pivot` and overwriting everything else.
    ///
    /// The result has either a rotation or a skew, never both.
    pub fn decompose(&self, transform: &mut Transform) {
        const EPSILON: f64 = 0.00001;

        let [a, b, c, d, tx, ty] = self.widened();
        let pivot_x = f64::from(transform.pivot.x);
        let pivot_y = f64::from(transform.pivot.y);

        let skew_x = -(-c).atan2(d);
        let skew_y = b.atan2(a);
        let delta = (skew_x + skew_y).abs();
        let mut scale_x = ((a * a) + (b * b)).sqrt();

        if delta < EPSILON || (TAU - delta).abs() < EPSILON {
            transform.rotation = skew_y as f32;
            transform.skew = Point::ZERO;
        } else if (PI - delta).abs() < EPSILON {
            // The basis vectors are orthogonal but mirrored: use a rotation and a negative scale.
            transform.rotation = (skew_y - PI) as f32;
            transform.skew = Point::ZERO;
            scale_x = -scale_x;
        } else {
            transform.rotation = 0.0;
            transform.skew = Point::new(skew_x as f32, skew_y as f32);
        }

        transform.scale = Point::new(scale_x as f32, ((c * c) + (d * d)).sqrt() as f32);
        transform.position = Point::new(
            (tx + ((pivot_x * a) + (pivot_y * c))) as f32,
            (ty + ((pivot_x * b) + (pivot_y * d))) as f32,
        );
    }

    /// Inverts the matrix. The result is not finite if the matrix is not invertible.
    pub fn invert(&mut self) -> &mut Self {
        let [a, b, c, d, tx, ty] = self.widened();
        let n = (a * d) - (b * c);
        *self = Self::narrowed([
            d / n,
            -b / n,
            -c / n,
            a / n,
            ((c * ty) - (d * tx)) / n,
            -((a * ty) - (b * tx)) / n,
        ]);
        self
    }

    pub fn is_identity(&self) -> bool {
        *self == Self::IDENTITY
    }

    /// Resets to the identity matrix.
    pub const fn identity(&mut self) -> &mut Self {
        *self = Self::IDENTITY;
        self
    }

    fn widened(&self) -> [f64; 6] {
        [self.a, self.b, self.c, self.d, self.tx, self.ty].map(f64::from)
    }

    fn narrowed(values: [f64; 6]) -> Self {
        let [a, b, c, d, tx, ty] = values.map(|value| value as f32);
        Self::new(a, b, c, d, tx, ty)
    }
}

#[cfg(test)]
mod tests {
    use std::f32::consts::PI;

    use super::*;

    #[track_caller]
    fn assert_close(actual: f32, expected: f32, tolerance: f32) {
        assert!(
            (actual - expected).abs() < tolerance,
            "{actual} != {expected}"
        );
    }

    #[track_caller]
    fn assert_matrix_close(actual: &Matrix, expected: &Matrix, tolerance: f32) {
        let actual = actual.to_array(false);
        let expected = expected.to_array(false);
        for (actual, expected) in actual.into_iter().zip(expected) {
            assert_close(actual, expected, tolerance);
        }
    }

    #[test]
    fn creates_a_new_matrix() {
        let matrix = Matrix::default();
        assert_eq!(matrix, Matrix::new(1.0, 0.0, 0.0, 1.0, 0.0, 0.0));

        let matrix = Matrix::from_array([0.0, 1.0, 2.0, 3.0, 4.0, 5.0]);
        assert_eq!(matrix.a, 0.0);
        assert_eq!(matrix.b, 1.0);
        assert_eq!(matrix.c, 3.0);
        assert_eq!(matrix.d, 4.0);
        assert_eq!(matrix.tx, 2.0);
        assert_eq!(matrix.ty, 5.0);

        assert_eq!(
            matrix.to_array(true),
            [0.0, 1.0, 0.0, 3.0, 4.0, 0.0, 2.0, 5.0, 1.0]
        );
        assert_eq!(
            matrix.to_array(false),
            [0.0, 3.0, 2.0, 1.0, 4.0, 5.0, 0.0, 0.0, 1.0]
        );
    }

    #[test]
    fn applies_different_transforms() {
        let mut matrix = Matrix::default();
        matrix.translate(10.0, 20.0).translate(1.0, 2.0);
        assert_eq!(matrix.tx, 11.0);
        assert_eq!(matrix.ty, 22.0);

        matrix.scale(2.0, 4.0);
        assert_eq!(matrix, Matrix::new(2.0, 0.0, 0.0, 4.0, 22.0, 88.0));

        let copy = matrix;
        matrix.set_transform(
            Point::new(14.0, 15.0),
            Point::ZERO,
            Point::new(4.0, 2.0),
            0.0,
            Point::ZERO,
        );
        assert_eq!(matrix, Matrix::new(4.0, 0.0, 0.0, 2.0, 14.0, 15.0));
        assert_eq!(copy, Matrix::new(2.0, 0.0, 0.0, 4.0, 22.0, 88.0));
    }

    #[test]
    fn allows_rotation() {
        let mut matrix = Matrix::default();
        matrix.rotate(PI);
        let sin = f64::from(PI).sin() as f32;
        assert_eq!(matrix.a, -1.0);
        assert_eq!(matrix.b, sin);
        assert_eq!(matrix.c, -sin);
        assert_eq!(matrix.d, -1.0);
    }

    #[test]
    fn appends_a_matrix() {
        let mut m1 = Matrix::default();
        let m2 = Matrix::new(1.0, 0.0, 0.0, 1.0, 100.0, 200.0);
        m1.append(&m2);
        assert_eq!(m1.tx, m2.tx);
        assert_eq!(m1.ty, m2.ty);
    }

    #[test]
    fn prepends_a_matrix() {
        let mut m1 = Matrix::default();
        let m2 = Matrix::new(2.0, 3.0, 4.0, 5.0, 100.0, 200.0);
        m1.prepend(&m2);
        assert_eq!(m1, m2);

        let mut m3 = Matrix::default();
        let m4 = Matrix::default();
        m3.prepend(&m4);
        assert_eq!(m3, m4);
    }

    #[test]
    fn append_prepend_and_append_from_agree_on_order() {
        let outer = Matrix::new(2.0, 1.0, -1.0, 3.0, 10.0, 20.0);
        let inner = Matrix::new(0.5, 2.0, 4.0, -1.0, 5.0, 6.0);
        let point = Point::new(3.0, 7.0);
        let expected = outer.apply(inner.apply(point));

        let mut appended = outer;
        appended.append(&inner);
        let mut prepended = inner;
        prepended.prepend(&outer);
        let mut from = Matrix::default();
        from.append_from(&inner, &outer);

        assert_eq!(appended, prepended);
        assert_eq!(appended, from);
        assert_eq!(appended.apply(point), expected);
    }

    #[test]
    fn inverse_undoes_the_transform() {
        let matrix = Matrix::new(2.0, 1.0, -1.0, 3.0, 10.0, 20.0);
        let point = Point::new(3.0, 7.0);
        let transformed = matrix.apply(point);

        let back = matrix.apply_inverse(transformed);
        assert_close(back.x, point.x, 1e-5);
        assert_close(back.y, point.y, 1e-5);

        let mut inverse = matrix;
        inverse.invert();
        let back = inverse.apply(transformed);
        assert_close(back.x, point.x, 1e-5);
        assert_close(back.y, point.y, 1e-5);
    }

    #[test]
    fn singular_matrix_inverts_to_non_finite_values() {
        let singular = Matrix::new(0.0, 0.0, 0.0, 0.0, 5.0, 5.0);
        let mut inverse = singular;
        inverse.invert();
        assert!(!inverse.a.is_finite());
        assert!(!singular.apply_inverse(Point::new(1.0, 1.0)).x.is_finite());
    }

    #[test]
    fn compares_every_field() {
        let matrix = Matrix::new(1.0, 2.0, 3.0, 4.0, 5.0, 6.0);
        assert_eq!(matrix, Matrix::new(1.0, 2.0, 3.0, 4.0, 5.0, 6.0));
        for other in [
            Matrix::new(0.0, 2.0, 3.0, 4.0, 5.0, 6.0),
            Matrix::new(1.0, 0.0, 3.0, 4.0, 5.0, 6.0),
            Matrix::new(1.0, 2.0, 0.0, 4.0, 5.0, 6.0),
            Matrix::new(1.0, 2.0, 3.0, 0.0, 5.0, 6.0),
            Matrix::new(1.0, 2.0, 3.0, 4.0, 0.0, 6.0),
            Matrix::new(1.0, 2.0, 3.0, 4.0, 5.0, 0.0),
        ] {
            assert_ne!(matrix, other);
        }
    }

    #[test]
    fn identity_resets_the_matrix() {
        let mut matrix = Matrix::default();
        matrix.set(2.0, 3.0, 4.0, 5.0, 100.0, 200.0);
        assert_eq!(matrix, Matrix::new(2.0, 3.0, 4.0, 5.0, 100.0, 200.0));
        assert!(!matrix.is_identity());

        matrix.identity();
        assert_eq!(matrix, Matrix::new(1.0, 0.0, 0.0, 1.0, 0.0, 0.0));
        assert!(matrix.is_identity());
    }

    #[test]
    fn has_the_same_transform_after_decompose() {
        // Upstream uses `Math.random`; a fixed sequence keeps failures reproducible.
        let mut state = 0x2545_f491_u32;
        let mut random = || {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            state as f32 / u32::MAX as f32
        };

        for _ in 0..50 {
            let initial = Transform {
                position: Point::new(random() * 1000.0 - 2000.0, random() * 1000.0 - 2000.0),
                scale: Point::new(random() * 5.0 - 10.0, random() * 5.0 - 10.0),
                rotation: (random() - 2.0) * PI,
                skew: Point::new((random() - 2.0) * PI, (random() - 2.0) * PI),
                ..Transform::default()
            };
            let matrix = initial.matrix();
            let mut decomposed = Transform::default();
            matrix.decompose(&mut decomposed);
            assert_matrix_close(&decomposed.matrix(), &matrix, 1e-4);
        }
    }

    #[test]
    fn decomposes_corner_case() {
        let matrix = Matrix::new(-0.00001, -1.0, 1.0, 0.0, 0.0, 0.0);
        let mut transform = Transform::default();
        matrix.decompose(&mut transform);
        assert_matrix_close(&transform.matrix(), &matrix, 1e-3);
    }

    #[test]
    fn decomposes_a_mirrored_rotation_into_rotation_and_negative_scale() {
        for (x, y) in [(-1.0, 1.0), (1.0, -1.0)] {
            let mut matrix = Matrix::default();
            matrix.rotate(PI / 6.0).scale(x, y);
            let mut transform = Transform::default();
            matrix.decompose(&mut transform);

            assert_ne!(transform.rotation, 0.0);
            assert_eq!(transform.skew, Point::ZERO);
            assert_close(transform.scale.x, -1.0, 5e-4);
            assert_close(transform.scale.y, 1.0, 5e-4);
            assert_matrix_close(&transform.matrix(), &matrix, 5e-4);
        }
    }

    #[test]
    fn decompose_keeps_the_pivot() {
        for (matrix, pivot) in [
            (
                Matrix::new(0.01, 0.04, 0.04, 0.1, 2.0, 2.0),
                Point::new(40.0, 40.0),
            ),
            (
                Matrix::new(0.5, 1.0, -2.0, 0.25, 3.0, 4.0),
                Point::new(40.0, 30.0),
            ),
        ] {
            let mut transform = Transform {
                pivot,
                ..Transform::default()
            };
            matrix.decompose(&mut transform);
            assert_eq!(transform.pivot, pivot);
            assert_matrix_close(&transform.matrix(), &matrix, 1e-3);
        }
    }
}

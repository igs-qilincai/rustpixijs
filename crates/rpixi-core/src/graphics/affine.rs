//! Matrices in the precision that building geometry needs.

use crate::math::Matrix;

pub(crate) type Vertex = [f64; 2];

/// A [`Matrix`] with `f64` components.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Affine {
    pub a: f64,
    pub b: f64,
    pub c: f64,
    pub d: f64,
    pub tx: f64,
    pub ty: f64,
}

impl From<&Matrix> for Affine {
    fn from(matrix: &Matrix) -> Self {
        let Matrix { a, b, c, d, tx, ty } = *matrix;
        let [a, b, c, d, tx, ty] = [a, b, c, d, tx, ty].map(f64::from);
        Self::new(a, b, c, d, tx, ty)
    }
}

impl From<&Affine> for Matrix {
    fn from(matrix: &Affine) -> Self {
        let Affine { a, b, c, d, tx, ty } = *matrix;
        let [a, b, c, d, tx, ty] = [a, b, c, d, tx, ty].map(|value| value as f32);
        Self::new(a, b, c, d, tx, ty)
    }
}

impl Affine {
    pub const IDENTITY: Self = Self::new(1.0, 0.0, 0.0, 1.0, 0.0, 0.0);

    pub const fn new(a: f64, b: f64, c: f64, d: f64, tx: f64, ty: f64) -> Self {
        Self { a, b, c, d, tx, ty }
    }

    pub const fn scaling(x: f64, y: f64) -> Self {
        Self::new(x, 0.0, 0.0, y, 0.0, 0.0)
    }

    pub const fn translation(x: f64, y: f64) -> Self {
        Self::new(1.0, 0.0, 0.0, 1.0, x, y)
    }

    pub fn rotation(angle: f64) -> Self {
        let (sin, cos) = angle.sin_cos();
        Self::new(cos, sin, -sin, cos, 0.0, 0.0)
    }

    pub fn apply(&self, [x, y]: Vertex) -> Vertex {
        [
            (self.a * x) + (self.c * y) + self.tx,
            (self.b * x) + (self.d * y) + self.ty,
        ]
    }

    /// Applies `self` first, then `next`.
    #[must_use]
    pub fn then(&self, next: &Self) -> Self {
        let [tx, ty] = next.apply([self.tx, self.ty]);
        Self {
            a: (self.a * next.a) + (self.b * next.c),
            b: (self.a * next.b) + (self.b * next.d),
            c: (self.c * next.a) + (self.d * next.c),
            d: (self.c * next.b) + (self.d * next.d),
            tx,
            ty,
        }
    }

    pub fn determinant(&self) -> f64 {
        (self.a * self.d) - (self.b * self.c)
    }

    /// Not finite if the matrix cannot be inverted.
    #[must_use]
    pub fn inverse(&self) -> Self {
        let Self { a, b, c, d, tx, ty } = *self;
        let n = self.determinant();
        Self {
            a: d / n,
            b: -b / n,
            c: -c / n,
            d: a / n,
            tx: ((c * ty) - (d * tx)) / n,
            ty: ((b * tx) - (a * ty)) / n,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test as test;

    const FIRST: Affine = Affine::new(2.0, 3.0, 5.0, 7.0, 11.0, 13.0);
    const SECOND: Affine = Affine::new(-1.0, 4.0, 6.0, -8.0, 9.0, 10.0);

    #[test]
    fn matrices_are_applied_one_after_the_other() {
        let both = FIRST.then(&SECOND);
        assert_eq!(both, Affine::new(16.0, -16.0, 37.0, -36.0, 76.0, -50.0));
        let point = [3.0, -2.0];
        assert_eq!(both.apply(point), SECOND.apply(FIRST.apply(point)));
    }

    #[test]
    fn the_inverse_leads_back() {
        for matrix in [FIRST, SECOND] {
            // Without rounding, as the determinants are -1 and -16
            assert_eq!(matrix.then(&matrix.inverse()), Affine::IDENTITY);
            assert_eq!(matrix.inverse().then(&matrix), Affine::IDENTITY);
        }
    }
}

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

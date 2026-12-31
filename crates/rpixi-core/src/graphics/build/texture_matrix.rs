// Ported from PixiJS v8.24.0 src/scene/graphics/shared/utils/generateTextureFillMatrix.ts (MIT, see
// THIRD_PARTY_NOTICES.md).

use super::padded;
use crate::graphics::affine::Affine;
use crate::interface::{TextureLayout, TextureSpace};
use crate::math::{Matrix, Point};
use crate::shapes::Rectangle;

/// How a texture is laid over shapes.
pub(super) struct TextureFill {
    /// From the coordinates of the texture to those of the space, inverted.
    inverse: Affine,
    space: TextureSpace,
    /// Local bounds grow by this on every side.
    padding: f64,
    /// From pixels to texture coordinates.
    to_uvs: Affine,
}

impl TextureFill {
    pub fn new(matrix: Option<Affine>, space: TextureSpace, padding: f64, size: Point) -> Self {
        Self {
            inverse: matrix.map_or(Affine::IDENTITY, |matrix| matrix.inverse()),
            space,
            padding,
            to_uvs: Affine::scaling(1.0 / f64::from(size.x), 1.0 / f64::from(size.y)),
        }
    }

    pub fn from_layout(
        matrix: Option<Affine>,
        space: TextureSpace,
        padding: f64,
        layout: Option<TextureLayout>,
        size: Option<Point>,
        is_rotated: bool,
    ) -> Self {
        let mut fill = Self::new(matrix, space, padding, size.unwrap_or(Point::splat(1.0)));
        if let Some(TextureLayout {
            uvs, frame, orig, ..
        }) = layout
        {
            let [uv0, uv1, _, uv3] = uvs.map(|uv| uv.map(f64::from));
            fill.to_uvs = if is_rotated {
                Affine::scaling(1.0 / f64::from(orig.width), 1.0 / f64::from(orig.height)).then(
                    &Affine::new(
                        uv1[0] - uv0[0],
                        uv1[1] - uv0[1],
                        uv3[0] - uv0[0],
                        uv3[1] - uv0[1],
                        uv0[0],
                        uv0[1],
                    ),
                )
            } else {
                Affine::translation(f64::from(frame.x), f64::from(frame.y)).then(&fill.to_uvs)
            };
        }
        fill
    }
}

/// The matrix from positions to texture coordinates.
///
/// In local space, the whole source covers the bounds of the shape, even if the texture is only a part of it.
pub(super) fn texture_matrix(
    fill: &TextureFill,
    bounds: &Rectangle,
    transform: Option<&Matrix>,
) -> Affine {
    let matrix = match fill.space {
        TextureSpace::Local => {
            let [x, y, width, height] = padded(bounds, fill.padding);
            Affine::translation(-x, -y)
                .then(&Affine::scaling(1.0 / width, 1.0 / height))
                .then(&fill.inverse)
        }
        TextureSpace::Global => fill.inverse.then(&fill.to_uvs),
    };
    match transform {
        Some(transform) => Affine::from(transform).inverse().then(&matrix),
        None => matrix,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test as test;

    fn new(fill: &TextureFill, transform: Option<&Matrix>) -> Matrix {
        let bounds = Rectangle::new(10.0, 20.0, 100.0, 50.0);
        (&texture_matrix(fill, &bounds, transform)).into()
    }

    // From src/scene/graphics/__tests__/Graphics.test.ts
    #[test]
    fn the_matrix_of_a_texture_is_inverted() {
        let matrix = Some(Affine::scaling(2.0, 3.0));
        let fill = TextureFill::new(matrix, TextureSpace::Global, 0.0, Point::splat(1.0));
        let matrix = new(&fill, None);
        assert_eq!([matrix.a, matrix.d], [1.0 / 2.0, 1.0 / 3.0]);
    }

    #[test]
    fn local_textures_cover_the_bounds_with_the_stroke() {
        let fill = TextureFill::new(None, TextureSpace::Local, 5.0, Point::splat(1.0));
        let matrix = new(&fill, None);
        for (corner, expected) in [([5.0, 15.0], 0.0), ([115.0, 75.0], 1.0)] {
            let uv = matrix.apply(corner.into());
            assert!((uv.x - expected).abs() < 1.0e-6 && (uv.y - expected).abs() < 1.0e-6);
        }
    }

    #[test]
    fn textures_follow_the_transform_of_the_shape() {
        let fill = TextureFill::new(None, TextureSpace::Global, 0.0, Point::new(10.0, 20.0));
        let moved = Matrix::new(2.0, 0.0, 0.0, 2.0, 100.0, 0.0);
        let matrix = new(&fill, Some(&moved));
        assert_eq!(matrix.apply(Point::new(120.0, 40.0)), Point::splat(1.0));
    }
}

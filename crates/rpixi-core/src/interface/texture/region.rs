//! Ranges of texels as rectangles.

use super::TextureRegion;

/// Splits the texels `start..end`, counted row by row and layer by layer, into regions for
/// [`TextureLibrary::write`](super::TextureLibrary::write). Texels that do not exist are left out.
///
/// Ported from PixiJS v8.24.0 src/rendering/renderers/shared/texture/utils/getTexelRangeBoxes.ts (MIT, see
/// THIRD_PARTY_NOTICES.md). The boxes there can have several layers.
pub fn texel_range_regions(
    start: u64,
    end: u64,
    width: u32,
    height: u32,
    layers: u32,
) -> impl Iterator<Item = TextureRegion> {
    let (row, rows) = (u64::from(width), u64::from(height));
    let end = end.min(row.saturating_mul(rows).saturating_mul(layers.into()));
    let mut next = start;
    std::iter::from_fn(move || {
        if next >= end {
            return None;
        }
        let remaining = end - next;
        let (x, y) = (next % row, next / row % rows);
        let (columns, lines) = if x > 0 || remaining < row {
            ((row - x).min(remaining), 1)
        } else {
            (row, (rows - y).min(remaining / row))
        };
        let region = TextureRegion {
            mip_level: 0,
            layer: (next / (row * rows)) as u32,
            x: x as u32,
            y: y as u32,
            width: columns as u32,
            height: lines as u32,
        };
        next += columns * lines;
        Some(region)
    })
}

/// Ported from PixiJS v8.24.0 src/rendering/renderers/shared/texture/utils/__tests__/getTexelRangeBoxes.test.ts.
#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test as test;

    const ALL: u64 = u64::MAX;

    /// x, y, layer, width and height.
    #[track_caller]
    fn check(range: [u64; 2], size: [u32; 3], expected: &[[u32; 5]]) {
        let [width, height, layers] = size;
        let regions = texel_range_regions(range[0], range[1], width, height, layers);
        let regions: Vec<_> = regions
            .map(|region| {
                let TextureRegion {
                    layer,
                    x,
                    y,
                    width,
                    height,
                    ..
                } = region;
                [x, y, layer, width, height]
            })
            .collect();
        assert_eq!(regions, expected);
    }

    #[test]
    fn one_layer() {
        let size = [8, 4, 1];
        check([0, ALL], size, &[[0, 0, 0, 8, 4]]);
        check([0, 32], size, &[[0, 0, 0, 8, 4]]);
        check([13, 14], size, &[[5, 1, 0, 1, 1]]);
        check([9, 15], size, &[[1, 1, 0, 6, 1]]);
        check([10, 16], size, &[[2, 1, 0, 6, 1]]);
        check([8, 24], size, &[[0, 1, 0, 8, 2]]);
        check(
            [5, 29],
            size,
            &[[5, 0, 0, 3, 1], [0, 1, 0, 8, 2], [0, 3, 0, 5, 1]],
        );
        check([6, 10], size, &[[6, 0, 0, 2, 1], [0, 1, 0, 2, 1]]);
        check([8, 20], size, &[[0, 1, 0, 8, 1], [0, 2, 0, 4, 1]]);
        check([5, 24], size, &[[5, 0, 0, 3, 1], [0, 1, 0, 8, 2]]);
    }

    #[test]
    fn ranges_end_with_the_texture() {
        let size = [8, 4, 1];
        check([0, 3], size, &[[0, 0, 0, 3, 1]]);
        check([30, 100], size, &[[6, 3, 0, 2, 1]]);
        check([60, 100], [4, 2, 8], &[[0, 1, 7, 4, 1]]);
        for [start, end] in [[10, 10], [12, 4], [40, 50]] {
            check([start, end], size, &[]);
        }
        check([0, ALL], [0, 4, 1], &[]);
        check([0, ALL], [4, 0, 1], &[]);
    }

    #[test]
    fn several_layers() {
        let size = [4, 2, 3];
        let all = [[0, 0, 0, 4, 2], [0, 0, 1, 4, 2], [0, 0, 2, 4, 2]];
        check([0, ALL], size, &all);
        check([8, 16], size, &[[0, 0, 1, 4, 2]]);
        check([9, 15], size, &[[1, 0, 1, 3, 1], [0, 1, 1, 3, 1]]);
        check(
            [3, 30],
            [4, 2, 4],
            &[
                [3, 0, 0, 1, 1],
                [0, 1, 0, 4, 1],
                [0, 0, 1, 4, 2],
                [0, 0, 2, 4, 2],
                [0, 0, 3, 4, 1],
                [0, 1, 3, 2, 1],
            ],
        );
    }
}

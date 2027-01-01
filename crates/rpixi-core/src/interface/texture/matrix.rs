// Ported from PixiJS v8.24.0 src/rendering/renderers/shared/texture/TextureMatrix.ts
// (MIT, see THIRD_PARTY_NOTICES.md).

use super::{Texture, TextureLayout, TextureLibrary};
use crate::math::{GroupD8, Matrix};

/// Maps normalized coordinates of an untrimmed texture to its source, including atlas rotation.
///
/// This is a snapshot. Take another after a change to the frame, source size, resolution or
/// clamp settings. It holds no texture or device resources.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextureMatrix {
    pub map_coord: Matrix,
    /// How far to inset all four edges, in source pixels. A negative margin expands the frame.
    pub clamp_margin: f32,
    /// How far to shift the clamp region along both axes, in source pixels.
    pub clamp_offset: f32,
    /// Left, top, right and bottom in normalized source coordinates.
    pub u_clamp_frame: [f32; 4],
    /// Offset normalized separately by the source pixel width and height.
    pub u_clamp_offset: [f32; 2],
    /// The frame has the size of the source and no rotation.
    pub is_simple: bool,
}

impl TextureMatrix {
    /// Uses a half-pixel margin, or zero if the original logical width is below ten.
    /// Returns `None` if the source is gone or the trim is empty.
    pub fn new(texture: &Texture, textures: &TextureLibrary) -> Option<Self> {
        Self::build(texture, textures, None, 0.0)
    }

    /// Chooses both clamp settings explicitly in source pixels, independently of other views.
    /// Returns `None` under the same conditions as [`Self::new`].
    pub fn with_clamp(
        texture: &Texture,
        textures: &TextureLibrary,
        clamp_margin: f32,
        clamp_offset: f32,
    ) -> Option<Self> {
        Self::build(texture, textures, Some(clamp_margin), clamp_offset)
    }

    fn build(
        texture: &Texture,
        textures: &TextureLibrary,
        margin: Option<f32>,
        clamp_offset: f32,
    ) -> Option<Self> {
        let source = textures.get(texture.source())?.descriptor();
        let pixels_x = source.width as f32;
        let pixels_y = source.height as f32;
        let width = pixels_x / source.resolution;
        let height = pixels_y / source.resolution;
        let part = texture.frame();
        let TextureLayout {
            uvs,
            frame,
            orig,
            trim,
        } = TextureLayout::new(&part, width, height);
        let [[x, y], [right_x, right_y], _, [bottom_x, bottom_y]] = uvs;
        let mut map_coord = Matrix::new(right_x - x, right_y - y, bottom_x - x, bottom_y - y, x, y);
        if let Some(trim) = trim {
            if trim.width <= 0.0 || trim.height <= 0.0 {
                return None;
            }
            // Convert to the trimmed rectangle before applying the atlas transform.
            map_coord.append(&Matrix::new(
                orig.width / trim.width,
                0.0,
                0.0,
                orig.height / trim.height,
                -trim.x / trim.width,
                -trim.y / trim.height,
            ));
        }
        let clamp_margin = margin.unwrap_or(if orig.width < 10.0 { 0.0 } else { 0.5 });
        let inset = clamp_margin / source.resolution;
        let shift = clamp_offset / source.resolution;
        Some(Self {
            map_coord,
            clamp_margin,
            clamp_offset,
            u_clamp_frame: [
                (frame.x + inset + shift) / width,
                (frame.y + inset + shift) / height,
                (frame.x + frame.width - inset + shift) / width,
                (frame.y + frame.height - inset + shift) / height,
            ],
            u_clamp_offset: [clamp_offset / pixels_x, clamp_offset / pixels_y],
            is_simple: frame.width == width && frame.height == height && part.rotate == GroupD8::E,
        })
    }

    /// Transforms a mesh's coordinates in place. Clamping happens later, when sampling.
    pub fn multiply_uvs(&self, uvs: &mut [[f32; 2]]) {
        for uv in uvs {
            let point = self.map_coord.apply((*uv).into());
            *uv = [point.x, point.y];
        }
    }
}

#[cfg(test)]
mod tests;

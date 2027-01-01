//! Glyph bitmaps for the atlas: coverage masks for outlines and strokes, RGBA for color glyphs.

use swash::scale::ScaleContext;
use swash::scale::outline::Outline;
use swash::zeno::{
    Angle, Bounds, Command, Format, Join, Mask, Origin, Placement, Stroke, Transform, Vector, Verb,
};

use crate::color_bitmap;
use crate::color_layers::{self, ColorLayer};
use crate::font::{FaceId, FontLibrary, weight_coords};
use crate::layout::PositionedGlyph;
use crate::style::{LineJoin, StrokeStyle, non_negative};

/// Larger glyphs are not rasterized; they would not fit an atlas page.
pub const MAX_GLYPH_SIZE: u32 = 2048;

/// Points further from the glyph origin are damaged. `f32` can still tell their pixels apart.
const MAX_DISTANCE: f32 = 1e6;

/// Pixels the layers of one color glyph may cover together, about 0.1 seconds of work.
const MAX_LAYER_PIXELS: f32 = 1e8;

/// Horizontal positions per pixel. The baseline always sits on a whole pixel.
pub const SUBPIXEL_STEPS: u8 = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct StrokeKey {
    width: u32,
    miter_limit: u32,
    join: LineJoin,
}

/// Everything the pixels of a glyph depend on. Color is applied when drawing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct GlyphKey {
    face: FaceId,
    weight: u16,
    glyph_id: u16,
    /// Bits of the size in physical pixels.
    size: u32,
    subpixel: u8,
    synthetic_bold: bool,
    synthetic_italic: bool,
    stroke: Option<StrokeKey>,
}

impl GlyphKey {
    pub(crate) fn new(
        glyph: &PositionedGlyph,
        font_size: f32,
        resolution: f32,
        stroke: Option<&StrokeStyle>,
    ) -> (Self, i32, i32) {
        let steps = f32::from(SUBPIXEL_STEPS);
        let quantized = (glyph.x * resolution * steps).round();
        let x = (quantized / steps).floor();
        let key = Self {
            face: glyph.face,
            weight: glyph.weight,
            glyph_id: glyph.glyph_id,
            size: (non_negative(font_size) * glyph.scale * resolution).to_bits(),
            subpixel: (quantized - x * steps) as u8,
            synthetic_bold: glyph.synthetic_bold,
            synthetic_italic: glyph.synthetic_italic,
            stroke: stroke.map(|stroke| StrokeKey {
                width: (non_negative(stroke.width) * resolution).to_bits(),
                miter_limit: stroke.miter_limit.to_bits(),
                join: stroke.join,
            }),
        };
        (key, x as i32, (glyph.y * resolution).round() as i32)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GlyphContent {
    /// One byte of coverage per pixel, to be tinted.
    Mask,
    /// Premultiplied sRGB RGBA. Ignores the fill of the text, but not the tint of the node.
    Color,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GlyphImage {
    pub content: GlyphContent,
    /// Offset of the first pixel from the glyph origin, y down.
    pub left: i32,
    pub top: i32,
    pub width: u32,
    pub height: u32,
    /// Rows without padding.
    pub data: Vec<u8>,
}

/// Draws one glyph. `None` means there is nothing to draw: a space, a color glyph asked for its
/// stroke, or a glyph larger than `MAX_GLYPH_SIZE`.
pub fn rasterize(fonts: &mut FontLibrary, key: &GlyphKey) -> Option<GlyphImage> {
    let size = f32::from_bits(key.size);
    if !size.is_finite() || size <= 0.0 {
        return None;
    }
    let font = fonts.font(key.face, key.weight)?;
    let face_index = fonts.face_index(key.face)?;
    let context: &mut ScaleContext = &mut fonts.scale_context;
    let mut scaler = context
        .builder(font.as_swash())
        .size(size)
        // Canvas on macOS does not hint either, and advances are not hinted.
        .hint(false)
        .normalized_coords(weight_coords(&font, key.weight))
        .build();
    let offset = Vector::new(f32::from(key.subpixel) / f32::from(SUBPIXEL_STEPS), 0.0);

    if let Some(layers) = color_layers::scale(font.data(), face_index, key.glyph_id, &mut scaler) {
        let points = layers.iter().flat_map(|layer| layer.outline.points());
        let covered: f32 = layers
            .iter()
            .map(|layer| layer.outline.bounds())
            .map(|bounds| bounds.width() * bounds.height())
            .sum();
        if key.stroke.is_some() || !fits(points) || covered > MAX_LAYER_PIXELS {
            return None;
        }
        let palette = font.as_swash().color_palettes().next();
        return draw_layers(&layers, offset, |index| {
            palette.map_or([0, 0, 0, 255], |palette| palette.get(index))
        });
    }
    if scaler.has_color_bitmaps()
        && let Some(bitmap) = color_bitmap::find(font.data(), face_index, key.glyph_id, size)
    {
        // The outline of such a glyph is a placeholder at best, so it is no substitute.
        return match key.stroke {
            Some(_) => None,
            None => color_bitmap::draw(&bitmap, size),
        };
    }

    let outline = imitate_styles(scaler.scale_outline(key.glyph_id)?, key, size)?;
    let (data, placement) = match key.stroke {
        None => coverage(outline.points(), outline.verbs(), offset),
        Some(stroke) => {
            let (points, verbs) = stroke_path(&outline, stroke)?;
            coverage(&points, &verbs, offset)
        }
    };
    if placement.width == 0 || placement.height == 0 {
        return None;
    }
    Some(GlyphImage {
        content: GlyphContent::Mask,
        left: placement.left,
        top: -placement.top,
        width: placement.width,
        height: placement.height,
        data,
    })
}

/// Makes the outline bold or italic if its font is not. `None` if there is nothing to draw, or too much.
fn imitate_styles(mut outline: Outline, key: &GlyphKey, size: f32) -> Option<Outline> {
    if key.synthetic_bold {
        let strength = size * synthetic_bold_ratio(size);
        outline.embolden(strength, strength);
    }
    if key.synthetic_italic {
        let skew = Transform::skew(Angle::from_degrees(14.0), Angle::from_degrees(0.0));
        outline.transform(&skew);
    }
    let is_drawn = !outline.is_empty() && fits(outline.points().iter());
    is_drawn.then_some(outline)
}

/// The filled outline of a glyph relative to its origin, in pixels, y up. `None` for color glyphs as well.
#[cfg(feature = "bitmap-text")]
pub(crate) fn glyph_outline(fonts: &mut FontLibrary, key: &GlyphKey) -> Option<Outline> {
    let size = f32::from_bits(key.size);
    if !size.is_finite() || size <= 0.0 {
        return None;
    }
    let font = fonts.font(key.face, key.weight)?;
    let face_index = fonts.face_index(key.face)?;
    let mut scaler = fonts
        .scale_context
        .builder(font.as_swash())
        .size(size)
        .hint(false)
        .normalized_coords(weight_coords(&font, key.weight))
        .build();
    let is_color = color_layers::scale(font.data(), face_index, key.glyph_id, &mut scaler)
        .is_some()
        || (scaler.has_color_bitmaps()
            && color_bitmap::find(font.data(), face_index, key.glyph_id, size).is_some());
    if is_color {
        return None;
    }
    imitate_styles(scaler.scale_outline(key.glyph_id)?, key, size)
}

/// Whether an image of a path with these points stays within `MAX_GLYPH_SIZE`.
fn fits<'a>(mut points: impl Iterator<Item = &'a Vector> + Clone) -> bool {
    let limit = MAX_GLYPH_SIZE as f32;
    let bounds = Bounds::from_points(points.clone());
    // Bounds ignore NaN, but the rasterizer hardly stops drawing towards such a point.
    let is_near = |point: &Vector| point.x.abs() <= MAX_DISTANCE && point.y.abs() <= MAX_DISTANCE;
    bounds.width() <= limit && bounds.height() <= limit && points.all(is_near)
}

/// The outline of the stroke. `None` if it is too large, which long miters can cause, or if the curves
/// of a damaged glyph have no usable offset.
fn stroke_path(outline: &Outline, stroke: StrokeKey) -> Option<(Vec<Vector>, Vec<Verb>)> {
    let width = f32::from_bits(stroke.width);
    let miter_limit = f32::from_bits(stroke.miter_limit);
    if !width.is_finite() || width <= 0.0 || !miter_limit.is_finite() {
        return None;
    }
    let mut style = Stroke::new(width);
    style.miter_limit(miter_limit).join(match stroke.join {
        LineJoin::Miter => Join::Miter,
        LineJoin::Round => Join::Round,
        LineJoin::Bevel => Join::Bevel,
    });
    let mut path = Vec::new();
    swash::zeno::apply(outline.path(), style, None, &mut path);

    let mut points = Vec::with_capacity(path.len() * 3);
    let mut verbs = Vec::with_capacity(path.len());
    for command in &path {
        // Not `Command::verb`, which returns the wrong one for `Close` in zeno 0.3.3.
        verbs.push(match *command {
            Command::MoveTo(end) => {
                points.push(end);
                Verb::MoveTo
            }
            Command::LineTo(end) => {
                points.push(end);
                Verb::LineTo
            }
            Command::QuadTo(control, end) => {
                points.extend([control, end]);
                Verb::QuadTo
            }
            Command::CurveTo(control1, control2, end) => {
                points.extend([control1, control2, end]);
                Verb::CurveTo
            }
            Command::Close => Verb::Close,
        });
    }
    fits(points.iter()).then_some((points, verbs))
}

/// Not generic, because every kind of path would add 66 KB to a WASM build.
fn coverage(points: &[Vector], verbs: &[Verb], offset: Vector) -> (Vec<u8>, Placement) {
    // Without a call to inspect, zeno reports a wrong top for this origin.
    Mask::new((points, verbs))
        .format(Format::Alpha)
        .origin(Origin::BottomLeft)
        .offset(offset)
        .render_offset(offset)
        .inspect(|_, _, _| {})
        .render()
}

/// Emboldening strength per em used by Skia, and therefore by Chrome.
fn synthetic_bold_ratio(size: f32) -> f32 {
    let t = ((size - 9.0) / (36.0 - 9.0)).clamp(0.0, 1.0);
    1.0 / 24.0 + t * (1.0 / 32.0 - 1.0 / 24.0)
}

pub(crate) fn scale_by(value: u8, alpha: u8) -> u8 {
    ((u32::from(value) * u32::from(alpha) + 127) / 255) as u8
}

/// Composites color layers. Swash can do this itself, but it never reaches full opacity and cuts
/// off the last column when an offset moves the glyph into it.
fn draw_layers(
    layers: &[ColorLayer],
    offset: Vector,
    color_of: impl Fn(u16) -> [u8; 4],
) -> Option<GlyphImage> {
    let mut masks = Vec::new();
    for ColorLayer { outline, color } in layers {
        // The text color is unknown here.
        let color = color.map_or([0, 0, 0, 255], &color_of);
        let (data, placement) = coverage(outline.points(), outline.verbs(), offset);
        if placement.width > 0 && placement.height > 0 {
            masks.push((data, placement, color));
        }
    }

    let left = masks.iter().map(|m| m.1.left).min()?;
    let top = masks.iter().map(|m| -m.1.top).min()?;
    let right = masks.iter().map(|m| m.1.left + m.1.width as i32).max()?;
    let bottom = masks.iter().map(|m| m.1.height as i32 - m.1.top).max()?;
    let (width, height) = ((right - left) as u32, (bottom - top) as u32);

    let mut data = vec![0; width as usize * height as usize * 4];
    for (mask, placement, color) in &masks {
        let x0 = (placement.left - left) as usize;
        let y0 = (-placement.top - top) as usize;
        for (row, coverage) in mask.chunks_exact(placement.width as usize).enumerate() {
            let start = ((y0 + row) * width as usize + x0) * 4;
            let target = &mut data[start..start + coverage.len() * 4];
            for (pixel, coverage) in target.as_chunks_mut::<4>().0.iter_mut().zip(coverage) {
                let alpha = scale_by(color[3], *coverage);
                for channel in 0..4 {
                    let source = if channel == 3 { 255 } else { color[channel] };
                    pixel[channel] = scale_by(source, alpha)
                        .saturating_add(scale_by(pixel[channel], 255 - alpha));
                }
            }
        }
    }
    Some(GlyphImage {
        content: GlyphContent::Color,
        left,
        top,
        width,
        height,
        data,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn damaged_paths_do_not_fit() {
        let fits_to = |x, y| {
            let points = [
                Vector::new(0.0, 0.0),
                Vector::new(x, y),
                Vector::new(1.0, 1.0),
            ];
            fits(points.iter())
        };
        assert!(fits_to(2048.0, -20.0));
        assert!(!fits_to(2049.0, -20.0));
        assert!(!fits_to(20.0, -2050.0));
        for broken in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            assert!(!fits_to(broken, 0.0) && !fits_to(0.0, broken));
        }
        assert!(!fits([Vector::new(2e6, 0.0), Vector::new(2e6, 1.0)].iter()));
    }
}

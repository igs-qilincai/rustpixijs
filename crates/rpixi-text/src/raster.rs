//! Glyph bitmaps for the atlas: coverage masks for outlines and strokes, RGBA for color glyphs.

use cosmic_text::Font;
use swash::scale::ScaleContext;
use swash::scale::outline::Outline;
use swash::zeno::{
    Bounds, Command, Format, Join, Mask, Origin, Placement, Stroke, Transform, Vector, Verb,
};

use rpixi_core::math::Point;

use crate::color_bitmap;
use crate::color_layers::{self, ColorLayer};
use crate::font::{FaceId, FontLibrary, for_each_line};
use crate::layout::PositionedGlyph;
use crate::style::{LineJoin, StrokeStyle, letter_size, non_negative};
use crate::variations::{Use, coords_of, unit_scaler};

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
    /// Where the font size lies on the axis `opsz`. Unlike `size`, it does not depend on the resolution.
    optical: i16,
    subpixel: u8,
    synthetic: Synthetic,
    stroke: Option<StrokeKey>,
}

/// Styles to imitate. A single byte, so that the key stays small.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Synthetic {
    None,
    Bold,
    Italic,
    BoldItalic,
}

impl GlyphKey {
    pub(crate) fn new(
        glyph: &PositionedGlyph,
        offset: Point,
        font_size: f32,
        resolution: f32,
        stroke: Option<&StrokeStyle>,
    ) -> (Self, i32, i32) {
        let steps = f32::from(SUBPIXEL_STEPS);
        let quantized = ((glyph.x + offset.x) * resolution * steps).round();
        let x = (quantized / steps).floor();
        let key = Self {
            face: glyph.face,
            weight: glyph.weight,
            glyph_id: glyph.glyph_id,
            size: (letter_size(font_size) * glyph.scale * resolution).to_bits(),
            optical: glyph.optical,
            subpixel: (quantized - x * steps) as u8,
            synthetic: match (glyph.synthetic_bold, glyph.synthetic_italic) {
                (false, false) => Synthetic::None,
                (true, false) => Synthetic::Bold,
                (false, true) => Synthetic::Italic,
                (true, true) => Synthetic::BoldItalic,
            },
            stroke: stroke.map(|stroke| StrokeKey {
                width: (non_negative(stroke.width) * resolution).to_bits(),
                miter_limit: stroke.miter_limit.to_bits(),
                join: stroke.join,
            }),
        };
        let y = ((glyph.y + offset.y) * resolution).round();
        (key, x as i32, y as i32)
    }

    fn is_bold(&self) -> bool {
        matches!(self.synthetic, Synthetic::Bold | Synthetic::BoldItalic)
    }

    fn is_italic(&self) -> bool {
        matches!(self.synthetic, Synthetic::Italic | Synthetic::BoldItalic)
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

/// Draws one glyph. `None` means there is nothing to draw: a space, or a glyph larger than `MAX_GLYPH_SIZE`. As in Chrome,
/// the stroke of a color glyph is the glyph itself.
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
        .normalized_coords(coords_of(&font, key.weight, key.optical, Use::Letters))
        .build();
    let offset = Vector::new(f32::from(key.subpixel) / f32::from(SUBPIXEL_STEPS), 0.0);

    if let Some(layers) = color_layers::scale(
        font.data(),
        face_index,
        key.glyph_id,
        key.is_italic(),
        &mut scaler,
    ) {
        let points = layers.iter().flat_map(|layer| layer.outline.points());
        let covered: f32 = layers
            .iter()
            .map(|layer| layer.outline.bounds())
            .map(|bounds| bounds.width() * bounds.height())
            .sum();
        if !fits(points) || covered > MAX_LAYER_PIXELS {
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
        return color_bitmap::draw(&bitmap, size, key.is_italic());
    }

    // Chrome makes bold strokes by widening them, not by stroking the bold outline.
    let is_bold = key.is_bold() && key.stroke.is_none();
    let outline = scale_outline(context, &font, key, size)?;
    let outline = styled(outline, key, is_bold, size)?;
    let (data, placement) = match key.stroke {
        None => coverage(outline.points(), outline.verbs(), offset),
        Some(mut stroke) => {
            if key.is_bold() {
                let width = f32::from_bits(stroke.width) + size / 32.0;
                stroke.width = width.to_bits();
            }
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

/// Makes an outline at `size` pixels per em bold or italic if its font is not, as Chrome does.
pub(crate) fn imitate_styles(outline: &mut Outline, is_bold: bool, is_italic: bool, size: f32) {
    if is_italic {
        outline.transform(&Transform::new(1.0, 0.0, 0.25, 1.0, 0.0, 0.0));
    }
    if is_bold {
        // Every edge moves outwards by this much. Swash then puts the glyph back on its left and lower edge.
        let strength = size / 64.0;
        outline.embolden(strength, strength);
        outline.transform(&Transform::translation(-strength, -strength));
    }
}

/// The outline as the font has it, at `size` pixels per em. Swash would round every point to 1/64 pixel. In small glyphs,
/// that turns short edges so far that a miter between them can exceed the limit.
fn scale_outline(
    context: &mut ScaleContext,
    font: &Font,
    key: &GlyphKey,
    size: f32,
) -> Option<Outline> {
    let mut outline = unit_scaler(context, font, key.glyph_id, key.weight, key.optical)
        .scale_outline(key.glyph_id)?;
    let scale = size / f32::from(font.metrics().units_per_em);
    outline.transform(&Transform::scale(scale, scale));
    Some(outline)
}

fn styled(mut outline: Outline, key: &GlyphKey, is_bold: bool, size: f32) -> Option<Outline> {
    imitate_styles(&mut outline, is_bold, key.is_italic(), size);
    // There may be nothing to draw, or too much.
    let is_drawn = !outline.is_empty() && fits(outline.points().iter());
    is_drawn.then_some(outline)
}

/// The filled outline of a glyph relative to its origin, in pixels, y up. `None` for color glyphs as well.
#[cfg(feature = "distance-fields")]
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
        .normalized_coords(coords_of(&font, key.weight, key.optical, Use::Letters))
        .build();
    let is_color = color_layers::scale(font.data(), face_index, key.glyph_id, false, &mut scaler)
        .is_some()
        || (scaler.has_color_bitmaps()
            && color_bitmap::find(font.data(), face_index, key.glyph_id, size).is_some());
    if is_color {
        return None;
    }
    let outline = scale_outline(&mut fonts.scale_context, &font, key, size)?;
    styled(outline, key, key.is_bold(), size)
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
    if stroke.join == LineJoin::Miter {
        add_sharp_miters(outline, width / 2.0, miter_limit, &mut points, &mut verbs);
    }
    fits(points.iter()).then_some((points, verbs))
}

/// Zeno cuts off every corner of less than 90 degrees, whatever the limit is. This adds what is missing.
fn add_sharp_miters(
    outline: &Outline,
    radius: f32,
    limit: f32,
    points: &mut Vec<Vector>,
    verbs: &mut Vec<Verb>,
) {
    let cross = |a: Vector, b: Vector| a.x * b.y - a.y * b.x;
    // Both edges of a stroke have it on the same side, and the tips must have the same winding.
    let mut area = 0.0;
    for_each_line(points, verbs, |from, to| area += cross(from, to));

    let mut add = |corner: Vector, before: Vector, after: Vector| {
        let (before, after) = (before.normalize(), after.normalize());
        let cosine = before.dot(after);
        // Half of the angle between the two edges.
        let sine = ((1.0 + cosine) / 2.0).max(0.0).sqrt();
        if !(cosine < 0.0 && sine * limit >= 1.0) {
            return;
        }
        let side = if cross(before, after) > 0.0 {
            1.0
        } else {
            -1.0
        };
        let normal = |direction: Vector| Vector::new(direction.y, -direction.x) * side;
        let (first, last) = (normal(before), normal(after));
        let tip = corner + (first + last).normalize() * (radius / sine);
        let mut triangle = [corner + first * radius, tip, corner + last * radius];
        let turn = cross(triangle[1] - triangle[0], triangle[2] - triangle[0]);
        if (turn > 0.0) != (area > 0.0) {
            triangle.swap(0, 2);
        }
        points.extend(triangle);
        verbs.extend([Verb::MoveTo, Verb::LineTo, Verb::LineTo, Verb::Close]);
    };

    // Directions are taken from the control points, so curves do not have to be cut into lines.
    let mut rest = outline.points().iter().copied();
    let mut contour: Vec<Vector> = Vec::new();
    // Where segments end.
    let mut ends: Vec<usize> = Vec::new();
    let mut finish = |contour: &mut Vec<Vector>, ends: &mut Vec<usize>| {
        if contour.len() > 1 && contour.first() == contour.last() {
            contour.pop();
        }
        let count = contour.len();
        for end in ends.drain(..) {
            let at = end % count.max(1);
            let Some(corner) = contour.get(at).copied() else {
                continue;
            };
            let neighbor = |step: usize| {
                // Damaged glyphs can have thousands of points in the same place.
                let mut others =
                    (1..count.min(8)).map(|index| contour[(at + index * step) % count]);
                others.find(|point| *point != corner)
            };
            if let (Some(before), Some(after)) = (neighbor(count - 1), neighbor(1)) {
                add(corner, corner - before, after - corner);
            }
        }
        contour.clear();
    };
    for verb in outline.verbs() {
        let length = match verb {
            Verb::MoveTo => {
                finish(&mut contour, &mut ends);
                1
            }
            Verb::LineTo => 1,
            Verb::QuadTo => 2,
            Verb::CurveTo => 3,
            Verb::Close => 0,
        };
        contour.extend(rest.by_ref().take(length));
        if length > 0 {
            ends.push(contour.len().saturating_sub(1));
        }
    }
    finish(&mut contour, &mut ends);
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

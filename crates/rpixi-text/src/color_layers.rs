//! Color glyphs made of layers (`COLR` version 0), each an outline filled with one color.
//!
//! Swash can scale these too, but it puts all layers into one outline before anything can be checked. A
//! damaged font can ask for 65,535 large ones, which takes gigabytes.

use read_fonts::types::GlyphId;
use read_fonts::{FontRef, TableProvider};
use swash::scale::Scaler;
use swash::scale::outline::Outline;

use crate::raster::imitate_styles;

/// Points of all layers of one glyph together. Real glyphs have a few thousand.
const MAX_POINTS: usize = 1 << 18;

pub(crate) struct ColorLayer {
    pub outline: Outline,
    /// Index into the palette. `None` asks for the color of the text.
    pub color: Option<u16>,
}

/// The layers of a glyph, the lowest first, and slanted if `is_italic`. `None` if the glyph is not made of layers, and
/// an empty list if they have too many points.
pub(crate) fn scale(
    data: &[u8],
    index: u32,
    glyph_id: u16,
    is_italic: bool,
    scaler: &mut Scaler,
) -> Option<Vec<ColorLayer>> {
    if !scaler.has_color_outlines() {
        return None;
    }
    let table = FontRef::from_index(data, index).ok()?.colr().ok()?;
    let range = table.v0_base_glyph(GlyphId::from(glyph_id)).ok()??;
    let mut layers = Vec::new();
    let mut points = 0;
    for index in range {
        let (glyph, color) = table.v0_layer(index).ok()?;
        let mut outline = scaler.scale_outline(glyph.to_u16())?;
        imitate_styles(&mut outline, false, is_italic, 0.0);
        points += outline.points().len();
        if points > MAX_POINTS {
            return Some(Vec::new());
        }
        if !outline.points().is_empty() {
            let color = (color != 0xFFFF).then_some(color);
            layers.push(ColorLayer { outline, color });
        }
    }
    Some(layers)
}

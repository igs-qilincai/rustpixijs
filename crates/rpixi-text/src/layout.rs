// Ported from PixiJS v8.24.0: src/scene/text/canvas/CanvasTextMetrics.ts and the line placement in
// CanvasTextGenerator.ts
//! Turns untagged text into positioned glyphs, following the PixiJS size and placement rules.

use std::ops::Range;

use unicode_segmentation::UnicodeSegmentation;

use crate::error::TextError;
use crate::font::{FaceId, FontLibrary, FontMetrics, ResolvedFace, ShapedGlyph};
use crate::raster::GlyphKey;
use crate::style::{StrokeShape, TextAlign, TextStyle};
use crate::wrap::{WrapOptions, split_lines, word_wrap};

/// A glyph with its origin relative to the top left corner of the text, y down.
#[derive(Debug, Clone, PartialEq)]
pub struct PositionedGlyph {
    pub face: FaceId,
    pub weight: u16,
    pub synthetic_bold: bool,
    pub synthetic_italic: bool,
    pub glyph_id: u16,
    pub x: f32,
    pub y: f32,
    pub advance: f32,
    /// Bytes of `TextLine::text` this glyph stands for.
    pub cluster: Range<usize>,
}

impl PositionedGlyph {
    /// Cache key and whole-pixel position for drawing at `resolution` pixels per unit.
    pub fn raster(
        &self,
        font_size: f32,
        resolution: f32,
        stroke: Option<StrokeShape>,
    ) -> (GlyphKey, i32, i32) {
        GlyphKey::new(self, font_size, resolution, stroke)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct TextLine {
    /// The text after wrapping and whitespace collapsing.
    pub text: String,
    pub width: f32,
    /// Left edge after alignment.
    pub x: f32,
    pub baseline: f32,
    /// Indices into `TextLayout::glyphs`, in visual order.
    pub glyphs: Range<usize>,
}

/// Sizes exclude padding, drop shadow and trimming, which only concern rendering.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TextLayout {
    pub width: f32,
    pub height: f32,
    pub max_line_width: f32,
    /// Distance between baselines.
    pub line_height: f32,
    pub font_metrics: FontMetrics,
    pub lines: Vec<TextLine>,
    pub glyphs: Vec<PositionedGlyph>,
}

/// Lays out `text`. Non-finite or negative numbers in `style` are treated as zero.
pub fn layout_text(
    fonts: &mut FontLibrary,
    text: &str,
    style: &TextStyle,
) -> Result<TextLayout, TextError> {
    let chain = fonts.resolve(style)?;
    let size = non_negative(style.font_size);
    let letter_spacing = finite(style.letter_spacing);
    let metrics = fonts.metrics(&chain, size);

    let line_texts: Vec<String> = if style.word_wrap {
        let options = WrapOptions {
            width: non_negative(style.word_wrap_width),
            letter_spacing,
            break_words: style.break_words,
            white_space: style.white_space,
            line_break: style.line_break,
        };
        word_wrap(text, &options, |token| fonts.measure(token, &chain, size))
    } else {
        split_lines(text).into_iter().map(str::to_owned).collect()
    };

    let shaped: Vec<(Vec<ShapedGlyph>, f32)> = line_texts
        .iter()
        .map(|line| shape_line(fonts, line, &chain, size, letter_spacing))
        .collect();

    let max_line_width = shaped.iter().fold(0.0, |max: f32, line| max.max(line.1));
    let stroke_width = style.stroke.map_or(0.0, |s| non_negative(s.width));
    let base_line_height = if finite(style.line_height) > 0.0 {
        style.line_height
    } else {
        metrics.font_size
    };
    let line_height = base_line_height + finite(style.leading);
    let last = line_texts.len().saturating_sub(1);

    let mut layout = TextLayout {
        width: max_line_width + stroke_width,
        height: base_line_height.max(metrics.font_size + stroke_width) + last as f32 * line_height,
        max_line_width,
        line_height,
        font_metrics: metrics,
        lines: Vec::with_capacity(line_texts.len()),
        glyphs: Vec::new(),
    };

    let first_baseline =
        stroke_width / 2.0 + metrics.ascent + ((line_height - metrics.font_size) / 2.0).max(0.0);

    for (index, (text, (glyphs, width))) in line_texts.into_iter().zip(shaped).enumerate() {
        let free = max_line_width - width;
        let align_offset = match style.align {
            TextAlign::Left | TextAlign::Justify => 0.0,
            TextAlign::Center => free / 2.0,
            TextAlign::Right => free,
        };
        let spaces = text.matches(' ').count();
        let justified = style.align == TextAlign::Justify && style.word_wrap && index < last;
        let word_spacing = if justified && spaces > 0 {
            free / spaces as f32
        } else {
            0.0
        };

        let x = stroke_width / 2.0 + align_offset;
        let baseline = first_baseline + index as f32 * line_height;
        let first_glyph = layout.glyphs.len();
        let mut shift = 0.0;
        for glyph in glyphs {
            let is_space = text.get(glyph.start..glyph.end) == Some(" ");
            layout.glyphs.push(PositionedGlyph {
                face: glyph.face,
                weight: glyph.weight,
                synthetic_bold: glyph.synthetic_bold,
                synthetic_italic: glyph.synthetic_italic,
                glyph_id: glyph.glyph_id,
                x: x + glyph.x + shift,
                y: baseline + glyph.y,
                advance: glyph.advance,
                cluster: glyph.start..glyph.end,
            });
            if is_space {
                shift += word_spacing;
            }
        }
        layout.lines.push(TextLine {
            text,
            width,
            x,
            baseline,
            glyphs: first_glyph..layout.glyphs.len(),
        });
    }
    Ok(layout)
}

/// Shapes a line, applies letter spacing and measures it as PixiJS does: the larger of the advance
/// width and the width of the ink.
fn shape_line(
    fonts: &mut FontLibrary,
    text: &str,
    chain: &[ResolvedFace],
    size: f32,
    letter_spacing: f32,
) -> (Vec<ShapedGlyph>, f32) {
    // Spaced letters are drawn one by one upstream, which also prevents ligatures.
    let (mut glyphs, mut width) = fonts.shape(text, chain, size, letter_spacing == 0.0);

    let (mut ink_left, mut ink_right) = (f32::INFINITY, f32::NEG_INFINITY);
    for glyph in &glyphs {
        if let Some(ink) = fonts.ink_bounds(glyph) {
            ink_left = ink_left.min(glyph.x + ink.min_x * size);
            ink_right = ink_right.max(glyph.x + ink.max_x * size);
        }
    }
    let mut ink_width = (ink_right - ink_left).max(0.0);

    if letter_spacing != 0.0 && width > 0.0 {
        let cluster_starts: Vec<usize> = text.grapheme_indices(true).map(|g| g.0).collect();
        let cluster_of = |byte: usize| cluster_starts.partition_point(|start| *start <= byte);
        let mut shift = 0.0;
        let mut previous = glyphs.first().map(|glyph| cluster_of(glyph.start));
        for glyph in &mut glyphs {
            let cluster = Some(cluster_of(glyph.start));
            if cluster != previous {
                shift += letter_spacing;
                previous = cluster;
            }
            glyph.x += shift;
        }
        let total = cluster_starts.len().saturating_sub(1) as f32 * letter_spacing;
        width += total;
        ink_width += total;
    }
    (glyphs, width.max(ink_width))
}

fn finite(value: f32) -> f32 {
    if value.is_finite() { value } else { 0.0 }
}

fn non_negative(value: f32) -> f32 {
    finite(value).max(0.0)
}

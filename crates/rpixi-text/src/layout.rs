// Ported from PixiJS v8.24.0: src/scene/text/canvas/CanvasTextMetrics.ts, src/scene/text/canvas/utils/measureTaggedText.ts
// and the line placement in src/scene/text/canvas/CanvasTextGenerator.ts
//! Turns text into positioned glyphs, following the PixiJS size and placement rules.

use std::ops::Range;

use rpixi_core::math::Point;
use unicode_segmentation::UnicodeSegmentation;

use crate::error::TextError;
use crate::font::{ChainId, FaceId, FontLibrary, FontMetrics, Lettering};
use crate::html_text::{Decoration, parse_html};
use crate::raster::GlyphKey;
use crate::style::{StrokeStyle, StyleChange, TextAlign, TextStyle, finite, letter_size};
use crate::tagged::{TagEvent, has_tags, parse};
use crate::wrap::{Lines, split_lines, word_wrap, word_wrap_tagged};

/// A glyph with its origin relative to the top left corner of the text, y down.
#[derive(Debug, Clone, PartialEq)]
pub struct PositionedGlyph {
    pub face: FaceId,
    pub weight: u16,
    pub synthetic_bold: bool,
    pub synthetic_italic: bool,
    pub glyph_id: u16,
    /// Where the font size lies on the axis `opsz` of the face, as normalized coordinate. 0 is the default.
    pub optical: i16,
    /// Size relative to the font size. Less than 1 for small capitals.
    pub scale: f32,
    pub x: f32,
    pub y: f32,
    pub advance: f32,
    /// Bytes of [`TextLayout::text`] this glyph stands for.
    pub cluster: Range<usize>,
}

/// A piece of a line in one style.
#[derive(Debug, Clone, PartialEq)]
pub struct TextSpan {
    /// Number of the style for [`TextLayout::style`]. 0 is the style of the text, every tag has one of its own.
    pub style: usize,
    /// Bytes of [`TextLayout::text`].
    pub text: Range<usize>,
    /// Indices into [`TextLayout::glyphs`], in visual order.
    pub glyphs: Range<usize>,
    pub x: f32,
    /// Without the space that justifying adds.
    pub width: f32,
    /// Line height of its style, or the height of its font.
    pub height: f32,
}

impl PositionedGlyph {
    /// Cache key and whole-pixel position for drawing at `resolution` pixels per unit. `font_size` and `stroke` are
    /// those of the span.
    pub fn raster(
        &self,
        font_size: f32,
        resolution: f32,
        stroke: Option<&StrokeStyle>,
    ) -> (GlyphKey, i32, i32) {
        GlyphKey::new(self, Point::ZERO, font_size, resolution, stroke)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct TextLine {
    /// Bytes of [`TextLayout::text`]: the line after wrapping and collapsing whitespace.
    pub text: Range<usize>,
    /// Indices into [`TextLayout::spans`]. An empty line has none.
    pub spans: Range<usize>,
    /// Indices into [`TextLayout::glyphs`].
    pub glyphs: Range<usize>,
    pub width: f32,
    /// Left edge after alignment.
    pub x: f32,
    pub top: f32,
    pub baseline: f32,
    /// Distance to the top of the next line.
    pub height: f32,
    /// Of the tallest font on the line, which is at least that of the style of the text.
    pub ascent: f32,
    pub descent: f32,
}

#[derive(Debug, Clone)]
struct SpanStyle {
    style: TextStyle,
    chain: ChainId,
    /// The style this one is based on, and its position in `tag_styles`.
    origin: (usize, usize),
}

/// The lines and glyphs of a text. Keep it and [`update`](Self::update) it, so that its memory is reused.
///
/// Updates still allocate for tags, for [`LineBreak::Unicode`](crate::style::LineBreak::Unicode), and for words that no text
/// with the same fonts had lately, such as a number that is always new. Those have to be shaped.
///
/// Sizes include the stroke and the distance of the shadow, as in PixiJS, but neither padding nor trimming.
#[derive(Debug, Clone, Default)]
pub struct TextLayout {
    pub width: f32,
    pub height: f32,
    pub max_line_width: f32,
    /// Distance between baselines. Lines of tagged text have their own.
    pub line_height: f32,
    /// Of the style of the text.
    pub font_metrics: FontMetrics,
    /// All lines without anything between them.
    pub text: String,
    pub lines: Vec<TextLine>,
    pub spans: Vec<TextSpan>,
    pub glyphs: Vec<PositionedGlyph>,
    pub is_tagged: bool,
    /// One entry per HTML style, starting with the base style. Ordinary
    /// tagged text and plain text have no decorations.
    pub(crate) decorations: Option<Box<[Decoration]>>,
    styles: Vec<SpanStyle>,
    source: String,
    /// Version of the fonts. `None` if there is nothing to go on with.
    version: Option<u64>,
    plain: Lines,
    wrapped: Lines,
}

/// Lays out `text` once. Use [`TextLayout::update`] for text that changes.
pub fn layout_text(
    fonts: &mut FontLibrary,
    text: &str,
    style: &TextStyle,
) -> Result<TextLayout, TextError> {
    let mut layout = TextLayout::default();
    layout.update(fonts, text, style)?;
    Ok(layout)
}

impl TextLayout {
    /// Lays out `text` if it, the style or the fonts differ from the last time, and returns what that changed. Always
    /// use the same library with a layout. After an error, the layout is not usable until an update succeeds.
    pub fn update(
        &mut self,
        fonts: &mut FontLibrary,
        text: &str,
        style: &TextStyle,
    ) -> Result<StyleChange, TextError> {
        self.update_source(fonts, text, style, false)
    }

    pub(crate) fn update_html(
        &mut self,
        fonts: &mut FontLibrary,
        text: &str,
        style: &TextStyle,
    ) -> Result<StyleChange, TextError> {
        self.update_source(fonts, text, style, true)
    }

    fn update_source(
        &mut self,
        fonts: &mut FontLibrary,
        text: &str,
        style: &TextStyle,
        html: bool,
    ) -> Result<StyleChange, TextError> {
        let version = rpixi_core::interface::SharedResource::version(fonts);
        let mut change = match self.styles.first() {
            Some(base) if self.version == Some(version) && self.decorations.is_some() == html => {
                style.change_from(&base.style)
            }
            _ => StyleChange::Layout,
        };
        // Inline declarations may have affected any run. Their style indices
        // are specific to this parse and do not index TextStyle::tag_styles.
        if html && (self.source != text || change != StyleChange::None) {
            change = StyleChange::Layout;
        }
        if change == StyleChange::Paint {
            self.repaint(style);
        }
        if change < StyleChange::Layout && self.source == text {
            return Ok(change);
        }

        self.version = None;
        self.decorations = html.then(Box::default);
        if change == StyleChange::Layout {
            let chain = fonts.chain(style)?;
            self.styles.clear();
            self.styles.push(SpanStyle {
                style: style.clone(),
                chain,
                origin: (0, 0),
            });
        }
        if self.source != text {
            self.source.clear();
            self.source.push_str(text);
        }
        self.break_lines(fonts)?;
        self.place_lines(fonts);
        self.version = Some(version);
        Ok(StyleChange::Layout)
    }

    /// Takes over a style that only differs in how the glyphs are painted.
    fn repaint(&mut self, style: &TextStyle) {
        for index in 0..self.styles.len() {
            let (before, rest) = self.styles.split_at_mut(index);
            let Some(SpanStyle {
                style: own, origin, ..
            }) = rest.first_mut()
            else {
                continue;
            };
            let Some(parent) = before.get(origin.0) else {
                own.copy_paint(style);
                continue;
            };
            own.copy_paint(&parent.style);
            if let Some((_, tag)) = style
                .tag_styles
                .as_ref()
                .and_then(|tags| tags.get(origin.1))
            {
                own.apply(tag);
            }
        }
    }

    /// The style of a span, with those of its tags applied.
    pub fn style(&self, span: &TextSpan) -> Option<&TextStyle> {
        self.styles.get(span.style).map(|style| &style.style)
    }

    /// The style of the text, which was given to the last update.
    pub fn base_style(&self) -> Option<&TextStyle> {
        self.styles.first().map(|style| &style.style)
    }

    /// The style of the text and those of its tags.
    pub(crate) fn styles(&self) -> impl Iterator<Item = &TextStyle> {
        self.styles.iter().map(|style| &style.style)
    }

    /// Moves everything, so that the text begins somewhere else than at the top left corner.
    pub fn move_by(&mut self, x: f32, y: f32) {
        for line in &mut self.lines {
            line.x += x;
            line.top += y;
            line.baseline += y;
        }
        for span in &mut self.spans {
            span.x += x;
        }
        for glyph in &mut self.glyphs {
            glyph.x += x;
            glyph.y += y;
        }
        // The next update has to start again.
        self.version = None;
    }

    pub fn line_text(&self, line: &TextLine) -> &str {
        self.text.get(line.text.clone()).unwrap_or_default()
    }

    pub fn span_text(&self, span: &TextSpan) -> &str {
        self.text.get(span.text.clone()).unwrap_or_default()
    }

    /// Fills `wrapped`.
    fn break_lines(&mut self, fonts: &mut FontLibrary) -> Result<(), TextError> {
        self.wrapped.text = std::mem::take(&mut self.text);
        self.wrapped.clear();
        let Some(SpanStyle {
            style: base, chain, ..
        }) = self.styles.first()
        else {
            return Ok(());
        };

        self.is_tagged = self.decorations.is_some() || has_tags(&self.source, base);
        if !self.is_tagged {
            if base.word_wrap {
                let lettering = Lettering::new(base);
                let spacing = finite(base.letter_spacing);
                let size = letter_size(base.font_size);
                let measure = |token: &str| advance(fonts, *chain, lettering, token, size, spacing);
                word_wrap(&self.source, base, measure, &mut self.wrapped);
            } else {
                for line in split_lines(&self.source) {
                    if !line.is_empty() {
                        self.wrapped.push_run(line, 0);
                    }
                    self.wrapped.end_line();
                }
            }
            self.styles.truncate(1);
            return Ok(());
        }

        self.split_tagged(fonts)?;
        let styles = &self.styles;
        if styles[0].style.word_wrap {
            word_wrap_tagged(
                &self.plain,
                &styles[0].style,
                |style| styles[style].style.letter_spacing,
                |token, style| {
                    let SpanStyle { style, chain, .. } = &styles[style];
                    let spacing = finite(style.letter_spacing);
                    let size = letter_size(style.font_size);
                    advance(fonts, *chain, Lettering::new(style), token, size, spacing)
                },
                &mut self.wrapped,
            );
        } else {
            std::mem::swap(&mut self.plain, &mut self.wrapped);
        }
        Ok(())
    }

    /// Fills `plain` with the lines of the source, and `styles` with those of its tags.
    fn split_tagged(&mut self, fonts: &mut FontLibrary) -> Result<(), TextError> {
        let Self {
            source,
            styles,
            plain,
            ..
        } = self;
        plain.clear();
        let base = &styles[0].style;
        let html = self.decorations.is_some().then(|| base.clone());
        let collapse_newlines = html.is_none() && base.white_space.collapses_newlines();
        let tags = base.tag_styles.clone().unwrap_or_default();
        let mut count = 1;
        let mut result = Ok(());

        let mut visit = |event: TagEvent<'_, '_>| match event {
            TagEvent::Open { parent, index, tag } => {
                // Most updates have the same tags as the last one.
                let origin = (parent, index);
                if styles.get(count).is_none_or(|known| known.origin != origin) {
                    styles.truncate(count);
                    let mut style = styles[parent].style.clone();
                    style.apply(tag);
                    let chain = fonts.chain(&style).unwrap_or_else(|error| {
                        result = Err(error);
                        styles[parent].chain
                    });
                    styles.push(SpanStyle {
                        style,
                        chain,
                        origin,
                    });
                }
                count += 1;
            }
            TagEvent::Text { text, style } => {
                // Newlines that become spaces do not end the run.
                let mut is_new = true;
                for (index, part) in split_lines(text).enumerate() {
                    let space = if index > 0 && collapse_newlines {
                        " "
                    } else {
                        ""
                    };
                    if index > 0 && !collapse_newlines {
                        plain.end_line();
                    }
                    for part in [space, part].into_iter().filter(|part| !part.is_empty()) {
                        if std::mem::take(&mut is_new) {
                            plain.push_run(part, style);
                        } else {
                            plain.push(part, style);
                        }
                    }
                }
            }
        };
        if let Some(base) = html {
            self.decorations = Some(parse_html(source, &base, &mut visit).into_boxed_slice());
            if plain.runs.is_empty() && plain.lines.is_empty() {
                return result;
            }
        } else {
            parse(source, &tags, visit);
        }
        styles.truncate(count);
        if plain.runs.len() > plain.lines.last().map_or(0, |line| line.runs.end)
            || plain.lines.is_empty()
        {
            plain.end_line();
        }
        result
    }

    /// Fills everything that is public from `wrapped`.
    fn place_lines(&mut self, fonts: &mut FontLibrary) {
        self.lines.clear();
        self.spans.clear();
        self.glyphs.clear();
        self.text = std::mem::take(&mut self.wrapped.text);
        let Some(SpanStyle {
            style: base, chain, ..
        }) = self.styles.first()
        else {
            return;
        };

        let metrics = fonts.metrics(*chain, Lettering::new(base), letter_size(base.font_size));
        let leading = finite(base.leading);
        let base_line_height = Some(finite(base.line_height)).filter(|height| *height != 0.0);
        let mut stroke = base.stroke_width();
        let mut max_line_width = 0.0_f32;

        // The widest line and stroke decide where the lines begin, so that comes later.
        for line in &self.wrapped.lines {
            let (first_span, first_glyph) = (self.spans.len(), self.glyphs.len());
            let (mut ascent, mut descent) = (metrics.ascent, metrics.descent);
            let mut x = 0.0;
            for run in &self.wrapped.runs[line.runs.clone()] {
                let SpanStyle { style, chain, .. } = &self.styles[run.style];
                let size = letter_size(style.font_size);
                let lettering = Lettering::new(style);
                let run_metrics = fonts.metrics(*chain, lettering, size);
                ascent = ascent.max(run_metrics.ascent);
                descent = descent.max(run_metrics.descent);
                stroke = stroke.max(style.stroke_width());

                let y = fonts.baseline_offset(*chain, style.text_baseline, size);
                let glyphs = self.glyphs.len();
                let place = Placement {
                    chain: *chain,
                    lettering,
                    size,
                    letter_spacing: finite(style.letter_spacing),
                    x,
                    y,
                };
                let width = place.run(fonts, &self.text, run.text.clone(), &mut self.glyphs);
                self.spans.push(TextSpan {
                    style: run.style,
                    text: run.text.clone(),
                    glyphs: glyphs..self.glyphs.len(),
                    x,
                    width,
                    height: Some(finite(style.line_height))
                        .filter(|height| *height != 0.0)
                        .unwrap_or(run_metrics.font_size),
                });
                x += width;
            }
            max_line_width = max_line_width.max(x);
            let height = base_line_height.unwrap_or(if self.is_tagged {
                ascent + descent
            } else {
                metrics.font_size
            });
            self.lines.push(TextLine {
                text: line.text.clone(),
                spans: first_span..self.spans.len(),
                glyphs: first_glyph..self.glyphs.len(),
                width: x,
                x: 0.0,
                top: 0.0,
                baseline: 0.0,
                height: height + leading,
                ascent,
                descent,
            });
        }

        let shadow = base
            .drop_shadow
            .as_ref()
            .map_or(0.0, |shadow| finite(shadow.distance));
        let line_height = base_line_height.unwrap_or(metrics.font_size);
        let first_height = self.lines.first().map_or(0.0, |line| line.height);
        let height = if self.is_tagged {
            let heights = self.lines.iter().map(|line| line.height);
            heights.sum::<f32>().max(first_height + stroke)
        } else {
            let others = self.lines.len().saturating_sub(1) as f32;
            line_height.max(metrics.font_size + stroke) + others * (line_height + leading)
        };
        if self.decorations.is_some() && self.lines.is_empty() {
            self.width = 0.;
            self.height = 0.;
        } else {
            self.width = max_line_width + stroke + shadow;
            self.height = height + shadow;
        }
        self.max_line_width = max_line_width;
        self.line_height = line_height + leading;
        self.font_metrics = metrics;

        let mut top = stroke / 2.0;
        // Only text without tags centers the font within a larger line height.
        let shift = if self.is_tagged {
            0.0
        } else {
            ((self.line_height - metrics.font_size) / 2.0).max(0.0)
        };
        let justified = base.align == TextAlign::Justify && base.word_wrap;
        let align = base.align;
        let last = self.lines.len().saturating_sub(1);
        for (index, line) in self.lines.iter_mut().enumerate() {
            let free = max_line_width - line.width;
            line.x = stroke / 2.0
                + match align {
                    TextAlign::Left | TextAlign::Justify => 0.0,
                    TextAlign::Center => free / 2.0,
                    TextAlign::Right => free,
                };
            line.top = top;
            line.baseline = top + line.ascent + shift;
            top += line.height;

            let text = &self.text;
            let spaces = text[line.text.clone()].matches(' ').count();
            let word_spacing = if justified && index < last && spaces > 0 {
                free / spaces as f32
            } else {
                0.0
            };
            let mut shift = line.x;
            for span in &mut self.spans[line.spans.clone()] {
                span.x += shift;
                let mut spaced = None;
                for glyph in &mut self.glyphs[span.glyphs.clone()] {
                    glyph.x += shift;
                    glyph.y += line.baseline;
                    let start = glyph.cluster.start;
                    if text.as_bytes().get(start) == Some(&b' ') && spaced != Some(start) {
                        spaced = Some(start);
                        shift += word_spacing;
                    }
                }
            }
        }
    }
}

/// Where and how to put the glyphs of a run.
struct Placement {
    chain: ChainId,
    lettering: Lettering,
    size: f32,
    letter_spacing: f32,
    x: f32,
    y: f32,
}

impl Placement {
    /// Adds the glyphs of a run and returns its width as PixiJS measures it: the larger of the advance width and the
    /// width of the ink.
    fn run(
        &self,
        fonts: &mut FontLibrary,
        text: &str,
        range: Range<usize>,
        glyphs: &mut Vec<PositionedGlyph>,
    ) -> f32 {
        let (mut pen, mut clusters) = (0.0, 0);
        let (mut ink_left, mut ink_right) = (f32::INFINITY, f32::NEG_INFINITY);
        let mut start = range.start;
        for piece in pieces(&text[range]) {
            let word = fonts.word(self.chain, self.lettering, piece);
            for glyph in &word.glyphs {
                let spaces = (clusters + glyph.cluster) as f32 * self.letter_spacing;
                glyphs.push(PositionedGlyph {
                    face: glyph.face,
                    weight: glyph.weight,
                    synthetic_bold: glyph.synthetic_bold,
                    synthetic_italic: glyph.synthetic_italic,
                    glyph_id: glyph.glyph_id,
                    optical: glyph.optical,
                    scale: glyph.scale,
                    x: self.x + pen + glyph.x * self.size + spaces,
                    y: self.y + glyph.y * self.size,
                    advance: glyph.advance * self.size,
                    cluster: start + glyph.start..start + glyph.end,
                });
            }
            if let Some((left, right)) = word.ink(self.size) {
                ink_left = ink_left.min(pen + left);
                ink_right = ink_right.max(pen + right);
            }
            pen += word.advance * self.size;
            clusters += word.clusters;
            start += piece.len();
        }
        let ink = (ink_right - ink_left).max(0.0);
        if pen > 0.0 {
            let spaces = clusters.saturating_sub(1) as f32 * self.letter_spacing;
            (pen + spaces).max(ink + spaces)
        } else {
            pen.max(ink)
        }
    }
}

/// Advance width of one line, which is what wrapping compares with the wrap width. Ignores tags.
pub fn measure_advance(
    fonts: &mut FontLibrary,
    text: &str,
    style: &TextStyle,
) -> Result<f32, TextError> {
    let chain = fonts.chain(style)?;
    let (size, spacing) = (letter_size(style.font_size), finite(style.letter_spacing));
    Ok(advance(fonts, chain, Lettering::new(style), text, size, spacing) as f32)
}

/// Advance width with the letter spaces between clusters. Text without an advance gets none, as upstream.
pub(crate) fn advance(
    fonts: &mut FontLibrary,
    chain: ChainId,
    lettering: Lettering,
    text: &str,
    size: f32,
    letter_spacing: f32,
) -> f64 {
    let (mut width, mut clusters) = (0.0, 0);
    for piece in pieces(text) {
        let word = fonts.word(chain, lettering, piece);
        width += f64::from(word.advance) * f64::from(size);
        clusters += word.clusters;
    }
    if width > 0.0 {
        width += clusters.saturating_sub(1) as f64 * f64::from(letter_spacing);
    }
    width
}

/// Visits the grapheme clusters of `text` with the distance from each to the next one in ems, kerning included.
pub(crate) fn advances(
    fonts: &mut FontLibrary,
    chain: ChainId,
    lettering: Lettering,
    text: &str,
    mut visit: impl FnMut(&str, f32),
) {
    /// Longer ligatures are divided evenly.
    const MAX_MEASURED: usize = 8;

    let mut glyphs: Vec<(usize, f32)> = Vec::new();
    let mut ligature: Vec<&str> = Vec::new();
    for piece in pieces(text) {
        let word = fonts.word(chain, lettering, piece);
        glyphs.clear();
        glyphs.extend(word.glyphs.iter().map(|glyph| (glyph.start, glyph.advance)));
        glyphs.sort_by_key(|(start, _)| *start);
        let mut glyphs = glyphs.iter().peekable();
        let mut graphemes = piece.grapheme_indices(true).peekable();
        while let Some((start, grapheme)) = graphemes.next() {
            // Everything up to the next cluster that has a glyph of its own.
            ligature.clear();
            ligature.push(grapheme);
            let mut end = start + grapheme.len();
            let mut advance = 0.0;
            while let Some((_, width)) = glyphs.next_if(|(start, _)| *start < end) {
                advance += width;
            }
            let next = glyphs.peek().map_or(piece.len(), |(start, _)| *start);
            while let Some((start, grapheme)) = graphemes.next_if(|(start, _)| *start < next) {
                ligature.push(grapheme);
                end = start + grapheme.len();
            }
            if ligature.len() > MAX_MEASURED {
                let part = advance / ligature.len() as f32;
                ligature.iter().for_each(|grapheme| visit(grapheme, part));
                continue;
            }
            for (index, grapheme) in ligature.iter().enumerate() {
                let rest =
                    &piece[end - ligature[index + 1..].iter().map(|g| g.len()).sum::<usize>()..end];
                let others = if rest.is_empty() {
                    0.0
                } else {
                    fonts.word(chain, lettering, rest).advance
                };
                visit(grapheme, advance - others);
                advance = others;
            }
        }
    }
}

/// Cuts text into parts that can be shaped on their own: words and single spaces. Fonts hardly ever connect them, and
/// Chrome shapes words on their own as well. Text that may have to be reordered stays whole.
pub(crate) fn pieces(text: &str) -> impl Iterator<Item = &str> {
    let is_ascii = text.is_ascii();
    let whole = !is_ascii && text.chars().any(may_reorder);
    let mut rest = text;
    std::iter::from_fn(move || {
        let end = if whole || rest.is_empty() {
            rest.len()
        } else if rest.starts_with(' ') {
            // A combining mark can sit on a space.
            rest.graphemes(true).next().map_or(1, str::len)
        } else if is_ascii {
            rest.find(' ').unwrap_or(rest.len())
        } else {
            end_of_word(rest)
        };
        let (piece, others) = rest.split_at(end);
        rest = others;
        (!piece.is_empty()).then_some(piece)
    })
}

/// Chrome also ends a word after a number that follows an ideograph or emoji, so "中7." is not kerned.
fn end_of_word(text: &str) -> usize {
    let (mut is_ideographic, mut is_number) = (false, false);
    let end = text.char_indices().find_map(|(at, c)| {
        let ends = is_number && matches!(c, '!'..='~' | '\u{2010}'..='\u{2027}');
        is_number = is_ideographic && c.is_ascii_digit();
        let is_end = c == ' ' || ends && !is_number;
        is_ideographic = is_number
            || matches!(c, '\u{2E80}'..='\u{312F}' | '\u{3190}'..='\u{9FFF}' | '\u{F900}'..='\u{FAFF}')
            || matches!(c, '\u{FE30}'..='\u{FE6F}' | '\u{FF00}'..='\u{FFEF}' | '\u{1F000}'..='\u{3FFFF}');
        is_end.then_some(at)
    });
    end.unwrap_or(text.len())
}

/// Right-to-left letters, and characters that change the direction.
pub(crate) fn may_reorder(c: char) -> bool {
    matches!(
        c,
        '\u{590}'..='\u{8FF}'
            | '\u{200F}'
            | '\u{202A}'..='\u{202E}'
            | '\u{2066}'..='\u{2069}'
            | '\u{FB1D}'..='\u{FDFF}'
            | '\u{FE70}'..='\u{FEFF}'
            | '\u{10800}'..='\u{10FFF}'
            | '\u{1E800}'..='\u{1EFFF}'
    )
}

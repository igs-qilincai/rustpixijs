// Ported from PixiJS v8.24.0: src/scene/text/utils/canvasTextSplit.ts and
// src/scene/text-bitmap/utils/bitmapTextSplit.ts
//! Cuts a text that was laid out into lines, words and characters, each of which becomes a node of its own.

use std::ops::Range;

#[cfg(feature = "text")]
use rpixi_core::math::Point;

use crate::style::{GradientArea, TextStyle};
#[cfg(feature = "bitmap-text")]
use crate::{bitmap_font::BitmapFace, bitmap_layout::BitmapTextLayout};
#[cfg(feature = "text")]
use crate::{
    error::TextError,
    font::{FontLibrary, Lettering},
    layout::{TextLayout, TextSpan, advances},
    paint::ImageBox,
    raster::rasterize,
    style::{TextAlign, finite, non_negative},
};

#[derive(Debug, Clone, PartialEq)]
pub struct SplitLine {
    /// Relative to the text.
    pub y: f32,
    /// Indices into [`TextSplit::words`]. A line can be empty.
    pub words: Range<usize>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SplitWord {
    /// Relative to the line.
    pub x: f32,
    /// Indices into [`TextSplit::chars`], at least one.
    pub chars: Range<usize>,
}

/// A grapheme cluster, which is laid out as a text of its own. There are none for spaces.
#[derive(Debug, Clone, PartialEq)]
pub struct SplitChar {
    /// Bytes of [`TextSplit::text`].
    pub text: Range<usize>,
    /// Number of its style in [`TextSplit::styles`].
    pub style: usize,
    /// Relative to the word.
    pub x: f32,
    /// Where the gradient of the whole text is.
    pub gradient_area: Option<GradientArea>,
}

/// The parts of a text. Keep it and update it, so that its memory is reused, and do so only when the text was laid out
/// again or its style changed.
///
/// Characters are in reading order. If only the style changed, their nodes can be used again, as in PixiJS.
#[derive(Debug, Clone, Default)]
pub struct TextSplit {
    pub text: String,
    pub lines: Vec<SplitLine>,
    pub words: Vec<SplitWord>,
    pub chars: Vec<SplitChar>,
    /// The style of the text, prepared for single characters. For tagged text, those of its runs.
    pub styles: Vec<TextStyle>,
}

impl TextSplit {
    pub fn char_text(&self, char: &SplitChar) -> &str {
        self.text.get(char.text.clone()).unwrap_or_default()
    }

    /// The style to lay out and draw a character with.
    pub fn char_style(&self, char: &SplitChar) -> TextStyle {
        let mut style = self.styles.get(char.style).cloned().unwrap_or_default();
        if char.gradient_area.is_some() {
            style.gradient_area = char.gradient_area;
        }
        style
    }

    fn clear(&mut self) {
        self.text.clear();
        self.lines.clear();
        self.words.clear();
        self.chars.clear();
        self.styles.clear();
    }

    /// Cuts a text at its spaces. `layout` has to be up to date.
    ///
    /// As in PixiJS, the characters of tagged text begin at the top of their line, whatever their size is.
    #[cfg(feature = "text")]
    pub fn update(
        &mut self,
        fonts: &mut FontLibrary,
        layout: &TextLayout,
    ) -> Result<(), TextError> {
        self.clear();
        self.text.push_str(&layout.text);
        let Some(base) = layout.base_style() else {
            return Ok(());
        };
        self.styles.extend(layout.styles().map(|style| {
            let mut style = style.clone();
            (style.align, style.trim) = (TextAlign::Left, false);
            if layout.is_tagged {
                // The lines are as high as they have to be.
                (style.word_wrap, style.line_height) = (false, 0.0);
                style.tag_styles = None;
            }
            style
        }));

        let trim = trim_offset(fonts, layout, base);
        let last = layout.lines.len().saturating_sub(1);
        let mut y = 0.0;
        for (index, line) in layout.lines.iter().enumerate() {
            let first_word = self.words.len();
            let free = layout.max_line_width - line.width;
            let mut x = match base.align {
                TextAlign::Left | TextAlign::Justify => 0.0,
                TextAlign::Center => free / 2.0,
                TextAlign::Right => free,
            };
            // Where the next word begins, if it has no character yet.
            let mut start = Some(x);
            for span in &layout.spans[line.spans.clone()] {
                let Some(style) = layout.style(span) else {
                    continue;
                };
                let chain = fonts.chain(style)?;
                let size = non_negative(style.font_size);
                let spacing = finite(style.letter_spacing);
                let gradient = Gradients::new(layout, span, style);
                let first_char = self.chars.len();
                let run_start = x;
                let (mut at, mut run_width) = (span.text.start, 0.0);
                let text = layout.span_text(span);
                advances(fonts, chain, Lettering::new(style), text, |text, ems| {
                    let range = at..at + text.len();
                    at = range.end;
                    let advance = ems * size;
                    run_width += advance;
                    if advance == 0.0 {
                        return;
                    }
                    if text == " " {
                        x += advance + spacing;
                        start = Some(x);
                        return;
                    }
                    if let Some(x) = start.take() {
                        let chars = self.chars.len()..self.chars.len();
                        self.words.push(SplitWord { x, chars });
                    }
                    if let Some(word) = self.words.last_mut() {
                        self.chars.push(SplitChar {
                            text: range,
                            style: span.style,
                            x: x - word.x,
                            gradient_area: gradient.area(x, run_start, y),
                        });
                        word.chars.end = self.chars.len();
                    }
                    x += advance + spacing;
                });
                gradient.finish(&mut self.chars[first_char..], run_width);
            }

            let words = first_word..self.words.len();
            let gaps = words.len().saturating_sub(1);
            if base.align == TextAlign::Justify && base.word_wrap && index < last && gaps > 0 {
                for (gap, word) in self.words[words.clone()].iter_mut().enumerate() {
                    word.x += gap as f32 * (free / gaps as f32);
                }
            }
            for word in &mut self.words[words.clone()] {
                word.x += trim.x;
            }
            self.lines.push(SplitLine {
                y: y + trim.y,
                words,
            });
            y += line.height;
        }
        Ok(())
    }

    /// Cuts a bitmap text at its spaces. `layout` has to be up to date for the same font and style.
    ///
    /// As in PixiJS, empty lines take no room.
    #[cfg(feature = "bitmap-text")]
    pub fn update_bitmap(
        &mut self,
        face: &BitmapFace,
        layout: &BitmapTextLayout,
        style: &TextStyle,
    ) {
        self.clear();
        self.styles.push(style.clone());
        let scale = layout.scale;
        let line_height = match crate::style::finite(style.line_height) {
            0.0 => face.metrics().line_height * scale,
            height => height,
        };
        for line in layout.lines.iter().filter(|line| !line.glyphs.is_empty()) {
            let first_word = self.words.len();
            let positions = &layout.glyphs[line.glyphs.clone()];
            let mut is_new = true;
            // Where the word is, as of several spaces only the first one ends a word.
            let mut start = positions[0].x * scale;
            let mut follows_space = false;
            for position in positions {
                let Some(glyph) = face.glyphs().get(position.glyph as usize) else {
                    continue;
                };
                if std::mem::take(&mut follows_space) {
                    start = position.x * scale;
                }
                if &*glyph.text == " " {
                    follows_space = !is_new;
                    is_new = true;
                    continue;
                }
                let at = self.chars.len();
                if std::mem::take(&mut is_new) {
                    self.words.push(SplitWord {
                        x: start,
                        chars: at..at,
                    });
                }
                let text = self.text.len();
                self.text.push_str(&glyph.text);
                self.chars.push(SplitChar {
                    text: text..self.text.len(),
                    style: 0,
                    x: position.x * scale - start,
                    gradient_area: None,
                });
                if let Some(word) = self.words.last_mut() {
                    word.chars.end = self.chars.len();
                }
            }
            self.lines.push(SplitLine {
                y: self.lines.len() as f32 * line_height,
                words: first_word..self.words.len(),
            });
        }
    }
}

/// How gradients run through the characters of a run.
#[cfg(feature = "text")]
struct Gradients {
    exist: bool,
    is_tagged: bool,
    /// Of the whole text or, if it is tagged, of the run. `None` if the gradients do not depend on it.
    size: Option<(f32, f32)>,
}

#[cfg(feature = "text")]
impl Gradients {
    fn new(layout: &TextLayout, span: &TextSpan, style: &TextStyle) -> Self {
        use rpixi_core::interface::{Paint, TextureSpace};

        let stroke = style.stroke.as_ref().map(|stroke| &stroke.fill.paint);
        let paints = [Some(&style.fill.paint), stroke];
        let (mut exist, mut is_local) = (false, false);
        for paint in paints.into_iter().flatten() {
            if let Paint::Gradient(gradient) = paint {
                exist = true;
                is_local |= gradient.options().space == TextureSpace::Local;
            }
        }
        let size = if layout.is_tagged {
            (0.0, span.height)
        } else {
            (layout.width, layout.height)
        };
        Self {
            exist,
            is_tagged: layout.is_tagged,
            size: is_local.then_some(size),
        }
    }

    /// For a character at `x` and `y`.
    fn area(&self, x: f32, run_start: f32, y: f32) -> Option<GradientArea> {
        let offset = if self.is_tagged {
            Point::new(run_start - x, 0.0)
        } else {
            Point::new(-x, -y)
        };
        let size = self.size;
        self.exist.then_some(GradientArea { offset, size })
    }

    /// Sets the width of a run, which is only known at its end.
    fn finish(&self, chars: &mut [SplitChar], run_width: f32) {
        if !self.is_tagged {
            return;
        }
        for char in chars {
            if let Some(size) = char
                .gradient_area
                .as_mut()
                .and_then(|area| area.size.as_mut())
            {
                size.0 = run_width;
            }
        }
    }
}

/// Moves trimmed text, so that what is drawn of it begins where its padding does.
#[cfg(feature = "text")]
fn trim_offset(fonts: &mut FontLibrary, layout: &TextLayout, style: &TextStyle) -> Point {
    if !style.trim {
        return Point::ZERO;
    }
    let image_of = |key: &_| rasterize(fonts, key).map(|image| ImageBox::from(&image));
    let padding = style.total_padding();
    layout
        .drawn_bounds(1.0, image_of)
        .map_or(Point::ZERO, |drawn| {
            Point::new(-(drawn.x + padding).max(0.0), -(drawn.y + padding).max(0.0))
        })
}

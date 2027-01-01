// Ported from PixiJS v8.24.0: src/scene/text-bitmap/utils/getBitmapTextLayout.ts, and the parts of AbstractBitmapTextPipe.ts
// and BitmapText.ts next to it that compute positions and bounds
//! Places the glyphs of bitmap fonts.

use std::ops::Range;

use rpixi_core::interface::Revision;
use rpixi_core::math::Point;
use rpixi_core::shapes::Rectangle;
use unicode_segmentation::UnicodeSegmentation;

use crate::bitmap_font::{BitmapFace, BitmapGlyph};
use crate::chars::{is_break_after, is_newline};
use crate::style::{TextAlign, TextStyle, WhiteSpace, finite, non_negative};

/// A glyph on a line, in the units of the font.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BitmapPosition {
    /// Number of the glyph in [`BitmapFace::glyphs`].
    pub glyph: u32,
    /// Where the pen is. Spaces are at the start of the line, because nobody sees them.
    pub x: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BitmapLine {
    pub width: f32,
    /// Indices into [`BitmapTextLayout::glyphs`].
    pub glyphs: Range<usize>,
    /// Indices into `BitmapTextLayout::spaces`.
    spaces: Range<usize>,
}

/// What to draw.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BitmapDraw<'a> {
    pub glyph: &'a BitmapGlyph,
    /// Number of the glyph.
    pub index: u32,
    /// Number of the page.
    pub page: usize,
    /// Where the image is on the page.
    pub frame: Rectangle,
    /// Top left corner of the image in the units of the font, rounded as in PixiJS.
    pub x: f32,
    pub y: f32,
}

/// The properties of a style that matter here.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Options {
    font_size: f32,
    letter_spacing: f32,
    line_height: f32,
    /// `None` if lines are not wrapped.
    wrap_width: Option<f32>,
    break_words: bool,
    white_space: WhiteSpace,
    align: TextAlign,
    keep_end: bool,
}

/// The lines and glyphs of a bitmap text, in the units of the font. Multiply them by `scale`.
///
/// Keep it and [`update`](Self::update) it, so that its memory is reused.
#[derive(Debug, Clone, Default)]
pub struct BitmapTextLayout {
    /// Of the widest line.
    pub width: f32,
    /// Sum of the line heights.
    pub height: f32,
    /// Font size of the text divided by that of the font.
    pub scale: f32,
    /// Where the first line begins.
    pub offset_y: f32,
    pub lines: Vec<BitmapLine>,
    pub glyphs: Vec<BitmapPosition>,
    /// For each line and space, the glyph after which justifying adds room.
    spaces: Vec<usize>,
    word: Vec<(u32, f64)>,
    source: String,
    made_for: Option<(Revision, Options)>,
}

impl BitmapTextLayout {
    /// Lays out `text` if it, the font or the style differ from the last time, and returns whether anything did.
    /// Characters that the font lacks are left out.
    pub fn update(&mut self, face: &BitmapFace, text: &str, style: &TextStyle) -> bool {
        self.lay_out(face, text, style, false)
    }

    /// Like [`update`](Self::update), but spaces at the end of a line count towards its width.
    pub fn update_untrimmed(&mut self, face: &BitmapFace, text: &str, style: &TextStyle) -> bool {
        self.lay_out(face, text, style, true)
    }

    fn lay_out(
        &mut self,
        face: &BitmapFace,
        text: &str,
        style: &TextStyle,
        keep_end: bool,
    ) -> bool {
        let options = Options {
            font_size: non_negative(style.font_size),
            letter_spacing: finite(style.letter_spacing),
            line_height: finite(style.line_height),
            wrap_width: style.word_wrap.then(|| non_negative(style.word_wrap_width)),
            break_words: style.break_words,
            white_space: style.white_space,
            align: style.align,
            keep_end,
        };
        let made_for = Some((face.id(), options));
        if self.made_for == made_for && self.source == text {
            return false;
        }
        self.made_for = made_for;
        self.source.clear();
        self.source.push_str(text);

        self.lines.clear();
        self.glyphs.clear();
        self.spaces.clear();
        self.word.clear();
        (self.width, self.height) = (0.0, 0.0);
        self.offset_y = face.metrics().base_line_offset;
        self.scale = options.font_size / face.metrics().size;
        if !(self.scale.is_finite() && self.scale > 0.0) {
            self.scale = 0.0;
            return true;
        }

        let source = std::mem::take(&mut self.source);
        let mut builder = Builder::new(self, face, options);
        for_each_character(&source, options.white_space, |text| builder.character(text));
        builder.end();
        self.source = source;
        self.align(options.align);
        true
    }

    fn align(&mut self, align: TextAlign) {
        // The last line stays as it is.
        let justified = self.lines.len().saturating_sub(1);
        for (index, line) in self.lines.iter().enumerate() {
            let glyphs = &mut self.glyphs[line.glyphs.clone()];
            let free = match align {
                TextAlign::Left => continue,
                TextAlign::Center => self.width / 2.0 - line.width / 2.0,
                TextAlign::Right => self.width - line.width,
                TextAlign::Justify => {
                    let spaces = &self.spaces[line.spaces.clone()];
                    if index < justified && !spaces.is_empty() {
                        let space = (self.width - line.width) / spaces.len() as f32;
                        for (count, start) in spaces.iter().enumerate() {
                            let end = spaces.get(count + 1).copied().unwrap_or(glyphs.len());
                            for glyph in glyphs.get_mut(*start..end).into_iter().flatten() {
                                glyph.x += (count + 1) as f32 * space;
                            }
                        }
                    }
                    continue;
                }
            };
            for glyph in glyphs {
                glyph.x += free;
            }
        }
    }

    /// The text of a line as it is drawn: without the characters that the font lacks.
    pub fn line_text<'a>(
        &self,
        face: &'a BitmapFace,
        line: &BitmapLine,
    ) -> impl Iterator<Item = &'a str> {
        let glyphs = self.glyphs[line.glyphs.clone()].iter();
        glyphs.filter_map(|glyph| Some(&*face.glyphs().get(glyph.glyph as usize)?.text))
    }

    /// Every image in the units of the font. Only for the face of the last update.
    pub fn draws<'a>(&'a self, face: &'a BitmapFace) -> impl Iterator<Item = BitmapDraw<'a>> {
        let line_height = self
            .made_for
            .map_or(0.0, |(_, options)| options.line_height);
        let metrics = face.metrics();
        let (font_height, line_height) = if line_height == 0.0 {
            (metrics.font_height, metrics.line_height)
        } else {
            (metrics.size, line_height / self.scale)
        };
        let mut shift = (line_height - font_height) / 2.0;
        if shift < metrics.base_line_offset {
            shift = 0.0;
        }
        let top = self.offset_y + shift;
        self.lines.iter().enumerate().flat_map(move |(row, line)| {
            let top = top + row as f32 * line_height;
            self.glyphs[line.glyphs.clone()]
                .iter()
                .filter_map(move |position| {
                    let glyph = face.glyphs().get(position.glyph as usize)?;
                    let (page, frame) = glyph.image?;
                    Some(BitmapDraw {
                        glyph,
                        index: position.glyph,
                        page,
                        frame,
                        x: (position.x + glyph.x_offset + 0.5).floor(),
                        y: (top + glyph.y_offset + 0.5).floor(),
                    })
                })
        })
    }

    fn size(&self, style: &TextStyle) -> (f32, f32) {
        let stroke = style.stroke_width();
        (
            self.width * self.scale + stroke,
            self.height * self.scale + stroke,
        )
    }

    /// Where the first line begins, in the units of the text. The images start from here after they were scaled.
    pub fn origin(&self, style: &TextStyle, anchor: Point) -> Point {
        let (width, height) = self.size(style);
        let padding = finite(style.padding) * self.scale;
        Point::new(
            -anchor.x * width - padding,
            -anchor.y * (height + self.offset_y * self.scale) - padding,
        )
    }

    /// The box of the text, in its units. Contains the stroke, but neither padding nor shadow.
    pub fn bounds(&self, style: &TextStyle, anchor: Point) -> Rectangle {
        let (width, height) = self.size(style);
        let top = -anchor.y * (height + self.offset_y * self.scale);
        Rectangle::new(-anchor.x * width, top, width, height)
    }
}

/// Visits the grapheme clusters of `text` after collapsing whitespace. As upstream, `\r\n` is a single one and no
/// newline.
fn for_each_character<'a>(text: &'a str, white_space: WhiteSpace, mut visit: impl FnMut(&'a str)) {
    let (collapse_spaces, collapse_newlines) = (
        white_space.collapses_spaces(),
        white_space.collapses_newlines(),
    );
    let mut after_space = collapse_spaces;
    for mut text in text.graphemes(true) {
        if matches!(text, "\n" | "\r") {
            if !collapse_newlines {
                after_space = collapse_spaces;
                visit(text);
                continue;
            }
            text = " ";
        }
        if collapse_spaces && text.starts_with([' ', '\t']) {
            if !after_space {
                visit(" ");
            }
            after_space = true;
        } else {
            after_space = false;
            visit(text);
        }
    }
}

/// What JavaScript counts as `\s`.
fn is_white_space(c: char) -> bool {
    (c.is_whitespace() && c != '\u{85}') || c == '\u{FEFF}'
}

struct Builder<'a> {
    out: &'a mut BitmapTextLayout,
    face: &'a BitmapFace,
    letter_spacing: f64,
    line_height: f64,
    wrap_width: Option<f64>,
    break_words: bool,
    collapse_spaces: bool,
    keep_end: bool,
    line_width: f64,
    word_width: f64,
    is_first_word: bool,
    previous: Option<u32>,
}

impl<'a> Builder<'a> {
    fn new(out: &'a mut BitmapTextLayout, face: &'a BitmapFace, options: Options) -> Self {
        let scale = f64::from(face.metrics().size) / f64::from(options.font_size);
        let line_height = match options.line_height {
            0.0 => f64::from(face.metrics().line_height),
            height => f64::from(height) * scale,
        };
        Self {
            out,
            face,
            letter_spacing: f64::from(options.letter_spacing) * scale,
            line_height,
            wrap_width: options.wrap_width.map(|width| f64::from(width) * scale),
            break_words: options.break_words,
            collapse_spaces: options.white_space.collapses_spaces(),
            keep_end: options.keep_end,
            line_width: 0.0,
            word_width: 0.0,
            is_first_word: true,
            previous: None,
        }
    }

    fn first_glyph(&self) -> usize {
        self.out.lines.last().map_or(0, |line| line.glyphs.end)
    }

    fn first_space(&self) -> usize {
        self.out.lines.last().map_or(0, |line| line.spaces.end)
    }

    fn overflows(&self, width: f64) -> bool {
        self.wrap_width
            .is_some_and(|limit| width - self.letter_spacing > limit)
    }

    /// Moves the word to the line.
    fn end_word(&mut self) {
        if !self.out.word.is_empty() || !self.collapse_spaces {
            self.is_first_word = false;
        }
        let start = self.line_width;
        for (glyph, x) in self.out.word.drain(..) {
            let x = (start + x) as f32;
            self.out.glyphs.push(BitmapPosition { glyph, x });
        }
        self.line_width += self.word_width;
        self.word_width = 0.0;
    }

    fn end_line(&mut self) {
        let (first_glyph, first_space) = (self.first_glyph(), self.first_space());
        if !self.keep_end {
            for position in self.out.glyphs[first_glyph..].iter().rev() {
                let glyph = &self.face.glyphs()[position.glyph as usize];
                if !glyph.text.starts_with([' ', '\t']) {
                    break;
                }
                // Upstream keeps the letter space after it.
                self.line_width -= f64::from(glyph.x_advance);
                if self.out.spaces.len() > first_space {
                    self.out.spaces.pop();
                }
            }
        }
        self.out.lines.push(BitmapLine {
            width: self.line_width as f32,
            glyphs: first_glyph..self.out.glyphs.len(),
            spaces: first_space..self.out.spaces.len(),
        });
        self.out.width = self.out.width.max(self.line_width as f32);
        self.line_width = 0.0;
        self.is_first_word = true;
    }

    fn break_before_word(&mut self) {
        if !self.is_first_word && self.overflows(self.line_width + self.word_width) {
            self.end_line();
        }
    }

    fn character(&mut self, text: &str) {
        let first = text.chars().next().unwrap_or_default();
        let found = self.face.find(text);
        let advance = found.map(|number| {
            let kerning = self
                .previous
                .map_or(0.0, |previous| self.face.kerning(previous, number));
            let glyph = &self.face.glyphs()[number as usize];
            let kerning = f64::from(kerning);
            (
                kerning,
                f64::from(glyph.x_advance) + kerning + self.letter_spacing,
            )
        });
        self.previous = found;

        if text.contains(is_white_space) {
            self.break_before_word();
            self.end_word();
            if text.len() == 1 && is_newline(first) {
                self.end_line();
            } else if let (Some(glyph), Some((_, width))) = (found, advance) {
                self.line_width += width;
                self.out.glyphs.push(BitmapPosition { glyph, x: 0.0 });
                self.out
                    .spaces
                    .push(self.out.glyphs.len() - self.first_glyph());
            }
        } else if let (Some(glyph), Some((kerning, width))) = (found, advance) {
            if self.break_words && self.overflows(self.word_width + width) {
                if !self.is_first_word {
                    self.end_line();
                }
                self.end_word();
                self.end_line();
            }
            self.out.word.push((glyph, self.word_width + kerning));
            self.word_width += width;
            if is_break_after(first) {
                self.break_before_word();
                self.end_word();
            }
        }
    }

    fn end(mut self) {
        self.break_before_word();
        self.end_word();
        self.end_line();
        self.out.height = (self.line_height * self.out.lines.len() as f64) as f32;
    }
}

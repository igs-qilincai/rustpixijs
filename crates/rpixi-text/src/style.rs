//! The part of a text style that affects layout and glyph shapes. Colors are left to the renderer.

/// Horizontal alignment of lines, relative to the widest line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TextAlign {
    #[default]
    Left,
    Center,
    Right,
    /// Widens U+0020 spaces on every line but the last. Needs `word_wrap`.
    Justify,
}

/// How whitespace in the source is treated. Only applies while `word_wrap` is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WhiteSpace {
    /// Collapses spaces, tabs and line breaks.
    Normal,
    /// Keeps everything.
    #[default]
    Pre,
    /// Collapses spaces and tabs, keeps line breaks.
    PreLine,
}

#[cfg(feature = "text")]
impl WhiteSpace {
    pub(crate) fn collapses_spaces(self) -> bool {
        self != Self::Pre
    }

    pub(crate) fn collapses_newlines(self) -> bool {
        self == Self::Normal
    }
}

/// Where a line may be broken.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LineBreak {
    /// PixiJS rules: at whitespace and after hyphens and dashes. CJK text has no break opportunity.
    #[default]
    Pixi,
    /// UAX #14: also between CJK characters, never before closing or after opening punctuation.
    Unicode,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum FontStyle {
    #[default]
    Normal,
    Italic,
    Oblique,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum LineJoin {
    #[default]
    Miter,
    Round,
    Bevel,
}

/// Outline centered on the glyph contour, as in Canvas 2D.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StrokeShape {
    pub width: f32,
    pub join: LineJoin,
    pub miter_limit: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TextStyle {
    /// Tried in order for every grapheme cluster, then every other loaded family.
    pub font_family: Vec<String>,
    pub font_size: f32,
    /// 1 to 1000; 400 is normal and 700 is bold.
    pub font_weight: u16,
    pub font_style: FontStyle,
    /// Pixels added between grapheme clusters.
    pub letter_spacing: f32,
    /// `0.0` uses the measured font height.
    pub line_height: f32,
    /// Pixels added between lines.
    pub leading: f32,
    pub align: TextAlign,
    pub word_wrap: bool,
    pub word_wrap_width: f32,
    /// Allows a word wider than the wrap width to be split between grapheme clusters.
    pub break_words: bool,
    pub white_space: WhiteSpace,
    pub line_break: LineBreak,
    pub stroke: Option<StrokeShape>,
}

impl Default for TextStyle {
    fn default() -> Self {
        Self {
            font_family: Vec::new(),
            font_size: 26.0,
            font_weight: 400,
            font_style: FontStyle::Normal,
            letter_spacing: 0.0,
            line_height: 0.0,
            leading: 0.0,
            align: TextAlign::Left,
            word_wrap: false,
            word_wrap_width: 100.0,
            break_words: false,
            white_space: WhiteSpace::Pre,
            line_break: LineBreak::Pixi,
            stroke: None,
        }
    }
}

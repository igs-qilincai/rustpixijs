// Ported from PixiJS v8.24.0: src/scene/text/TextStyle.ts
//! Everything that determines how a text looks.

use std::fmt;
use std::rc::Rc;

pub use rpixi_core::interface::{FillStyle, LineJoin, StrokeStyle};
use rpixi_core::interface::{Filter, Paint, Pattern};
use rpixi_core::math::Point;

/// Horizontal alignment of lines, relative to the widest line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum TextAlign {
    #[default]
    Left,
    Center,
    Right,
    /// Widens U+0020 spaces on every line but the last. Needs `word_wrap`.
    Justify,
}

/// How whitespace in the source is treated. Bitmap text and the line breaks of tagged text always honor it, other
/// text only while `word_wrap` is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum WhiteSpace {
    /// Collapses spaces, tabs and line breaks.
    Normal,
    /// Keeps everything.
    #[default]
    Pre,
    /// Collapses spaces and tabs, keeps line breaks.
    PreLine,
}

impl WhiteSpace {
    /// Whether several spaces become one, and those next to newlines none.
    pub const fn collapses_spaces(self) -> bool {
        !matches!(self, Self::Pre)
    }

    /// Whether newlines become spaces.
    pub const fn collapses_newlines(self) -> bool {
        matches!(self, Self::Normal)
    }
}

/// Where a line may be broken.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum LineBreak {
    /// PixiJS rules: at whitespace and after hyphens and dashes. CJK text has no break opportunity.
    #[default]
    Pixi,
    /// UAX #14: also between CJK characters, never before closing or after opening punctuation. Bitmap text ignores it.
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
pub enum FontVariant {
    #[default]
    Normal,
    /// Draws lowercase letters as small capitals.
    SmallCaps,
}

/// Which line of the font is put where the baseline of the text belongs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum TextBaseline {
    #[default]
    Alphabetic,
    Top,
    Hanging,
    Middle,
    Ideographic,
    Bottom,
}

/// A shadow behind the strokes and fills of a text.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DropShadow {
    pub color: [f32; 3],
    pub alpha: f32,
    /// Direction in radians, clockwise from the right.
    pub angle: f32,
    /// As `shadowBlur` of Canvas 2D: twice the standard deviation.
    ///
    /// The CPU does the blurring. In the browser, `-C target-feature=+simd128` saves about a fifth of the CPU time of texts
    /// with a stroke and a blurred shadow, but only if the profile of the application has `opt-level = 3`. With
    /// `opt-level = "z"` it changes nothing, even if this crate has another level.
    pub blur: f32,
    pub distance: f32,
}

impl Default for DropShadow {
    fn default() -> Self {
        Self {
            color: [0.0; 3],
            alpha: 1.0,
            angle: std::f32::consts::FRAC_PI_6,
            blur: 0.0,
            distance: 5.0,
        }
    }
}

impl DropShadow {
    /// From the text to its shadow.
    pub fn offset(&self) -> Point {
        let (sin, cos) = finite(self.angle).sin_cos();
        let distance = finite(self.distance);
        Point::new(cos * distance, sin * distance)
    }
}

/// Own rules for breaking words, in place of `CanvasTextMetrics.canBreakWords`, `canBreakChars` and `wordWrapSplit`.
/// Only text that is wrapped asks them, and bitmap text never does.
pub trait BreakRules {
    /// Whether a word wider than the wrap width may be split. Tagged text only asks `TextStyle::break_words`.
    fn can_break_word(&self, _word: &str, break_words: bool) -> bool {
        break_words
    }

    /// Whether a split word may end a line between two of its parts. `index` is the number of the part that the group
    /// of `part` starts with.
    fn can_break_between(&self, _part: &str, _next: &str, _word: &str, _index: usize) -> bool {
        true
    }

    /// The smallest parts a word can be split into. They have to make up the whole word. `None` stands for its
    /// grapheme clusters.
    fn split_word<'a>(&self, _word: &'a str) -> Option<Vec<&'a str>> {
        None
    }
}

/// Shared [`BreakRules`], compared by identity.
#[derive(Clone)]
pub struct CustomBreaks(pub Rc<dyn BreakRules>);

impl fmt::Debug for CustomBreaks {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("CustomBreaks")
    }
}

impl PartialEq for CustomBreaks {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

/// The box that local gradients span, in place of the one of the text. `SplitText` sets it, so that a gradient runs
/// through all of its characters.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct GradientArea {
    /// Top left corner, relative to the text.
    pub offset: Point,
    /// Width and height. `None` for those of the text.
    pub size: Option<(f32, f32)>,
}

/// How a text looks.
///
/// Numbers that are not finite count as zero, as do negative sizes.
#[derive(Debug, Clone)]
pub struct TextStyle {
    /// Tried in order for every grapheme cluster, then every other loaded family. Case does not matter, except for the
    /// names of bitmap fonts. See [`parse_font_families`] for lists in the syntax of CSS.
    pub font_family: Vec<String>,
    pub font_size: f32,
    /// 1 to 1000; 400 is normal and 700 is bold.
    pub font_weight: u16,
    pub font_style: FontStyle,
    pub font_variant: FontVariant,
    /// Pixels added between grapheme clusters.
    pub letter_spacing: f32,
    /// `0.0` uses the measured font height.
    pub line_height: f32,
    /// Pixels added between lines.
    pub leading: f32,
    pub align: TextAlign,
    pub text_baseline: TextBaseline,
    pub word_wrap: bool,
    pub word_wrap_width: f32,
    /// Allows a word wider than the wrap width to be split between grapheme clusters.
    pub break_words: bool,
    pub break_rules: Option<CustomBreaks>,
    pub white_space: WhiteSpace,
    pub line_break: LineBreak,
    /// Positions of textures and patterns are relative to the top left corner of the padding, in every space.
    pub fill: FillStyle,
    /// Drawn behind the fill. `alignment` and `pixel_line` have no effect.
    pub stroke: Option<StrokeStyle>,
    pub drop_shadow: Option<DropShadow>,
    /// Space around the text for what reaches out of its box. Does not count towards its size.
    pub padding: f32,
    /// Shrinks the box to the pixels that are drawn.
    pub trim: bool,
    /// Applied once to the finished picture of the text, which ends at its padding. When a filter changes, the text does
    /// not.
    ///
    /// The application of `rpixi` adds the padding that a `BlurFilter` needs. All other filters that reach further than the
    /// text need [`Filter::padding`], or a style with enough `padding`.
    pub filters: Option<Rc<[Filter]>>,
    /// Styles for parts of the text within tags such as `<name>…</name>`.
    pub tag_styles: Option<Rc<[(String, TagStyle)]>>,
    pub gradient_area: Option<GradientArea>,
}

impl Default for TextStyle {
    fn default() -> Self {
        Self {
            font_family: vec!["Arial".to_owned()],
            font_size: 26.0,
            font_weight: 400,
            font_style: FontStyle::Normal,
            font_variant: FontVariant::Normal,
            letter_spacing: 0.0,
            line_height: 0.0,
            leading: 0.0,
            align: TextAlign::Left,
            text_baseline: TextBaseline::Alphabetic,
            word_wrap: false,
            word_wrap_width: 100.0,
            break_words: false,
            break_rules: None,
            white_space: WhiteSpace::Pre,
            line_break: LineBreak::Pixi,
            fill: FillStyle {
                color: [0.0; 3],
                ..FillStyle::default()
            },
            stroke: None,
            drop_shadow: None,
            padding: 0.0,
            trim: false,
            filters: None,
            tag_styles: None,
            gradient_area: None,
        }
    }
}

/// What the text within a tag changes. Everything else stays as around it.
///
/// Only has the properties that can differ within a text.
#[derive(Debug, Clone, Default)]
pub struct TagStyle {
    pub font_family: Option<Vec<String>>,
    pub font_size: Option<f32>,
    pub font_weight: Option<u16>,
    pub font_style: Option<FontStyle>,
    pub font_variant: Option<FontVariant>,
    pub letter_spacing: Option<f32>,
    /// Only affects the box of local gradients. Lines are spaced by the style of the text.
    pub line_height: Option<f32>,
    pub text_baseline: Option<TextBaseline>,
    pub fill: Option<FillStyle>,
    /// `Some(None)` removes the stroke.
    pub stroke: Option<Option<StrokeStyle>>,
    /// `Some(None)` removes the shadow.
    pub drop_shadow: Option<Option<DropShadow>>,
}

/// What a new style means for a text that is already laid out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum StyleChange {
    None,
    /// Every glyph stays where it is, but the text has to be drawn again.
    Paint,
    Layout,
}

impl TextStyle {
    /// Overrides what `tag` has.
    pub fn apply(&mut self, tag: &TagStyle) {
        fn set<T: Clone>(target: &mut T, value: &Option<T>) {
            if let Some(value) = value {
                target.clone_from(value);
            }
        }
        set(&mut self.font_family, &tag.font_family);
        set(&mut self.font_size, &tag.font_size);
        set(&mut self.font_weight, &tag.font_weight);
        set(&mut self.font_style, &tag.font_style);
        set(&mut self.font_variant, &tag.font_variant);
        set(&mut self.letter_spacing, &tag.letter_spacing);
        set(&mut self.line_height, &tag.line_height);
        set(&mut self.text_baseline, &tag.text_baseline);
        set(&mut self.fill, &tag.fill);
        set(&mut self.stroke, &tag.stroke);
        set(&mut self.drop_shadow, &tag.drop_shadow);
    }

    /// The style for a tag of that name.
    pub fn tag_style(&self, name: &str) -> Option<&TagStyle> {
        let styles = self.tag_styles.as_deref()?;
        // As in a JavaScript object, the last of several with the same name counts.
        let found = styles.iter().rev().find(|(known, _)| known == name)?;
        Some(&found.1)
    }

    /// The padding that the picture of the text needs: `padding`, or that of the filters if it is larger.
    pub fn total_padding(&self) -> f32 {
        self.padding_with(|filter| filter.padding)
    }

    /// The same if `of` knows the padding of a filter.
    pub(crate) fn padding_with(&self, of: impl Fn(&Filter) -> f32) -> f32 {
        let filters = self.filters.iter().flat_map(|filters| filters.iter());
        let needed = filters.map(|filter| finite(of(filter))).sum();
        finite(self.padding).max(needed)
    }

    pub(crate) fn stroke_width(&self) -> f32 {
        stroke_width(self.stroke.as_ref())
    }

    /// Takes over everything but what [`StyleChange::Layout`] stands for.
    #[cfg(feature = "text")]
    pub(crate) fn copy_paint(&mut self, from: &Self) {
        self.fill.clone_from(&from.fill);
        self.stroke.clone_from(&from.stroke);
        self.drop_shadow = from.drop_shadow;
        self.padding = from.padding;
        self.trim = from.trim;
        self.filters.clone_from(&from.filters);
        self.tag_styles.clone_from(&from.tag_styles);
        self.gradient_area = from.gradient_area;
    }

    /// Compares with the style a text was laid out with.
    pub fn change_from(&self, previous: &Self) -> StyleChange {
        let same_layout = self.font_family == previous.font_family
            && self.font_size == previous.font_size
            && self.font_weight == previous.font_weight
            && self.font_style == previous.font_style
            && self.font_variant == previous.font_variant
            && self.letter_spacing == previous.letter_spacing
            && self.line_height == previous.line_height
            && self.leading == previous.leading
            && self.align == previous.align
            && self.text_baseline == previous.text_baseline
            && self.word_wrap == previous.word_wrap
            && self.word_wrap_width == previous.word_wrap_width
            && self.break_words == previous.break_words
            && self.break_rules == previous.break_rules
            && self.white_space == previous.white_space
            && self.line_break == previous.line_break
            && self.stroke_width() == previous.stroke_width()
            && distance(self.drop_shadow.as_ref()) == distance(previous.drop_shadow.as_ref());
        if !same_layout {
            return StyleChange::Layout;
        }
        let same_paint = same_fill(&self.fill, &previous.fill)
            && same_option(self.stroke.as_ref(), previous.stroke.as_ref(), same_stroke)
            && self.drop_shadow == previous.drop_shadow
            && self.padding == previous.padding
            && self.trim == previous.trim
            && same_option(self.filters.as_ref(), previous.filters.as_ref(), Rc::ptr_eq)
            && self.gradient_area == previous.gradient_area;
        let paint = if same_paint {
            StyleChange::None
        } else {
            StyleChange::Paint
        };
        paint.max(tag_change(
            self.tag_styles.as_ref(),
            previous.tag_styles.as_ref(),
        ))
    }
}

/// Gradients and patterns are equal if they are the same object, filters if they come from the same list.
impl PartialEq for TextStyle {
    fn eq(&self, other: &Self) -> bool {
        self.change_from(other) == StyleChange::None
    }
}

impl TagStyle {
    fn change_from(&self, previous: &Self) -> StyleChange {
        let width = |style: &Self| {
            let stroke = style.stroke.as_ref();
            stroke.map(|stroke| stroke_width(stroke.as_ref()))
        };
        let same_layout = self.font_family == previous.font_family
            && self.font_size == previous.font_size
            && self.font_weight == previous.font_weight
            && self.font_style == previous.font_style
            && self.font_variant == previous.font_variant
            && self.letter_spacing == previous.letter_spacing
            && self.line_height == previous.line_height
            && self.text_baseline == previous.text_baseline
            && width(self) == width(previous);
        let same_strokes = |a: &Option<StrokeStyle>, b: &Option<StrokeStyle>| {
            same_option(a.as_ref(), b.as_ref(), same_stroke)
        };
        if !same_layout {
            StyleChange::Layout
        } else if same_option(self.fill.as_ref(), previous.fill.as_ref(), same_fill)
            && same_option(self.stroke.as_ref(), previous.stroke.as_ref(), same_strokes)
            && self.drop_shadow == previous.drop_shadow
        {
            StyleChange::None
        } else {
            StyleChange::Paint
        }
    }
}

impl PartialEq for TagStyle {
    fn eq(&self, other: &Self) -> bool {
        self.change_from(other) == StyleChange::None
    }
}

type TagStyles = Rc<[(String, TagStyle)]>;

fn tag_change(styles: Option<&TagStyles>, previous: Option<&TagStyles>) -> StyleChange {
    let (Some(styles), Some(previous)) = (styles, previous) else {
        return if styles.is_none() && previous.is_none() {
            StyleChange::None
        } else {
            StyleChange::Layout
        };
    };
    if Rc::ptr_eq(styles, previous) {
        return StyleChange::None;
    }
    if styles.len() != previous.len() {
        return StyleChange::Layout;
    }
    let pairs = styles.iter().zip(previous.iter());
    pairs
        .map(|((name, style), (previous_name, previous))| {
            if name == previous_name {
                style.change_from(previous)
            } else {
                StyleChange::Layout
            }
        })
        .max()
        .unwrap_or(StyleChange::None)
}

/// Splits a list such as `Arial, 'Times New Roman', serif`. Nothing stands for the generic families, so that a text
/// falls back to the other loaded fonts, unless a font is loaded under such a name.
pub fn parse_font_families(list: &str) -> Vec<String> {
    let names = list.split(',').map(unquote);
    names
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
        .collect()
}

pub(crate) fn unquote(name: &str) -> &str {
    name.trim().trim_matches(['"', '\''])
}

pub(crate) fn finite(value: f32) -> f32 {
    if value.is_finite() { value } else { 0.0 }
}

pub(crate) fn non_negative(value: f32) -> f32 {
    finite(value).max(0.0)
}

/// Size of the letters for a font size. Chrome cuts off what is smaller than 1/100 pixel. Do not apply this twice: 17.3
/// has no exact `f32` and becomes 17.29.
#[cfg(feature = "text")]
pub(crate) fn letter_size(font_size: f32) -> f32 {
    let size = non_negative(font_size);
    let cut = (size * 100.0).floor() / 100.0;
    if cut.is_finite() { cut } else { size }
}

pub(crate) fn stroke_width(stroke: Option<&StrokeStyle>) -> f32 {
    stroke.map_or(0.0, |stroke| non_negative(stroke.width))
}

fn distance(shadow: Option<&DropShadow>) -> Option<f32> {
    shadow.map(|shadow| shadow.distance)
}

fn same_option<T: ?Sized>(a: Option<&T>, b: Option<&T>, same: impl FnOnce(&T, &T) -> bool) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => same(a, b),
        _ => false,
    }
}

fn same_pattern(a: &Pattern, b: &Pattern) -> bool {
    a.texture.same_as(&b.texture)
        && a.repetition == b.repetition
        && a.transform == b.transform
        && a.space == b.space
}

pub(crate) fn same_fill(a: &FillStyle, b: &FillStyle) -> bool {
    let same_paint = match (&a.paint, &b.paint) {
        (Paint::Solid, Paint::Solid) => true,
        (
            Paint::Texture {
                texture,
                matrix,
                space,
            },
            Paint::Texture {
                texture: other,
                matrix: other_matrix,
                space: other_space,
            },
        ) => texture.same_as(other) && matrix == other_matrix && space == other_space,
        (Paint::Gradient(a), Paint::Gradient(b)) => a.id() == b.id(),
        (Paint::Pattern(a), Paint::Pattern(b)) => Rc::ptr_eq(a, b) || same_pattern(a, b),
        _ => false,
    };
    a.color == b.color && a.alpha == b.alpha && same_paint
}

pub(crate) fn same_stroke(a: &StrokeStyle, b: &StrokeStyle) -> bool {
    same_fill(&a.fill, &b.fill)
        && a.width == b.width
        && a.join == b.join
        && a.cap == b.cap
        && a.miter_limit == b.miter_limit
        && a.alignment == b.alignment
        && a.pixel_line == b.pixel_line
}

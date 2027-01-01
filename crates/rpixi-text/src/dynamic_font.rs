// Ported from PixiJS v8.24.0: src/scene/text-bitmap/DynamicBitmapFont.ts, src/scene/text-bitmap/BitmapFontManager.ts and
// src/scene/text-bitmap/utils/resolveCharacters.ts
//! Bitmap fonts made from vector fonts while the program runs: which glyphs they need, where these are on the pages, and
//! what is drawn there.

use rpixi_core::interface::{Gradient, Paint};
use rpixi_core::shapes::Rectangle;

#[cfg(feature = "distance-fields")]
use crate::bitmap_font::DistanceField;
use crate::bitmap_font::{BitmapFace, BitmapGlyph, BitmapMetrics};
use crate::error::TextError;
use crate::font::{FontLibrary, Lettering};
use crate::layout::{TextLayout, advance, layout_text};
use crate::paint::{GlyphDraw, GlyphPart, ResolvedGradient};
use crate::style::{
    FillStyle, FontStyle, FontVariant, TextStyle, finite, letter_size, non_negative,
};
use unicode_segmentation::UnicodeSegmentation;

/// Font size that the glyphs are measured at, and drawn at unless the font is for one size.
const BASE_SIZE: f32 = 100.0;

/// Pages are not larger than this, in pixels.
const MAX_PAGE: u32 = 8192;

/// Characters that never have an image.
const BLANK: [&str; 4] = ["\n", "\r", "\t", " "];

/// The letters and digits of `BitmapFontManager.ALPHANUMERIC`, and a space.
pub const ALPHANUMERIC: [CharacterSet<'static>; 4] = [
    CharacterSet::Range('a', 'z'),
    CharacterSet::Range('A', 'Z'),
    CharacterSet::Range('0', '9'),
    CharacterSet::Each(" "),
];

/// Characters for [`resolve_characters`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CharacterSet<'a> {
    /// Every character of a string.
    Each(&'a str),
    /// From the first to the last one.
    Range(char, char),
}

/// Every character of `sets`. An error if a range is the wrong way round, or if there is none.
pub fn resolve_characters(sets: &[CharacterSet<'_>]) -> Result<String, TextError> {
    let mut all = String::new();
    for set in sets {
        match *set {
            CharacterSet::Each(text) => all.push_str(text),
            CharacterSet::Range(first, last) if first <= last => all.extend(first..=last),
            CharacterSet::Range(first, last) => {
                return Err(TextError::InvalidCharacters(format!(
                    "{first:?} comes after {last:?}"
                )));
            }
        }
    }
    if all.is_empty() {
        return Err(TextError::InvalidCharacters("there are none".to_owned()));
    }
    Ok(all)
}

/// How a [`DynamicBitmapFont`] is made.
#[derive(Debug, Clone, PartialEq)]
pub struct DynamicFontOptions {
    /// Leaves the letters where they are without kerning, which saves measuring every pair of them.
    pub skip_kerning: bool,
    /// Pixels per unit.
    pub resolution: f32,
    /// Empty space around each glyph. Strokes and shadows get theirs in addition.
    pub padding: f32,
    /// Width and height of the pages, in units. The next power of two is used.
    pub page_size: u32,
    /// Draws white letters, which take the color of the text. `None` does so if the style is white and has neither stroke
    /// nor a colored shadow.
    pub is_tintable: Option<bool>,
    /// Makes images that stay sharp at every size. PixiJS can only load such fonts. Only the fill is drawn, and without
    /// emoji.
    #[cfg(feature = "distance-fields")]
    pub distance_field: Option<DistanceField>,
}

impl Default for DynamicFontOptions {
    fn default() -> Self {
        Self {
            skip_kerning: false,
            resolution: 1.0,
            padding: 4.0,
            page_size: 512,
            is_tintable: None,
            #[cfg(feature = "distance-fields")]
            distance_field: None,
        }
    }
}

/// A glyph that has to be drawn on a page.
#[derive(Debug, Clone)]
pub struct GlyphCell {
    /// Number of the glyph in [`BitmapFace::glyphs`].
    pub glyph: u32,
    /// Number of the page.
    pub page: usize,
    /// The part of the page that belongs to the glyph, in pixels. May be larger than the page if the glyph is.
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
    /// The glyph, placed relative to the page.
    pub layout: TextLayout,
    pub(crate) resolution: f32,
}

impl GlyphCell {
    /// Every image in the order it has to be drawn. The offset of the shadow is not included, and counts in units of the
    /// page. Only what is drawn first casts a shadow.
    pub fn draws(&self) -> impl Iterator<Item = GlyphDraw<'_>> {
        self.layout.draws(self.resolution).filter(|draw| {
            let has_stroke = draw.style.stroke_width() > 0.0;
            !(draw.is_shadow && has_stroke && draw.part == GlyphPart::Fill)
        })
    }
}

/// A gradient of a cell in units of its page. As in PixiJS, it is the same one for the whole page, so one in local space
/// is only a pixel large.
pub fn page_gradient(gradient: &Gradient) -> ResolvedGradient {
    ResolvedGradient::new(gradient, *gradient.kind())
}

/// A bitmap font that gets its glyphs when a text needs them.
#[derive(Debug, Clone)]
pub struct DynamicBitmapFont {
    face: BitmapFace,
    /// At the size that is measured.
    style: TextStyle,
    options: DynamicFontOptions,
    /// Height and width of the pages in pixels.
    page_pixels: u32,
    page_count: usize,
    /// Where the next glyph goes, in units of the page.
    x: f64,
    y: f64,
    row_height: f64,
}

impl DynamicBitmapFont {
    /// A font for texts of every size. It is drawn at 100 pixels, and stroke and shadow in proportion to the size of
    /// `style`.
    pub fn for_all_sizes(
        fonts: &mut FontLibrary,
        style: &TextStyle,
        options: DynamicFontOptions,
    ) -> Result<Self, TextError> {
        let mut scaled = style.clone();
        let scale = finite(BASE_SIZE / non_negative(style.font_size));
        if let Some(stroke) = &mut scaled.stroke {
            stroke.width *= scale;
        }
        if let Some(shadow) = &mut scaled.drop_shadow {
            shadow.blur *= scale;
            shadow.distance *= scale;
        }
        Self::create(fonts, scaled, BASE_SIZE, options)
    }

    /// A font that is drawn at the size of `style`, as by `BitmapFont.install`.
    pub fn for_size(
        fonts: &mut FontLibrary,
        style: &TextStyle,
        options: DynamicFontOptions,
    ) -> Result<Self, TextError> {
        Self::create(fonts, style.clone(), non_negative(style.font_size), options)
    }

    fn create(
        fonts: &mut FontLibrary,
        mut style: TextStyle,
        rendered_size: f32,
        mut options: DynamicFontOptions,
    ) -> Result<Self, TextError> {
        let is_tintable = options.is_tintable.unwrap_or_else(|| can_use_tint(&style));
        if is_tintable {
            style.fill = FillStyle {
                color: [1.0; 3],
                ..FillStyle::default()
            };
        }
        // The shadow is that of the first thing that is drawn, so it is as translucent.
        let has_stroke = style.stroke_width() > 0.0;
        let caster = match &style.stroke {
            Some(stroke) if has_stroke => &stroke.fill,
            _ => &style.fill,
        };
        if let Some(shadow) = &mut style.drop_shadow
            && matches!(caster.paint, Paint::Solid)
        {
            shadow.alpha *= caster.alpha.clamp(0.0, 1.0);
        }
        style.font_size = BASE_SIZE;
        style.word_wrap = false;
        style.tag_styles = None;
        #[cfg(feature = "distance-fields")]
        if let Some(field) = &mut options.distance_field {
            field.range = non_negative(field.range).max(1.0);
            style.stroke = None;
            style.drop_shadow = None;
            options.padding = options.padding.max((field.range / 2.0).ceil() + 1.0);
        }
        options.padding = non_negative(options.padding);
        options.resolution = match non_negative(options.resolution) {
            0.0 => 1.0,
            resolution => resolution,
        };
        let pixels = options.page_size as f32 * options.resolution;
        let page_pixels = (pixels - 1e-6).ceil().clamp(1.0, MAX_PAGE as f32) as u32;

        let chain = fonts.chain(&style)?;
        let font_height = fonts
            .metrics(chain, Lettering::new(&style), BASE_SIZE)
            .font_size;
        let line_height = [finite(style.line_height), font_height, BASE_SIZE];
        let metrics = BitmapMetrics {
            rendered_size,
            font_height,
            line_height: line_height
                .into_iter()
                .find(|height| *height != 0.0)
                .unwrap_or(BASE_SIZE),
            #[cfg(feature = "distance-fields")]
            distance_field: options.distance_field,
            is_tintable,
            ..BitmapMetrics::new(BASE_SIZE)
        };
        Ok(Self {
            face: BitmapFace::new(metrics),
            style,
            options,
            page_pixels: page_pixels.next_power_of_two(),
            page_count: 0,
            x: 0.0,
            y: 0.0,
            row_height: 0.0,
        })
    }

    pub fn face(&self) -> &BitmapFace {
        &self.face
    }

    /// Whether its letters are white, and have neither stroke nor shadow.
    pub(crate) fn has_one_color(&self) -> bool {
        self.face.metrics().is_tintable
            && self.style.stroke_width() == 0.0
            && self.style.drop_shadow.is_none()
    }

    pub fn page_count(&self) -> usize {
        self.page_count
    }

    /// Width and height of every page in pixels.
    pub fn page_pixels(&self) -> u32 {
        self.page_pixels
    }

    /// Pixels of a page per unit of the face, for its texture.
    pub fn page_resolution(&self) -> f32 {
        self.options.resolution * self.scale()
    }

    /// Units of a page per unit of the face.
    fn scale(&self) -> f32 {
        self.face.metrics().rendered_size / BASE_SIZE
    }

    /// An em in units of the face, as measured at the size of the drawing.
    fn drawn_em(&self) -> f32 {
        finite(letter_size(self.face.metrics().rendered_size) / self.scale())
    }

    /// Adds the characters of `text` that the font does not have yet, and returns what has to be drawn for them.
    pub fn ensure_characters(
        &mut self,
        fonts: &mut FontLibrary,
        text: &str,
    ) -> Result<Vec<GlyphCell>, TextError> {
        let known = self.face.glyphs().len();
        let mut cells = Vec::new();
        for character in text.graphemes(true) {
            if self.face.find(character).is_none() {
                self.add(fonts, character, &mut cells)?;
            }
        }
        if !self.options.skip_kerning && self.face.glyphs().len() > known {
            self.add_kerning(fonts, known)?;
        }
        Ok(cells)
    }

    fn add(
        &mut self,
        fonts: &mut FontLibrary,
        character: &str,
        cells: &mut Vec<GlyphCell>,
    ) -> Result<(), TextError> {
        let scale = self.scale();
        let stroke = self.style.stroke_width();
        let shadow = self.style.drop_shadow.as_ref();
        let padding =
            self.options.padding + shadow.map_or(0.0, |shadow| finite(shadow.distance)) + stroke;

        let chain = fonts.chain(&self.style)?;
        let chain = fonts.at_font_size(chain, self.face.metrics().rendered_size);
        let lettering = self.lettering();
        let x_advance = advance(fonts, chain, lettering, character, self.drawn_em(), 0.0) as f32;
        let measured = layout_text(fonts, character, &self.style)?;
        let (width, height) = self.cell_size(fonts, character, measured.lines.len())?;
        let (width, height) = (
            width + f64::from(padding) * 2.0,
            height + f64::from(padding) * 2.0,
        );

        let is_blank = BLANK.contains(&character);
        if self.page_count == 0 {
            self.page_count = 1;
        }
        if !is_blank {
            self.row_height = self.row_height.max(height).ceil();
        }
        let page_size = f64::from(self.page_pixels) / f64::from(self.options.resolution);
        if self.x + width > page_size {
            self.y += self.row_height;
            self.row_height = height;
            self.x = 0.0;
            if self.y + self.row_height > page_size {
                self.page_count += 1;
                self.y = 0.0;
                // Upstream forgets the height of this glyph. If it is the only one before a blank that does not fit next
                // to it, the next glyph would be drawn over it.
                self.row_height = if is_blank { 0.0 } else { height.ceil() };
            }
        }

        let page = self.page_count - 1;
        let offset = finite(-padding / scale);
        let unit = |value: f64| finite((value / f64::from(scale)) as f32);
        let frame = Rectangle::new(unit(self.x), unit(self.y), unit(width), unit(height));
        let glyph = self.face.insert(BitmapGlyph {
            text: character.into(),
            image: (!is_blank && scale > 0.0).then_some((page, frame)),
            x_offset: offset,
            y_offset: offset,
            x_advance,
        });
        if is_blank || scale <= 0.0 {
            return Ok(());
        }

        // Now at the size that it is drawn at. The stroke keeps its width.
        let style = TextStyle {
            font_size: self.face.metrics().rendered_size,
            ..self.style.clone()
        };
        let mut layout = layout_text(fonts, character, &style)?;
        if let Some(line) = layout.lines.first() {
            let descent = measured.font_metrics.descent * scale;
            let stroke = stroke * scale / 2.0;
            let x = self.x as f32 + padding + stroke - line.x;
            let y = self.y as f32 + padding - stroke + measured.height * scale - descent;
            let y = y - line.baseline;
            layout.move_by(x, y);
        }
        let resolution = f64::from(self.options.resolution);
        let start = |value: f64| (value * resolution) as u32;
        let (x, y) = (start(self.x), start(self.y));
        let end = |value: f64| (value * resolution).ceil() as u32;
        cells.push(GlyphCell {
            glyph,
            page,
            x,
            y,
            width: end(self.x + width).saturating_sub(x).min(MAX_PAGE),
            height: end(self.y + height).saturating_sub(y).min(MAX_PAGE),
            layout,
            resolution: self.options.resolution,
        });
        self.x += width.ceil();
        Ok(())
    }

    /// Width and height that PixiJS gives a character, without padding. They have the rounding errors of Chrome, because
    /// these can make a cell a pixel larger and so move all later ones.
    fn cell_size(
        &self,
        fonts: &mut FontLibrary,
        character: &str,
        lines: usize,
    ) -> Result<(f64, f64), TextError> {
        let style = &self.style;
        let scale = f64::from(self.face.metrics().rendered_size) / f64::from(BASE_SIZE);
        let stroke = f64::from(style.stroke_width());
        let shadow = style.drop_shadow.as_ref();
        let shadow = shadow.map_or(0.0, |shadow| f64::from(finite(shadow.distance)));

        let chain = fonts.chain(style)?;
        let lettering = Lettering::new(style);
        let text_width = if lines == 1 {
            // Chrome rounds advances, but not the extent of what is drawn.
            let width = advance(fonts, chain, lettering, character, BASE_SIZE, 0.0);
            let width = (width * 65536.0).round() / 65536.0;
            let ink = fonts.word(chain, lettering, character).ink(BASE_SIZE);
            ink.map_or(width, |(left, right)| {
                width.max(f64::from(right) - f64::from(left))
            })
        } else {
            0.0
        };
        // Italics need more room, so that they do not overlap.
        let room = if style.font_style == FontStyle::Italic {
            2.0
        } else {
            1.0
        };
        let width = (room * ((text_width + stroke + shadow) * scale)).ceil();

        let metrics = fonts.metrics(chain, lettering, BASE_SIZE);
        let font_height = f64::from(metrics.ascent) + f64::from(metrics.descent);
        let line_height = match finite(style.line_height) {
            0.0 => font_height,
            height => f64::from(height),
        };
        let other_lines =
            lines.saturating_sub(1) as f64 * (line_height + f64::from(finite(style.leading)));
        let height = line_height.max(font_height + stroke) + other_lines + shadow;
        Ok((width, height * scale))
    }

    /// Advances are measured at the size of the drawing, which matters for small capitals and fonts that differ by size. As
    /// upstream, without letter spacing: texts that differ in it share the font.
    fn lettering(&self) -> Lettering {
        Lettering::new(&TextStyle {
            font_size: self.face.metrics().rendered_size,
            font_variant: self.style.font_variant,
            ..TextStyle::default()
        })
    }

    /// Measures each new glyph before every other one.
    fn add_kerning(&mut self, fonts: &mut FontLibrary, known: usize) -> Result<(), TextError> {
        let chain = fonts.chain(&self.style)?;
        let chain = fonts.at_font_size(chain, self.face.metrics().rendered_size);
        let lettering = self.lettering();
        let texts: Vec<Box<str>> = self
            .face
            .glyphs()
            .iter()
            .map(|glyph| glyph.text.clone())
            .collect();
        let size = letter_size(self.face.metrics().rendered_size);
        let kerning = fonts.pair_kerning(chain, lettering, size, &texts, known);
        let em = self.drawn_em();
        for (first, second, amount) in kerning {
            // Upstream also uses it for the two in reverse order, unless that is measured later.
            self.face.set_kerning(second, first, amount * em);
            self.face.set_kerning(first, second, amount * em);
        }
        Ok(())
    }
}

/// Whether the letters can be white and take their color later.
fn can_use_tint(style: &TextStyle) -> bool {
    let is_black = |color: [f32; 3]| color == [0.0; 3];
    style.stroke.is_none()
        && style
            .drop_shadow
            .as_ref()
            .is_none_or(|shadow| is_black(shadow.color))
        && matches!(style.fill.paint, Paint::Solid)
        && style.fill.color == [1.0; 3]
}

/// What decides which font a bitmap text gets if none is installed under the name of its family.
#[derive(Debug, Clone)]
pub struct DynamicFontKey {
    /// Everything counts if the font has colors of its own.
    style: TextStyle,
    kind: KeyKind,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum KeyKind {
    Tinted,
    Gradient,
    Whole,
}

impl DynamicFontKey {
    pub fn new(style: &TextStyle) -> Self {
        Self {
            style: style.clone(),
            kind: Self::kind_of(style),
        }
    }

    /// Whether a text with this style uses the font.
    pub fn matches(&self, style: &TextStyle) -> bool {
        self.kind == Self::kind_of(style)
            && match self.kind {
                KeyKind::Whole => self.style == *style,
                KeyKind::Tinted => self.has_same_letters(style),
                // As upstream, shadows do not count here.
                KeyKind::Gradient => {
                    let fill = FillStyle {
                        color: style.fill.color,
                        alpha: style.fill.alpha,
                        ..self.style.fill.clone()
                    };
                    self.has_same_letters(style) && crate::style::same_fill(&fill, &style.fill)
                }
            }
    }

    /// Makes the font. Texts of other sizes use it as well, if they have neither stroke nor shadow.
    pub fn create(&self, fonts: &mut FontLibrary) -> Result<DynamicBitmapFont, TextError> {
        let style = TextStyle {
            line_height: 0.0,
            ..self.style.clone()
        };
        let options = DynamicFontOptions {
            is_tintable: Some(self.kind == KeyKind::Tinted),
            ..DynamicFontOptions::default()
        };
        DynamicBitmapFont::for_all_sizes(fonts, &style, options)
    }

    fn kind_of(style: &TextStyle) -> KeyKind {
        let is_solid = matches!(style.fill.paint, Paint::Solid);
        let has_stroke = style.stroke.is_some();
        if !is_solid && !has_stroke {
            KeyKind::Gradient
        } else if has_stroke || style.drop_shadow.is_some() {
            KeyKind::Whole
        } else {
            KeyKind::Tinted
        }
    }

    fn has_same_letters(&self, style: &TextStyle) -> bool {
        let letters = |style: &TextStyle| -> (FontStyle, FontVariant, u16) {
            (style.font_style, style.font_variant, style.font_weight)
        };
        self.style.font_family == style.font_family && letters(&self.style) == letters(style)
    }
}

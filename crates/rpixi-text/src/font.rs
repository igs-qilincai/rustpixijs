//! Fonts loaded from bytes, font matching and shaping. System fonts are never consulted.

use std::cmp::Reverse;
use std::collections::{BTreeMap, HashMap};
use std::ops::Range;
use std::sync::Arc;

use cosmic_text::{
    Align, Attrs, AttrsList, Ellipsize, Family, FeatureTag, Font, FontFeatures, FontSystem,
    Hinting, LayoutLine, ShapeBuffer, ShapeLine, Shaping, Wrap, fontdb,
};
use read_fonts::TableProvider;
use read_fonts::types::Tag;
use rpixi_core::interface::SharedResource;
use swash::scale::ScaleContext;
use swash::text::Codepoint;
use swash::zeno::{Bounds, Vector, Verb};
use unicode_segmentation::UnicodeSegmentation;

use crate::chars::is_break_after;
use crate::color_layers;
use crate::error::TextError;
use crate::layout::{PositionedGlyph, may_reorder};
use crate::raster::imitate_styles;
use crate::style::{
    FontStyle, FontVariant, TextBaseline, TextStyle, finite, letter_size, non_negative, unquote,
};
use crate::variations::{Variations, made_space, unit_scaler};

/// Makes cosmic-text set a line from left to right, whatever its first letter is.
const LEFT_TO_RIGHT_MARK: &str = "\u{200E}";

/// Glyphs PixiJS measures to obtain the height of a font.
const METRICS_STRING: &str = "|ÉqÅM";

/// Size of small capitals without a feature of the font. Chrome rounds the product to whole pixels.
const SMALL_CAPS_SCALE: f32 = 0.7;

/// Sizes of small capitals with words of their own, for each font.
const CACHED_SCALES: usize = 8;

/// Words that are kept for each font, twice: those used since the last clean-up, and those from before it.
const CACHED_WORDS: usize = 2048;

/// The same for their glyphs, because text without spaces is a single word.
const CACHED_GLYPHS: usize = 32_768;

/// Length in bytes from which a word is divided.
const PIECE_LENGTH: usize = 4096;

/// How many combinations of families, weight and style may be added until all words are dropped.
const CACHED_CHAINS: usize = 128;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct FaceId(u32);

/// Overrides for what the font file says about itself.
#[derive(Debug, Clone, Default)]
pub struct FontDescriptor {
    pub family: Option<String>,
    pub weight: Option<u16>,
    pub style: Option<FontStyle>,
}

/// Extent of the font above and below the baseline, measured from glyph outlines.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct FontMetrics {
    pub ascent: f32,
    pub descent: f32,
    pub font_size: f32,
}

struct Face {
    db_id: fontdb::ID,
    /// Weight recorded in the file, which cosmic-text matches against.
    file_weight: u16,
    /// Unique name that makes cosmic-text pick exactly this face.
    alias: Arc<str>,
    family: String,
    min_weight: u16,
    max_weight: u16,
    style: FontStyle,
    is_color: bool,
}

/// A face chosen for a style, with the effects needed to imitate what the face lacks.
#[derive(Clone)]
pub struct ResolvedFace {
    pub id: FaceId,
    pub weight: u16,
    pub synthetic_bold: bool,
    pub synthetic_italic: bool,
    pub(crate) font: Arc<Font>,
    /// Position in the font file.
    index: u32,
    alias: Arc<str>,
    is_color: bool,
}

/// A glyph of a word, in ems.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ShapedGlyph {
    pub face: FaceId,
    pub weight: u16,
    pub synthetic_bold: bool,
    pub synthetic_italic: bool,
    pub glyph_id: u16,
    pub x: f32,
    pub y: f32,
    pub advance: f32,
    /// Size relative to that of the text.
    pub scale: f32,
    /// Bytes of the word.
    pub start: usize,
    pub end: usize,
    pub runs_to_the_left: bool,
    /// How many clusters are to the left of it, for letter spacing.
    pub cluster: usize,
}

/// A piece of text with its glyphs, in ems and therefore good for every size.
#[derive(Debug, Default)]
pub(crate) struct Word {
    /// In visual order.
    pub glyphs: Vec<ShapedGlyph>,
    pub advance: f32,
    pub clusters: usize,
    /// Left and right edge of the outlines.
    outlines: Option<(f32, f32)>,
    /// Position of each color glyph, and its left and right edge relative to that.
    color_glyphs: Vec<[f32; 3]>,
}

impl Word {
    /// Left and right edge of what is drawn at `size`. Chrome extends each color glyph to whole pixels.
    pub fn ink(&self, size: f32) -> Option<(f32, f32)> {
        let outlines = self
            .outlines
            .map(|(left, right)| (left * size, right * size));
        let color_glyphs = self.color_glyphs.iter().map(|[x, left, right]| {
            let x = x * size;
            (x + (left * size).floor(), x + (right * size).ceil())
        });
        let edges = outlines.into_iter().chain(color_glyphs);
        edges.reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))
    }
}

/// Words by their text. Forgets those that were not used for a while, so that a counter cannot fill the memory.
#[derive(Default)]
struct WordCache {
    recent: HashMap<Box<str>, Word>,
    old: HashMap<Box<str>, Word>,
    /// Number of glyphs in `recent`.
    glyphs: usize,
}

/// How the letters of a word are treated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Lettering {
    /// Letter spacing prevents ligatures.
    pub spaced: bool,
    /// Size of small capitals relative to the others, as bits.
    small_caps: Option<u32>,
}

impl Lettering {
    pub fn new(style: &TextStyle) -> Self {
        Self {
            spaced: finite(style.letter_spacing) != 0.0,
            small_caps: (style.font_variant == FontVariant::SmallCaps).then(|| {
                let size = (non_negative(style.font_size) * SMALL_CAPS_SCALE).round();
                finite(size / letter_size(style.font_size)).to_bits()
            }),
        }
    }
}

/// The faces for a style with everything that is known about them.
struct Chain {
    families: Vec<String>,
    weight: u16,
    style: FontStyle,
    faces: Vec<ResolvedFace>,
    /// For a size of 1.
    metrics: FontMetrics,
    baselines: Baselines,
    words: Words,
}

/// Caches for every [`Lettering`].
#[derive(Default)]
struct Words {
    plain: [WordCache; 2],
    small_caps: Vec<(u32, [WordCache; 2])>,
}

impl Words {
    fn cache(&mut self, lettering: Lettering) -> &mut WordCache {
        let caches = match lettering.small_caps {
            None => &mut self.plain,
            Some(scale) => {
                let known = self
                    .small_caps
                    .iter()
                    .position(|(known, _)| *known == scale);
                let index = known.unwrap_or_else(|| {
                    if self.small_caps.len() >= CACHED_SCALES {
                        self.small_caps.remove(0);
                    }
                    self.small_caps.push((scale, Default::default()));
                    self.small_caps.len() - 1
                });
                &mut self.small_caps[index].1
            }
        };
        &mut caches[usize::from(lettering.spaced)]
    }
}

/// Number of a chain. Valid until the library changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ChainId(usize);

/// Heights above the alphabetic baseline, in ems.
#[derive(Debug, Clone, Copy, Default)]
struct Baselines {
    em_top: f32,
    ascent: f32,
    descent: f32,
    /// Only if the font says where it is.
    ideographic: Option<f32>,
}

/// How many bands [`GlyphProfile`] has, from half an em below the baseline to one and a half above.
pub(crate) const BANDS: usize = 32;

/// How far a glyph reaches to the left and right at different heights, in ems, y up.
#[derive(Debug, Clone)]
pub(crate) struct GlyphProfile {
    pub left: f32,
    pub right: f32,
    pub top: f32,
    pub bottom: f32,
    /// What is further up or down counts towards the first and last band. Empty bands have no extent.
    pub bands: [(f32, f32); BANDS],
}

/// Bounds of a glyph relative to its origin, in ems, y up.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct InkBounds {
    pub min_x: f32,
    pub min_y: f32,
    pub max_x: f32,
    pub max_y: f32,
    pub is_color: bool,
}

/// What an outline depends on, apart from its size.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct OutlineKey {
    face: FaceId,
    weight: u16,
    glyph: u16,
    is_bold: bool,
    is_italic: bool,
}

pub struct FontLibrary {
    system: FontSystem,
    faces: BTreeMap<FaceId, Face>,
    next_id: u32,
    shape_line: Option<ShapeLine>,
    shape_buffer: ShapeBuffer,
    laid_out: Vec<LayoutLine>,
    chains: Vec<Chain>,
    pub(crate) scale_context: ScaleContext,
    ink_bounds: HashMap<OutlineKey, Option<InkBounds>>,
    profiles: HashMap<OutlineKey, Option<GlyphProfile>>,
    version: u64,
}

/// Views find the fonts of an application there. Adding and removing faces lets those that used them run again.
impl SharedResource for FontLibrary {
    fn version(&self) -> u64 {
        self.version
    }
}

impl Default for FontLibrary {
    fn default() -> Self {
        Self::new()
    }
}

impl FontLibrary {
    pub fn new() -> Self {
        Self {
            // The fixed locale keeps results independent of the machine.
            system: FontSystem::new_with_locale_and_db("en-US".to_owned(), fontdb::Database::new()),
            faces: BTreeMap::new(),
            next_id: 0,
            shape_line: None,
            shape_buffer: ShapeBuffer::default(),
            laid_out: Vec::new(),
            chains: Vec::new(),
            scale_context: ScaleContext::new(),
            ink_bounds: HashMap::new(),
            profiles: HashMap::new(),
            version: 0,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.faces.is_empty()
    }

    /// Adds every face of a TTF, OTF or TTC file. A weight in `descriptor` applies to static faces
    /// only.
    ///
    /// Damaged fonts are harmless, but one that was made for it can take all memory when text is laid out with it. Do not
    /// load fonts that strangers can supply.
    pub fn add(
        &mut self,
        data: Vec<u8>,
        descriptor: &FontDescriptor,
    ) -> Result<Vec<FaceId>, TextError> {
        match data.get(..4) {
            Some(b"wOFF") => return Err(TextError::CompressedFont("WOFF")),
            Some(b"wOF2") => return Err(TextError::CompressedFont("WOFF2")),
            _ => {}
        }

        let mut parsed = fontdb::Database::new();
        parsed.load_font_source(fontdb::Source::Binary(Arc::new(data)));

        let mut added = Vec::new();
        for info in parsed.faces() {
            let id = FaceId(self.next_id);
            self.next_id += 1;

            let alias: Arc<str> = format!("rpixi-face-{}", id.0).into();
            let family = descriptor
                .family
                .clone()
                .or_else(|| info.families.first().map(|f| f.0.clone()))
                .unwrap_or_else(|| info.post_script_name.clone());
            let file_style = match info.style {
                fontdb::Style::Normal => FontStyle::Normal,
                fontdb::Style::Italic => FontStyle::Italic,
                fontdb::Style::Oblique => FontStyle::Oblique,
            };

            let mut pinned = info.clone();
            pinned.families = vec![(alias.to_string(), fontdb::Language::English_UnitedStates)];
            let db_id = self.system.db_mut().push_face_info(pinned);
            let Some(font) = self.system.get_font(db_id, info.weight) else {
                self.system.db_mut().remove_face(db_id);
                continue;
            };

            let swash = font.as_swash();
            // What OpenType allows. Browsers refuse other fonts as well, and sizes would not be finite numbers.
            if !(16..=16384).contains(&swash.metrics(&[]).units_per_em) {
                self.system.db_mut().remove_face(db_id);
                continue;
            }
            // cosmic-text panics when a character maps to a glyph id above 16 bits.
            if swash.table(CHARACTER_MAP).is_some_and(maps_beyond_u16) {
                self.system.db_mut().remove_face(db_id);
                continue;
            }
            let axis = swash.variations().find_by_tag(WEIGHT_AXIS);
            let static_weight = descriptor.weight.unwrap_or(info.weight.0);
            let (min_weight, max_weight) = axis.map_or((static_weight, static_weight), |axis| {
                let (min, max) = (axis.min_value() as u16, axis.max_value() as u16);
                (min.min(max), max.max(min))
            });
            let is_color = [b"COLR", b"CBDT", b"sbix"]
                .iter()
                .any(|tag| swash.table(swash::Tag::from_be_bytes(**tag)).is_some());

            self.faces.insert(
                id,
                Face {
                    db_id,
                    file_weight: info.weight.0,
                    alias,
                    family,
                    min_weight,
                    max_weight,
                    style: descriptor.style.unwrap_or(file_style),
                    is_color,
                },
            );
            added.push(id);
        }

        if added.is_empty() {
            return Err(TextError::InvalidFont);
        }
        self.chains.clear();
        self.version += 1;
        Ok(added)
    }

    /// Frees the memory of the face as well. Nothing changes for the others and for text that uses them.
    pub fn remove(&mut self, id: FaceId) {
        let Some(face) = self.faces.remove(&id) else {
            return;
        };
        self.chains.clear();
        self.version += 1;
        self.ink_bounds.retain(|key, _| key.face != id);
        self.profiles.retain(|key, _| key.face != id);
        // cosmic-text never closes fonts, so it has to start again. Moving the database keeps its ids.
        let empty = FontSystem::new_with_locale_and_db(String::new(), fontdb::Database::new());
        let (locale, mut db) = std::mem::replace(&mut self.system, empty).into_locale_and_db();
        db.remove_face(face.db_id);
        self.system = FontSystem::new_with_locale_and_db(locale, db);
    }

    /// Faces to try for a style: the best match in each requested family, then in every other one.
    pub fn resolve(&mut self, style: &TextStyle) -> Result<Vec<ResolvedFace>, TextError> {
        let mut families: Vec<&str> = Vec::new();
        let requested = style.font_family.iter().map(|name| unquote(name));
        for name in requested.chain(self.faces.values().map(|face| face.family.as_str())) {
            if !families
                .iter()
                .any(|known| known.eq_ignore_ascii_case(name))
            {
                families.push(name);
            }
        }

        let mut chain = Vec::new();
        for family in families {
            let best = self
                .faces
                .iter()
                .filter(|(_, face)| face.family.eq_ignore_ascii_case(family))
                .min_by_key(|(id, face)| {
                    let weight = weight_distance(style.font_weight, face);
                    (style_distance(style.font_style, face.style), weight, **id)
                });
            let Some((&id, face)) = best else { continue };
            let index = self.face_index(id).unwrap_or(0);

            let is_variable = face.min_weight != face.max_weight;
            let weight = style.font_weight.clamp(face.min_weight, face.max_weight);
            let load_weight = if is_variable {
                weight
            } else {
                face.file_weight
            };
            let Some(font) = self
                .system
                .get_font(face.db_id, fontdb::Weight(load_weight))
            else {
                continue;
            };
            chain.push(ResolvedFace {
                id,
                weight: load_weight,
                synthetic_bold: style.font_weight >= 600 && weight < 600 && !face.is_color,
                synthetic_italic: style.font_style != FontStyle::Normal
                    && face.style == FontStyle::Normal,
                font,
                index,
                alias: face.alias.clone(),
                is_color: face.is_color,
            });
        }

        if chain.is_empty() {
            return Err(TextError::NoFonts);
        }
        Ok(chain)
    }

    /// The faces for a style, ready to shape words with.
    pub(crate) fn chain(&mut self, style: &TextStyle) -> Result<ChainId, TextError> {
        let known = self.chains.iter().position(|chain| {
            chain.weight == style.font_weight
                && chain.style == style.font_style
                && chain.families == style.font_family
        });
        if let Some(known) = known {
            return Ok(ChainId(known));
        }

        let faces = self.resolve(style)?;
        if self.chains.len() % CACHED_CHAINS == CACHED_CHAINS - 1 {
            // The words are what takes memory. Numbers must stay valid.
            for chain in &mut self.chains {
                chain.words = Default::default();
            }
        }
        let baselines = faces.first().map(baselines).unwrap_or_default();
        let id = ChainId(self.chains.len());
        self.chains.push(Chain {
            families: style.font_family.clone(),
            weight: style.font_weight,
            style: style.font_style,
            faces,
            metrics: FontMetrics::default(),
            baselines,
            words: Default::default(),
        });
        let metrics = self.measure_font(id);
        self.chains[id.0].metrics = metrics;
        Ok(id)
    }

    fn measure_font(&mut self, chain: ChainId) -> FontMetrics {
        let faces = std::mem::take(&mut self.chains[chain.0].faces);
        let word = self.shape(METRICS_STRING, &faces, false, 1.0);
        self.chains[chain.0].faces = faces;
        let mut metrics = FontMetrics::default();
        for glyph in &word.glyphs {
            if let Some(ink) = self.ink_bounds(glyph) {
                metrics.ascent = metrics.ascent.max(ink.max_y);
                metrics.descent = metrics.descent.max(-ink.min_y);
            }
        }
        metrics.font_size = metrics.ascent + metrics.descent;
        // PixiJS does the same for a font that draws nothing for the sample glyphs.
        if metrics.font_size == 0.0 {
            metrics.ascent = 1.0;
            metrics.font_size = 1.0;
        }
        metrics
    }

    pub(crate) fn metrics(&self, chain: ChainId, size: f32) -> FontMetrics {
        let Some(chain) = self.chains.get(chain.0) else {
            return FontMetrics::default();
        };
        FontMetrics {
            ascent: chain.metrics.ascent * size,
            descent: chain.metrics.descent * size,
            font_size: chain.metrics.font_size * size,
        }
    }

    /// Distance from `baseline` down to the alphabetic baseline, as in Chrome.
    pub(crate) fn baseline_offset(&self, chain: ChainId, baseline: TextBaseline, size: f32) -> f32 {
        let Some(chain) = self.chains.get(chain.0) else {
            return 0.0;
        };
        let lines = chain.baselines;
        match baseline {
            TextBaseline::Alphabetic => 0.0,
            TextBaseline::Top => lines.em_top * size,
            TextBaseline::Middle => (lines.em_top - 0.5) * size,
            TextBaseline::Bottom => (lines.em_top - 1.0) * size,
            TextBaseline::Hanging => (lines.ascent * size).round() * 0.8,
            TextBaseline::Ideographic => match lines.ideographic {
                Some(height) => height * size,
                None => -(lines.descent * size).round(),
            },
        }
    }

    /// Shapes text without line breaks in it, or returns what is known from the last time.
    pub(crate) fn word(&mut self, chain: ChainId, lettering: Lettering, text: &str) -> &Word {
        static NOTHING: Word = Word {
            glyphs: Vec::new(),
            advance: 0.0,
            clusters: 0,
            outlines: None,
            color_glyphs: Vec::new(),
        };
        let Some(known) = self.chains.get_mut(chain.0) else {
            return &NOTHING;
        };
        if !known.words.cache(lettering).recent.contains_key(text) {
            let word = match known.words.cache(lettering).old.remove_entry(text) {
                Some(known) => known,
                None => {
                    let faces = std::mem::take(&mut known.faces);
                    let word = self.shape_word(text, &faces, lettering);
                    if let Some(known) = self.chains.get_mut(chain.0) {
                        known.faces = faces;
                    }
                    (text.into(), word)
                }
            };
            let words = self.chains[chain.0].words.cache(lettering);
            if words.recent.len() >= CACHED_WORDS || words.glyphs >= CACHED_GLYPHS {
                std::mem::swap(&mut words.recent, &mut words.old);
                words.recent.clear();
                words.glyphs = 0;
            }
            words.glyphs += word.1.glyphs.len();
            words.recent.insert(word.0, word.1);
        }
        let words = self.chains[chain.0].words.cache(lettering);
        words.recent.get(text).unwrap_or(&NOTHING)
    }

    /// By how many ems each pair of `texts` is narrower or wider than its parts, unless it is the same. The first one is
    /// from `known` on, the second one any. Chrome shapes what is between ordinary spaces on its own.
    #[cfg(feature = "bitmap-text")]
    pub(crate) fn pair_kerning(
        &mut self,
        chain: ChainId,
        lettering: Lettering,
        texts: &[Box<str>],
        known: usize,
    ) -> Vec<(u32, u32, f32)> {
        let widths: Vec<Option<f32>> = texts
            .iter()
            .map(|text| {
                let connects = !sanitize(text).contains(' ');
                connects.then(|| self.word(chain, lettering, text).advance)
            })
            .collect();
        let Some(faces) = self.chains.get_mut(chain.0) else {
            return Vec::new();
        };
        let faces = std::mem::take(&mut faces.faces);
        let mut found = Vec::new();
        let mut pair = String::new();
        for (first, first_width) in widths.iter().enumerate().skip(known) {
            for (second, second_width) in widths.iter().enumerate() {
                let (Some(a), Some(b)) = (first_width, second_width) else {
                    continue;
                };
                // There can be thousands of them, and fonts do not kern them with each other.
                if is_ideograph(&texts[first]) && is_ideograph(&texts[second]) {
                    continue;
                }
                pair.clear();
                pair.push_str(&texts[first]);
                pair.push_str(&texts[second]);
                let amount = self.shape_letters(&pair, &faces, lettering).advance - (a + b);
                if amount.abs() > 1e-5 {
                    found.push((first as u32, second as u32, amount));
                }
            }
        }
        self.chains[chain.0].faces = faces;
        found
    }

    fn shape_letters(&mut self, text: &str, faces: &[ResolvedFace], lettering: Lettering) -> Word {
        if text.len() <= PIECE_LENGTH || text.contains(may_reorder) {
            return self.shape_piece(text, faces, lettering);
        }
        let mut word = Word::default();
        let mut start = 0;
        while start < text.len() {
            let piece = first_piece(&text[start..]);
            let mut shaped = self.shape_piece(piece, faces, lettering);
            for glyph in &mut shaped.glyphs {
                glyph.x += word.advance;
                glyph.start += start;
                glyph.end += start;
            }
            word.advance += shaped.advance;
            word.glyphs.append(&mut shaped.glyphs);
            start += piece.len();
        }
        word
    }

    fn shape_piece(&mut self, text: &str, faces: &[ResolvedFace], lettering: Lettering) -> Word {
        match lettering.small_caps {
            Some(scale) if text.contains(char::is_lowercase) => {
                self.shape_small_caps(text, faces, lettering.spaced, f32::from_bits(scale))
            }
            _ => self.shape(text, faces, lettering.spaced, 1.0),
        }
    }

    fn shape_word(&mut self, text: &str, faces: &[ResolvedFace], lettering: Lettering) -> Word {
        let mut word = self.shape_letters(text, faces, lettering);

        let starts: Vec<usize> = text
            .grapheme_indices(true)
            .map(|cluster| cluster.0)
            .collect();
        let cluster_of = |byte: usize| starts.partition_point(|start| *start <= byte);
        let mut previous = word.glyphs.first().map(|glyph| cluster_of(glyph.start));
        let mut count = 0;
        for glyph in &mut word.glyphs {
            let cluster = Some(cluster_of(glyph.start));
            if cluster != previous {
                count += 1;
                previous = cluster;
            }
            glyph.cluster = count;
        }
        word.clusters = starts.len();

        for glyph in &word.glyphs {
            let Some(ink) = self.ink_bounds(glyph) else {
                continue;
            };
            let (left, right) = (ink.min_x * glyph.scale, ink.max_x * glyph.scale);
            if ink.is_color {
                word.color_glyphs.push([glyph.x, left, right]);
                continue;
            }
            let (min, max) = word.outlines.unwrap_or((f32::INFINITY, f32::NEG_INFINITY));
            word.outlines = Some((min.min(glyph.x + left), max.max(glyph.x + right)));
        }
        word
    }

    /// Draws lowercase letters as smaller capitals, which Chrome does for fonts without the feature for it.
    fn shape_small_caps(
        &mut self,
        text: &str,
        faces: &[ResolvedFace],
        spaced: bool,
        scale: f32,
    ) -> Word {
        let mut word = Word::default();
        let mut start = 0;
        while let Some(first) = text[start..].graphemes(true).next() {
            let is_small = |cluster: &str| cluster.contains(char::is_lowercase);
            let small = is_small(first);
            let same = text[start..]
                .graphemes(true)
                .take_while(|next| is_small(next) == small);
            let end = start + same.map(str::len).sum::<usize>();
            let part = &text[start..end];
            let mut shaped = if small {
                self.shape(&part.to_uppercase(), faces, spaced, scale)
            } else {
                self.shape(part, faces, spaced, 1.0)
            };
            for glyph in &mut shaped.glyphs {
                glyph.x += word.advance;
                if small {
                    let original = uppercase_origin(part, glyph.start);
                    glyph.start = original.start;
                    glyph.end = original.end;
                }
                glyph.start += start;
                glyph.end += start;
            }
            word.advance += shaped.advance;
            word.glyphs.append(&mut shaped.glyphs);
            start = end;
        }
        word
    }

    /// Shapes one line without wrapping, in ems. `scale` is the size of the letters.
    fn shape(&mut self, text: &str, chain: &[ResolvedFace], spaced: bool, scale: f32) -> Word {
        let mut word = Word::default();
        let Some(first) = chain.first().filter(|_| !text.is_empty()) else {
            return word;
        };
        let mut text = sanitize(text);
        // Canvas 2D sets every line from left to right. cosmic-text goes by the first letter instead, and loses numbers in
        // front of right-to-left letters.
        let mark = if text.contains(may_reorder) {
            LEFT_TO_RIGHT_MARK
        } else {
            ""
        };
        text.insert_str(0, mark);

        let mut features = FontFeatures::new();
        if spaced {
            features.disable(FeatureTag::STANDARD_LIGATURES);
            features.disable(FeatureTag::CONTEXTUAL_LIGATURES);
        }
        let attrs = |index: usize| {
            let face = &chain[index];
            let db_id = self.faces.get(&face.id).map(|f| f.db_id);
            let info = db_id.and_then(|id| self.system.db().face(id));
            Attrs::new()
                .family(Family::Name(&face.alias))
                .weight(fontdb::Weight(face.weight))
                .style(info.map_or(fontdb::Style::Normal, |i| i.style))
                .stretch(info.map_or(fontdb::Stretch::Normal, |i| i.stretch))
                .font_features(features.clone())
                .metadata(index)
        };

        let items = itemize(&text, chain);
        let mut spans = AttrsList::new(&attrs(0));
        for (range, index) in &items {
            if *index != 0 {
                spans.add_span(range.clone(), &attrs(*index));
            }
        }

        let line = match &mut self.shape_line {
            Some(line) => {
                line.build(&mut self.system, &text, &spans, Shaping::Advanced, 1);
                line
            }
            none => {
                let line = ShapeLine::new(&mut self.system, &text, &spans, Shaping::Advanced, 1);
                none.insert(line)
            }
        };
        self.laid_out.clear();
        line.layout_to_buffer(
            &mut self.shape_buffer,
            1.0,
            None,
            Wrap::None,
            Ellipsize::None,
            Some(Align::Left),
            &mut self.laid_out,
            None,
            Hinting::Disabled,
        );

        // Within a word, cosmic-text puts parts from different faces side by side from left to right.
        for line in &mut self.laid_out {
            for run in line.glyphs.chunk_by_mut(|a, b| a.level == b.level) {
                if run[0].level.is_rtl() && !run.is_sorted_by_key(|glyph| Reverse(glyph.start)) {
                    let mut x = run[0].x;
                    run.sort_by_key(|glyph| Reverse(glyph.start));
                    for glyph in run {
                        glyph.x = x;
                        x += glyph.w;
                    }
                }
            }
        }

        let glyphs = self.laid_out.iter().flat_map(|line| &line.glyphs);
        for glyph in glyphs.filter(|glyph| glyph.end > mark.len()) {
            let resolved = chain.get(glyph.metadata).unwrap_or(first);
            // cosmic-text substitutes a face on its own when the chosen one lacks a glyph.
            let face = self
                .faces
                .iter()
                .find(|(_, face)| face.db_id == glyph.font_id)
                .map_or(resolved.id, |(id, _)| *id);
            word.advance += glyph.w * scale;
            word.glyphs.push(ShapedGlyph {
                face,
                weight: glyph.font_weight.0,
                synthetic_bold: resolved.synthetic_bold,
                synthetic_italic: resolved.synthetic_italic,
                glyph_id: glyph.glyph_id,
                x: (glyph.x + glyph.x_offset) * scale,
                y: (glyph.y - glyph.y_offset) * scale,
                advance: glyph.w * scale,
                scale,
                start: glyph.start.saturating_sub(mark.len()),
                end: glyph.end - mark.len(),
                runs_to_the_left: glyph.level.is_rtl(),
                cluster: 0,
            });
        }
        if scale > 0.0 {
            self.add_fractions(&mut word, &text[mark.len()..], scale);
        }
        let mut kept = Vec::new();
        for pair in items.windows(2) {
            let (before, after) = (&text[pair[0].0.clone()], &text[pair[1].0.clone()]);
            let kerning = self.kept_kerning(before, after, &chain[pair[0].1], spaced) * scale;
            if kerning != 0.0 {
                kept.push((pair[1].0.start - mark.len(), kerning));
            }
        }
        if !kept.is_empty() {
            let mut moved = 0.0;
            for at in 0..word.glyphs.len() {
                let next = word.glyphs.get(at + 1).map(|next| next.start);
                let glyph = &mut word.glyphs[at];
                glyph.x += moved;
                let border = next.filter(|next| *next == glyph.end);
                let found =
                    border.and_then(|at| kept.binary_search_by_key(&at, |kept| kept.0).ok());
                if let Some(found) = found {
                    glyph.advance += kept[found].1;
                    moved += kept[found].1;
                }
            }
            word.advance += moved;
        }
        word
    }

    /// Chrome shapes a text in one face and then replaces what this lacks. So the glyph in front of a letter keeps its
    /// kerning with it, even if the marks of the letter take it to another face.
    fn kept_kerning(
        &mut self,
        before: &str,
        after: &str,
        face: &ResolvedFace,
        spaced: bool,
    ) -> f32 {
        let last = before.graphemes(true).next_back().unwrap_or_default();
        let next = after.graphemes(true).next().unwrap_or_default();
        let mut chars = next.chars();
        let Some(letter) = chars.next() else {
            return 0.0;
        };
        let has_marks = chars.any(|c| !is_ignorable(c)) && !wants_color(next);
        if !has_marks || face.font.as_swash().charmap().map(letter) == 0 {
            return 0.0;
        }
        let pair = format!("{last}{letter}");
        let mut width = |text: &str| {
            let word = self.shape(text, std::slice::from_ref(face), spaced, 1.0);
            word.advance
        };
        width(&pair) - width(last) - width(&pair[last.len()..])
    }

    /// Adds what shaping rounds off in variable fonts and in spaces that it makes itself. Needs the glyphs from left to
    /// right.
    fn add_fractions(&mut self, word: &mut Word, text: &str, scale: f32) {
        let has_other_spaces = text.contains(is_other_space);
        let borders = borders(text);
        let mut moved = 0.0;
        for run in word
            .glyphs
            .chunk_by_mut(|a, b| (a.face, a.weight) == (b.face, b.weight))
        {
            let (face, weight) = (run[0].face, run[0].weight);
            let index = self.face_index(face).unwrap_or_default();
            let font = self.font(face, weight);
            let upem = font
                .as_ref()
                .map_or(1.0, |font| f32::from(font.metrics().units_per_em));
            let variations = font
                .as_ref()
                .and_then(|font| Variations::new(font, index, weight, !borders.is_empty()));
            for at in 0..run.len() {
                run[at].x += moved;
                let glyph = &run[at];
                let space = text
                    .get(glyph.start..)
                    .filter(|_| has_other_spaces)
                    .and_then(|text| text.chars().next())
                    .and_then(|c| made_space(font.as_ref()?, variations.as_ref(), c));
                let rest = if let Some(variations) = &variations {
                    // To the left if the text runs from right to left. Numbers in such text do not connect to it.
                    let next = if glyph.runs_to_the_left {
                        at.wrapping_sub(1)
                    } else {
                        at + 1
                    };
                    let next = run.get(next).filter(|next| {
                        next.start == glyph.end && next.runs_to_the_left == glyph.runs_to_the_left
                    });
                    // Chrome does not kern these either if they run from right to left.
                    let is_border = !glyph.runs_to_the_left
                        && next.is_some_and(|next| borders.binary_search(&next.start).is_ok());
                    let next = next.map(|next| next.glyph_id);
                    let units = (glyph.advance / scale * upem).round() as i32;
                    variations.rest(glyph.glyph_id, space, next, is_border, units)
                } else {
                    space.map_or(0.0, |space| space.rest)
                };
                let rest = rest / upem * scale;
                run[at].advance += rest;
                moved += rest;
            }
        }
        word.advance += moved;
    }

    pub(crate) fn font(&mut self, id: FaceId, weight: u16) -> Option<Arc<Font>> {
        let db_id = self.faces.get(&id)?.db_id;
        self.system.get_font(db_id, fontdb::Weight(weight))
    }

    /// Position of the face in its file.
    pub(crate) fn face_index(&self, id: FaceId) -> Option<u32> {
        let info = self.system.db().face(self.faces.get(&id)?.db_id)?;
        Some(info.index)
    }

    pub(crate) fn ink_bounds(&mut self, glyph: &ShapedGlyph) -> Option<InkBounds> {
        self.ink_bounds_of(OutlineKey {
            face: glyph.face,
            weight: glyph.weight,
            glyph: glyph.glyph_id,
            is_bold: glyph.synthetic_bold,
            is_italic: glyph.synthetic_italic,
        })
    }

    fn ink_bounds_of(&mut self, key: OutlineKey) -> Option<InkBounds> {
        if let Some(bounds) = self.ink_bounds.get(&key) {
            return *bounds;
        }
        let (id, weight, glyph_id) = (key.face, key.weight, key.glyph);
        let face_index = self.face_index(id);
        let bounds = self.font(id, weight).and_then(|font| {
            let upem = f32::from(font.metrics().units_per_em);
            let mut scaler = unit_scaler(&mut self.scale_context, &font, glyph_id, weight);
            let layers = color_layers::scale(
                font.data(),
                face_index?,
                glyph_id,
                key.is_italic,
                &mut scaler,
            );
            let is_color = layers.is_some();
            // No layers are left if they were too many.
            let bounds = if let Some(layers) = &layers {
                let mut points = layers
                    .iter()
                    .flat_map(|layer| layer.outline.points())
                    .peekable();
                points.peek()?;
                Bounds::from_points(points)
            } else {
                let mut outline = scaler.scale_outline(glyph_id)?;
                imitate_styles(&mut outline, key.is_bold, key.is_italic, upem);
                (!outline.points().is_empty()).then(|| outline.bounds())?
            };
            Some(InkBounds {
                min_x: bounds.min.x / upem,
                min_y: bounds.min.y / upem,
                max_x: bounds.max.x / upem,
                max_y: bounds.max.y / upem,
                is_color,
            })
        });
        self.ink_bounds.insert(key, bounds);
        bounds
    }

    /// `None` if nothing is drawn. Color glyphs fill their box.
    pub(crate) fn profile(&mut self, glyph: &PositionedGlyph) -> Option<GlyphProfile> {
        let key = OutlineKey {
            face: glyph.face,
            weight: glyph.weight,
            glyph: glyph.glyph_id,
            is_bold: glyph.synthetic_bold,
            is_italic: glyph.synthetic_italic,
        };
        if let Some(known) = self.profiles.get(&key) {
            return known.clone();
        }
        let profile = self.trace_profile(key);
        self.profiles.insert(key, profile.clone());
        profile
    }

    fn trace_profile(&mut self, key: OutlineKey) -> Option<GlyphProfile> {
        let (id, weight, glyph_id) = (key.face, key.weight, key.glyph);
        let ink = self.ink_bounds_of(key)?;
        let mut profile = GlyphProfile {
            left: ink.min_x,
            right: ink.max_x,
            top: ink.max_y,
            bottom: ink.min_y,
            bands: [(f32::INFINITY, f32::NEG_INFINITY); BANDS],
        };
        if ink.is_color {
            profile.bands = [(ink.min_x, ink.max_x); BANDS];
            return Some(profile);
        }
        let font = self.font(id, weight)?;
        let upem = f32::from(font.metrics().units_per_em);
        let mut scaler = unit_scaler(&mut self.scale_context, &font, glyph_id, weight);
        let mut outline = scaler.scale_outline(glyph_id)?;
        imitate_styles(&mut outline, key.is_bold, key.is_italic, upem);

        let band_of = |y: f32| ((y + 0.5) * 16.0).clamp(0.0, BANDS as f32 - 1.0) as usize;
        let mut line = |from: Vector, to: Vector| {
            let (low, high) = if from.y <= to.y {
                (from, to)
            } else {
                (to, from)
            };
            let (first, last) = (band_of(low.y), band_of(high.y));
            let bands = profile.bands.iter_mut().enumerate();
            for (band, (left, right)) in bands.take(last + 1).skip(first) {
                let edge = |band: usize| band as f32 / 16.0 - 0.5;
                let at = |y: f32| {
                    let height = high.y - low.y;
                    let t = if height > 0.0 {
                        ((y - low.y) / height).clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    low.x + (high.x - low.x) * t
                };
                let start = if band == first { low.x } else { at(edge(band)) };
                let end = if band == last {
                    high.x
                } else {
                    at(edge(band + 1))
                };
                *left = left.min(start).min(end);
                *right = right.max(start).max(end);
            }
        };
        for_each_line(outline.points(), outline.verbs(), |from, to| {
            line(from * (1.0 / upem), to * (1.0 / upem));
        });
        Some(profile)
    }
}

fn is_ideograph(text: &str) -> bool {
    text.starts_with(|c| matches!(c, '\u{3400}'..='\u{9FFF}' | '\u{20000}'..='\u{3FFFF}'))
}

/// Visits the outline with its curves cut into lines.
pub(crate) fn for_each_line(
    points: &[Vector],
    verbs: &[Verb],
    mut line: impl FnMut(Vector, Vector),
) {
    const STEPS: usize = 8;
    let mut points = points.iter().copied();
    let (mut start, mut current) = (Vector::ZERO, Vector::ZERO);
    for verb in verbs {
        let mut next = || points.next().unwrap_or(current);
        match verb {
            Verb::MoveTo => {
                current = next();
                start = current;
            }
            Verb::LineTo => {
                let end = next();
                line(current, end);
                current = end;
            }
            Verb::QuadTo | Verb::CurveTo => {
                let first = next();
                // A quadratic curve as a cubic one.
                let (c1, c2, end) = if *verb == Verb::QuadTo {
                    let end = next();
                    let towards = |p: Vector| p + (first - p) * (2.0 / 3.0);
                    (towards(current), towards(end), end)
                } else {
                    (first, next(), next())
                };
                let from = current;
                for step in 1..=STEPS {
                    let t = step as f32 / STEPS as f32;
                    let u = 1.0 - t;
                    let to = from * (u * u * u)
                        + c1 * (3.0 * u * u * t)
                        + c2 * (3.0 * u * t * t)
                        + end * (t * t * t);
                    line(current, to);
                    current = to;
                }
                current = end;
            }
            Verb::Close => {
                line(current, start);
                current = start;
            }
        }
    }
}

const WEIGHT_AXIS: swash::Tag = swash::Tag::from_be_bytes(*b"wght");
const CHARACTER_MAP: swash::Tag = swash::Tag::from_be_bytes(*b"cmap");

/// Whether a `cmap` table names glyph ids that do not fit 16 bits, which no valid font does.
fn maps_beyond_u16(table: &[u8]) -> bool {
    let u32_at = |at: usize| -> Option<u32> {
        let bytes = table.get(at..at.checked_add(4)?)?;
        Some(u32::from_be_bytes(bytes.try_into().ok()?))
    };
    let count = u32_at(0).map_or(0, |header| header as u16);
    let subtables = (0..usize::from(count)).filter_map(|i| Some(u32_at(4 + i * 8 + 4)? as usize));
    subtables.into_iter().any(|start| {
        // Only formats 12 and 13 store 32-bit ids: groups of first and last character, first glyph.
        let format = u32_at(start).map_or(0, |word| word >> 16);
        if !matches!(format, 12 | 13) {
            return false;
        }
        let groups = u32_at(start.saturating_add(12)).unwrap_or(0) as usize;
        (0..groups)
            .map_while(|group| {
                let at = start.checked_add(16)?.checked_add(group.checked_mul(12)?)?;
                let (first, last, glyph) = (u32_at(at)?, u32_at(at + 4)?, u32_at(at + 8)?);
                let span = if format == 12 {
                    last.saturating_sub(first)
                } else {
                    0
                };
                Some(glyph.saturating_add(span))
            })
            .any(|glyph| glyph > 0xFFFF)
    })
}

/// Lines of the font that `textBaseline` refers to. Chrome scales the typographic ascent and descent so that they make
/// up one em.
fn baselines(face: &ResolvedFace) -> Baselines {
    let metrics = face.font.metrics();
    let upem = f32::from(metrics.units_per_em).max(1.0);
    let (ascent, descent) = (metrics.ascent / upem, -metrics.descent / upem);
    let from_file = read_fonts::FontRef::from_index(face.font.data(), face.index)
        .and_then(|font| font.os2())
        .map(|os2| {
            let descender = -f32::from(os2.s_typo_descender());
            (f32::from(os2.s_typo_ascender()), descender)
        });
    let usable =
        |(above, below): &(f32, f32)| above + below > 0.0 && *above >= 0.0 && *below >= 0.0;
    let (above, below) = from_file
        .ok()
        .filter(usable)
        .or_else(|| Some((ascent, descent)).filter(usable))
        .unwrap_or((1.0, 0.0));
    Baselines {
        em_top: above / (above + below),
        ascent,
        descent,
        ideographic: ideographic_baseline(face).map(|height| height / upem),
    }
}

/// Height of the line below ideographs for the default script in the `BASE` table, in font units.
fn ideographic_baseline(face: &ResolvedFace) -> Option<f32> {
    let font = read_fonts::FontRef::from_index(face.font.data(), face.index).ok()?;
    let axis = font.base().ok()?.horiz_axis()?.ok()?;
    let tags = axis.base_tag_list()?.ok()?;
    let mut tags = tags.baseline_tags().iter();
    let index = tags.position(|tag| tag.get() == Tag::new(b"ideo"))?;
    let scripts = axis.base_script_list().ok()?;
    let mut records = scripts.base_script_records().iter();
    let record = records.find(|record| record.base_script_tag() == Tag::new(b"DFLT"))?;
    let values = record
        .base_script(scripts.offset_data())
        .ok()?
        .base_values()?
        .ok()?;
    let coordinate = values.base_coords().get(index).ok()?.coordinate();
    Some(f32::from(coordinate))
}

/// The character that byte `at` of the uppercase text comes from.
fn uppercase_origin(text: &str, at: usize) -> Range<usize> {
    let mut length = 0;
    for (start, c) in text.char_indices() {
        length += c.to_uppercase().map(char::len_utf8).sum::<usize>();
        if length > at {
            return start..start + c.len_utf8();
        }
    }
    text.len()..text.len()
}

fn style_distance(wanted: FontStyle, actual: FontStyle) -> u8 {
    match (wanted, actual) {
        (a, b) if a == b => 0,
        (FontStyle::Italic, FontStyle::Oblique) | (FontStyle::Oblique, FontStyle::Italic) => 1,
        _ => 2,
    }
}

/// CSS font matching: 400 and 500 stand in for each other, lighter requests look for lighter faces
/// first and bolder requests for bolder ones.
fn weight_distance(wanted: u16, face: &Face) -> (u8, u16) {
    let actual = wanted.clamp(face.min_weight, face.max_weight);
    let distance = wanted.abs_diff(actual);
    let is_second_choice = match wanted {
        _ if distance == 0 => false,
        400..=500 if actual > 500 => return (2, distance),
        400..=500 => actual < wanted,
        ..400 => actual > wanted,
        _ => actual < wanted,
    };
    (u8::from(is_second_choice), distance)
}

/// Replaces characters that must not reach cosmic-text by ones of the same length in bytes, so that
/// cluster offsets still refer to the original. Canvas draws ASCII whitespace as a space, and
/// paragraph separators make cosmic-text panic when the paragraphs differ in direction.
fn sanitize(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            '\t' | '\n' | '\r' | '\u{B}' | '\u{C}' | '\u{1C}'..='\u{1F}' => ' ',
            '\u{85}' => '\u{A0}',
            '\u{2028}' | '\u{2029}' => '\u{200B}',
            c => c,
        })
        .collect()
}

fn is_ignorable(c: char) -> bool {
    matches!(
        c,
        '\u{AD}' | '\u{34F}' | '\u{61C}'
            | '\u{200B}'..='\u{200F}'
            | '\u{202A}'..='\u{202E}'
            | '\u{2060}'..='\u{2069}'
            | '\u{FE00}'..='\u{FE0F}'
            | '\u{E0001}'..='\u{E01EF}'
    )
}

/// Approximates the Emoji_Presentation property and honors variation selectors.
fn wants_color(cluster: &str) -> bool {
    !cluster.contains('\u{FE0E}')
        && (cluster.contains('\u{FE0F}')
            || cluster.starts_with(|c| matches!(c, '\u{1F000}'..='\u{1FAFF}')))
}

/// The beginning of a long text without spaces, such as a Chinese one, up to a place where nothing connects. cosmic-text
/// takes a time that grows with the square of its length.
fn first_piece(text: &str) -> &str {
    let mut stands_alone = false;
    let end = text.grapheme_indices(true).find_map(|(at, cluster)| {
        let after = std::mem::replace(
            &mut stands_alone,
            is_ideograph(cluster) || wants_color(cluster),
        );
        (after && at >= PIECE_LENGTH && cluster.starts_with(char::is_alphanumeric)).then_some(at)
    });
    &text[..end.unwrap_or(text.len())]
}

/// Where cosmic-text divides a word for shaping, because a line can end there, and Chrome does not. Sorted.
fn borders(text: &str) -> Vec<usize> {
    if text.chars().all(char::is_alphanumeric) {
        return Vec::new();
    }
    // Chrome also shapes ideographs and what belongs to them on their own.
    let connects = |c: char| {
        c != ' '
            && !matches!(c, '\u{2E80}'..='\u{D7FF}' | '\u{F900}'..='\u{FAFF}' | '\u{FE30}'..='\u{FFEF}' | '\u{1F000}'..)
    };
    let spaces = text.match_indices(is_other_space).map(|(start, _)| start);
    let breaks = unicode_linebreak::linebreaks(text).map(|(end, _)| end);
    // A line cannot end there, but cosmic-text only looks at what runs in the same direction.
    let mut was_hebrew = false;
    let after_hebrew = text.char_indices().filter_map(|(at, c)| {
        let is_hebrew = matches!(c, '\u{590}'..='\u{5FF}' | '\u{FB1D}'..='\u{FB4F}');
        let follows = std::mem::replace(&mut was_hebrew, is_hebrew);
        (follows && is_break_after(c)).then(|| at + c.len_utf8())
    });
    let mut borders: Vec<usize> = spaces
        .chain(breaks)
        .chain(after_hebrew)
        .filter(|at| {
            let (before, after) = text.split_at(*at);
            before.ends_with(connects) && after.starts_with(connects)
        })
        .collect();
    borders.sort_unstable();
    borders
}

/// Spaces that shaping makes from the ordinary one if the font lacks them.
fn is_other_space(c: char) -> bool {
    matches!(
        c,
        '\u{A0}' | '\u{2000}'..='\u{200A}' | '\u{202F}' | '\u{205F}' | '\u{3000}'
    )
}

/// The single character that stands for a letter with its marks.
fn composed(cluster: &str) -> Option<char> {
    let mut chars = cluster.chars();
    let first = chars.next()?;
    let whole = chars.try_fold(first, char::compose)?;
    (whole != first).then_some(whole)
}

/// Assigns every grapheme cluster to the first face that has all of its characters, or what shaping replaces them by.
fn itemize(text: &str, chain: &[ResolvedFace]) -> Vec<(Range<usize>, usize)> {
    let charmaps: Vec<_> = chain.iter().map(|f| f.font.as_swash().charmap()).collect();
    let covers = |index: usize, cluster: &str| {
        let has = |c: char| charmaps[index].map(c) != 0;
        let all = cluster
            .chars()
            .all(|c| is_ignorable(c) || has(c) || is_other_space(c) && has(' '));
        all || composed(cluster).is_some_and(has)
    };

    let mut items: Vec<(Range<usize>, usize)> = Vec::new();
    for (start, cluster) in text.grapheme_indices(true) {
        let color = wants_color(cluster)
            .then(|| (0..chain.len()).find(|&i| chain[i].is_color && covers(i, cluster)))
            .flatten();
        let index = color
            .or_else(|| (0..chain.len()).find(|&i| covers(i, cluster)))
            .unwrap_or(0);
        let end = start + cluster.len();
        match items.last_mut() {
            Some(last) if last.1 == index => last.0.end = end,
            _ => items.push((start..end, index)),
        }
    }
    items
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Many words as well as long ones, such as Chinese text, would fill the memory otherwise.
    #[test]
    fn words_that_are_not_used_any_more_are_dropped() {
        for (count, length) in [(3 * CACHED_WORDS, 1), (400, 500)] {
            let mut fonts = FontLibrary::new();
            let data = include_bytes!("../tests/fonts/RpixiTestSans.ttf");
            fonts
                .add(data.to_vec(), &FontDescriptor::default())
                .unwrap();
            for index in 0..count {
                let text = format!("{index}{}", "x".repeat(length));
                crate::layout::layout_text(&mut fonts, &text, &TextStyle::default()).unwrap();
            }
            let words = &fonts.chains[0].words.plain[0];
            for kept in [&words.recent, &words.old] {
                assert!(!kept.is_empty() && kept.len() <= CACHED_WORDS);
                let glyphs: usize = kept.values().map(|word| word.glyphs.len()).sum();
                assert!(glyphs < CACHED_GLYPHS + 2 * length + 10, "{glyphs}");
            }
        }
    }

    #[test]
    fn removed_faces_free_their_memory() {
        let mut fonts = FontLibrary::new();
        let mut add = |weight| {
            let data = include_bytes!("../tests/fonts/RpixiTestSans.ttf");
            let descriptor = FontDescriptor {
                weight: Some(weight),
                ..FontDescriptor::default()
            };
            fonts.add(data.to_vec(), &descriptor).unwrap()[0]
        };
        let (regular, bold) = (add(400), add(700));
        let open = |fonts: &mut FontLibrary, id| {
            let face = &fonts.faces[&id];
            let weight = fontdb::Weight(face.file_weight);
            Arc::downgrade(&fonts.system.get_font(face.db_id, weight).unwrap())
        };
        let removed = open(&mut fonts, bold);
        assert!(removed.upgrade().is_some());
        let key = |face| OutlineKey {
            face,
            weight: 400,
            glyph: 1,
            is_bold: false,
            is_italic: false,
        };
        for id in [regular, bold] {
            fonts.ink_bounds.insert(key(id), None);
        }
        fonts.remove(bold);
        assert!(removed.upgrade().is_none());
        assert!(open(&mut fonts, regular).upgrade().is_some());
        // The database holds the file.
        assert_eq!(fonts.system.db().len(), 1);
        assert_eq!(fonts.ink_bounds.len(), 1);
        assert!(fonts.ink_bounds.contains_key(&key(regular)));
        assert_eq!(fonts.system.locale(), "en-US");
    }
}

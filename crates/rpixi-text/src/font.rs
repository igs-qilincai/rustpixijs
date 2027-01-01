//! Fonts loaded from bytes, font matching and shaping. System fonts are never consulted.

use std::cmp::Reverse;
use std::collections::{BTreeMap, HashMap};
use std::ops::Range;
use std::sync::Arc;

use cosmic_text::{
    Align, Attrs, AttrsList, Ellipsize, Family, FeatureTag, Font, FontFeatures, FontSystem,
    Hinting, LayoutLine, ShapeBuffer, ShapeLine, Shaping, Wrap, fontdb,
};
use harfrust::UnicodeBuffer;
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
use crate::optical::{SizedFace, SizedShaping};
use crate::raster::imitate_styles;
use crate::style::{
    FontStyle, FontVariant, TextBaseline, TextStyle, finite, letter_size, non_negative, unquote,
};
use crate::variations::{
    Use, Variations, coords_of, made_space, optical_coord, optical_sizes, unit_scaler,
};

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

/// Font sizes with words of their own, for each chain with a font that differs by size. Together, they may have about as
/// many words and glyphs as another chain.
const CACHED_SIZES: usize = 16;

/// Extents of glyphs that are kept for such fonts, twice as for words. There is no limit for the others, because they have
/// a limited number of glyphs.
const CACHED_OUTLINES: usize = 4096;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct FaceId(u32);

/// Overrides for what the font file says about itself.
#[derive(Debug, Clone, Default)]
pub struct FontDescriptor {
    pub family: Option<String>,
    /// The only weight that the font is used for. As in CSS, bold letters are made from it if it is lighter than 600. That
    /// also goes for variable fonts, which have all weights of their axis without this.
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
    /// Whether its letters depend on the weight.
    is_variable: bool,
    min_weight: u16,
    max_weight: u16,
    style: FontStyle,
    is_color: bool,
    /// Smallest and largest font size that it has other letters for. `None` if they are always the same.
    optical_sizes: Option<[f32; 2]>,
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
    has_optical_sizes: bool,
}

/// A glyph of a word, in ems.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ShapedGlyph {
    pub face: FaceId,
    pub weight: u16,
    pub synthetic_bold: bool,
    pub synthetic_italic: bool,
    pub glyph_id: u16,
    /// Where the font size lies on the axis `opsz` of the face. 0 is the default.
    pub optical: i16,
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

/// A piece of text with its glyphs, in ems and therefore good for every size, unless a font differs by size.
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

impl WordCache {
    /// Whether it has the word, which then is a recent one.
    fn find(&mut self, text: &str) -> bool {
        if self.recent.contains_key(text) {
            return true;
        }
        let Some((text, word)) = self.old.remove_entry(text) else {
            return false;
        };
        self.insert(text, word);
        true
    }

    fn insert(&mut self, text: Box<str>, word: Word) {
        if self.recent.len() >= CACHED_WORDS || self.glyphs >= CACHED_GLYPHS {
            std::mem::swap(&mut self.recent, &mut self.old);
            self.recent.clear();
            self.glyphs = 0;
        }
        self.glyphs += word.glyphs.len();
        self.recent.insert(text, word);
    }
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
    /// `None` if it depends on the font size.
    extent: Option<Extent>,
    /// Those that are good for every size.
    words: Words,
    /// Smallest and largest font size that a face has other letters for. `None` if they are always the same.
    optical_sizes: Option<[f32; 2]>,
    /// Empty without `optical_sizes`.
    sizes: Vec<AtSize>,
    /// Counts uses of `sizes`.
    clock: u64,
}

/// What is known about the faces of a chain at a font size, as far as it depends on that.
struct AtSize {
    /// As bits.
    size: u32,
    last_use: u64,
    extent: Option<Extent>,
    words: Words,
}

/// For a size of 1.
#[derive(Debug, Clone, Copy, Default)]
struct Extent {
    metrics: FontMetrics,
    baselines: Baselines,
}

impl Chain {
    /// Finds the words for a size, or those for every size, if there are any.
    fn words(&mut self, size: Option<u32>) -> Option<&mut Words> {
        let Some(size) = size else {
            return Some(&mut self.words);
        };
        self.clock += 1;
        let known = self.sizes.iter_mut().find(|known| known.size == size)?;
        known.last_use = self.clock;
        Some(&mut known.words)
    }

    /// Makes room for another size if there are too many, or for more words of this one.
    fn at_size(&mut self, size: u32) -> &mut AtSize {
        let is_known = self.sizes.iter().any(|known| known.size == size);
        while self.sizes.len() > usize::from(is_known)
            && (self.sizes.len() >= CACHED_SIZES + usize::from(is_known) || self.is_full())
        {
            let others = self.sizes.iter().enumerate();
            let others = others.filter(|(_, other)| other.size != size);
            let Some((oldest, _)) = others.min_by_key(|(_, other)| other.last_use) else {
                break;
            };
            self.sizes.swap_remove(oldest);
        }

        self.clock += 1;
        let known = self.sizes.iter().position(|known| known.size == size);
        let index = known.unwrap_or_else(|| {
            self.sizes.push(AtSize {
                size,
                last_use: 0,
                extent: None,
                words: Words::default(),
            });
            self.sizes.len() - 1
        });
        let found = &mut self.sizes[index];
        found.last_use = self.clock;
        found
    }

    /// Whether the sizes have as many words or glyphs as they may have together.
    fn is_full(&self) -> bool {
        let caches = self.sizes.iter().flat_map(|size| {
            let small_caps = size.words.small_caps.iter().map(|known| &known.words);
            small_caps.chain([&size.words.plain]).flatten()
        });
        let (words, glyphs) = caches.fold((0, 0), |(words, glyphs), cache| {
            (words + cache.recent.len(), glyphs + cache.glyphs)
        });
        words >= 2 * CACHED_WORDS || glyphs >= 2 * CACHED_GLYPHS
    }
}

/// Caches for every [`Lettering`].
#[derive(Default)]
struct Words {
    plain: [WordCache; 2],
    small_caps: Vec<SmallCaps>,
}

/// What is known about small capitals of a size relative to the others.
struct SmallCaps {
    /// As bits.
    scale: u32,
    metrics: Option<FontMetrics>,
    words: [WordCache; 2],
}

impl Words {
    fn cache(&mut self, lettering: Lettering) -> &mut WordCache {
        let caches = match lettering.small_caps {
            None => &mut self.plain,
            Some(scale) => &mut self.small_caps(scale).words,
        };
        &mut caches[usize::from(lettering.spaced)]
    }

    fn small_caps(&mut self, scale: u32) -> &mut SmallCaps {
        let known = self
            .small_caps
            .iter()
            .position(|known| known.scale == scale);
        let index = known.unwrap_or_else(|| {
            if self.small_caps.len() >= CACHED_SCALES {
                self.small_caps.remove(0);
            }
            self.small_caps.push(SmallCaps {
                scale,
                metrics: None,
                words: Default::default(),
            });
            self.small_caps.len() - 1
        });
        &mut self.small_caps[index]
    }
}

/// Number of a chain, and the font size as bits if that makes a difference. Valid until the library changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ChainId {
    index: usize,
    size: Option<u32>,
}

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
    /// Where the font size lies on the axis `opsz`.
    optical: i16,
    is_bold: bool,
    is_italic: bool,
}

/// What is known about outlines. Keeps everything at the default of `opsz`, and what was used lately at other sizes.
struct OutlineCache<T> {
    known: HashMap<OutlineKey, Option<T>>,
    recent: HashMap<OutlineKey, Option<T>>,
    old: HashMap<OutlineKey, Option<T>>,
}

impl<T> Default for OutlineCache<T> {
    fn default() -> Self {
        Self {
            known: HashMap::new(),
            recent: HashMap::new(),
            old: HashMap::new(),
        }
    }
}

impl<T: Clone> OutlineCache<T> {
    fn get(&mut self, key: &OutlineKey) -> Option<Option<T>> {
        if key.optical == 0 {
            return self.known.get(key).cloned();
        }
        if let Some(found) = self.recent.get(key) {
            return Some(found.clone());
        }
        let found = self.old.remove(key)?;
        self.insert(*key, found.clone());
        Some(found)
    }

    fn insert(&mut self, key: OutlineKey, outline: Option<T>) {
        if key.optical == 0 {
            self.known.insert(key, outline);
            return;
        }
        if self.recent.len() >= CACHED_OUTLINES {
            std::mem::swap(&mut self.recent, &mut self.old);
            self.recent.clear();
        }
        self.recent.insert(key, outline);
    }

    fn remove(&mut self, face: FaceId) {
        for outlines in [&mut self.known, &mut self.recent, &mut self.old] {
            outlines.retain(|key, _| key.face != face);
        }
    }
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
    ink_bounds: OutlineCache<InkBounds>,
    profiles: OutlineCache<GlyphProfile>,
    sized: SizedShaping,
    /// Whether a face can make up a letter that it lacks.
    parts: HashMap<(FaceId, char), bool>,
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
            ink_bounds: OutlineCache::default(),
            profiles: OutlineCache::default(),
            sized: SizedShaping::default(),
            parts: HashMap::new(),
            version: 0,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.faces.is_empty()
    }

    /// Adds every face of a TTF, OTF or TTC file.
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
            let is_variable = axis.is_some();
            let only = |weight| (weight, weight);
            let (min_weight, max_weight) = match (descriptor.weight, axis) {
                (Some(weight), _) => only(weight),
                (None, None) => only(info.weight.0),
                (None, Some(axis)) => {
                    let (min, max) = (axis.min_value() as u16, axis.max_value() as u16);
                    (min.min(max), max.max(min))
                }
            };
            let is_color = [b"COLR", b"CBDT", b"sbix"]
                .iter()
                .any(|tag| swash.table(swash::Tag::from_be_bytes(**tag)).is_some());
            let optical_sizes = optical_sizes(&font);

            self.faces.insert(
                id,
                Face {
                    db_id,
                    file_weight: info.weight.0,
                    alias,
                    family,
                    is_variable,
                    min_weight,
                    max_weight,
                    style: descriptor.style.unwrap_or(file_style),
                    is_color,
                    optical_sizes,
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
        self.ink_bounds.remove(id);
        self.profiles.remove(id);
        self.sized.remove(id);
        self.parts.retain(|(face, _), _| *face != id);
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

            let weight = style.font_weight.clamp(face.min_weight, face.max_weight);
            let load_weight = if face.is_variable {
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
                has_optical_sizes: face.optical_sizes.is_some(),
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
        if let Some(index) = known {
            return Ok(self.at_font_size(ChainId { index, size: None }, style.font_size));
        }

        let faces = self.resolve(style)?;
        if self.chains.len() % CACHED_CHAINS == CACHED_CHAINS - 1 {
            // The words are what takes memory. Numbers must stay valid.
            for chain in &mut self.chains {
                chain.words = Default::default();
                chain.sizes.clear();
            }
        }
        let sizes = faces
            .iter()
            .filter_map(|face| self.faces.get(&face.id)?.optical_sizes);
        let optical_sizes = sizes.reduce(|a, b| [a[0].min(b[0]), a[1].max(b[1])]);
        let index = self.chains.len();
        self.chains.push(Chain {
            families: style.font_family.clone(),
            weight: style.font_weight,
            style: style.font_style,
            faces,
            extent: None,
            words: Default::default(),
            optical_sizes,
            sizes: Vec::new(),
            clock: 0,
        });
        let id = self.at_font_size(ChainId { index, size: None }, style.font_size);
        self.extent(id);
        Ok(id)
    }

    /// The same faces at another font size.
    pub(crate) fn at_font_size(&self, chain: ChainId, font_size: f32) -> ChainId {
        let sizes = self.chains.get(chain.index);
        let sizes = sizes.and_then(|chain| chain.optical_sizes);
        ChainId {
            index: chain.index,
            // `clamp` can panic, and its message needs a lot of code.
            size: sizes.map(|[min, max]| font_size.max(min).min(max).to_bits()),
        }
    }

    fn extent(&mut self, id: ChainId) -> Extent {
        let Some(chain) = self.chains.get(id.index) else {
            return Extent::default();
        };
        let at_size = |size| chain.sizes.iter().find(|known| Some(known.size) == size);
        let known = chain.extent.or_else(|| at_size(id.size)?.extent);
        if let Some(extent) = known {
            return extent;
        }

        let faces = std::mem::take(&mut self.chains[id.index].faces);
        let word = self.shape(METRICS_STRING, &faces, id.size, false, 1.0);
        let extent = Extent {
            metrics: self.measure_font(&word),
            baselines: faces
                .first()
                .map(|face| baselines(face, id.size))
                .unwrap_or_default(),
        };
        let is_sized =
            faces.first().is_some_and(|face| face.has_optical_sizes) || self.depends_on_size(&word);
        let chain = &mut self.chains[id.index];
        chain.faces = faces;
        match id.size.filter(|_| is_sized) {
            Some(size) => chain.at_size(size).extent = Some(extent),
            None => chain.extent = Some(extent),
        }
        extent
    }

    /// Whether a word may have other glyphs at other font sizes.
    fn depends_on_size(&self, word: &Word) -> bool {
        let mut runs = word.glyphs.chunk_by(|a, b| a.face == b.face);
        runs.any(|run| {
            let face = self.faces.get(&run[0].face);
            face.is_some_and(|face| face.optical_sizes.is_some())
        })
    }

    /// One of the sample glyphs is a lowercase letter.
    fn small_caps_metrics(&mut self, id: ChainId, scale: u32) -> FontMetrics {
        let chain = self.chains.get_mut(id.index);
        let words = chain.and_then(|chain| chain.words(id.size));
        if let Some(known) = words.and_then(|words| words.small_caps(scale).metrics) {
            return known;
        }
        let Some(chain) = self.chains.get_mut(id.index) else {
            return FontMetrics::default();
        };
        let faces = std::mem::take(&mut chain.faces);
        let scaled = f32::from_bits(scale);
        let word = self.shape_small_caps(METRICS_STRING, &faces, id.size, false, scaled);
        let metrics = self.measure_font(&word);
        let chain = &mut self.chains[id.index];
        chain.faces = faces;
        let words = match id.size {
            Some(size) => &mut chain.at_size(size).words,
            None => &mut chain.words,
        };
        words.small_caps(scale).metrics = Some(metrics);
        metrics
    }

    fn measure_font(&mut self, word: &Word) -> FontMetrics {
        let mut metrics = FontMetrics::default();
        for glyph in &word.glyphs {
            if let Some(ink) = self.ink_bounds(glyph) {
                metrics.ascent = metrics.ascent.max(ink.max_y * glyph.scale);
                metrics.descent = metrics.descent.max(-ink.min_y * glyph.scale);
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

    pub(crate) fn metrics(
        &mut self,
        chain: ChainId,
        lettering: Lettering,
        size: f32,
    ) -> FontMetrics {
        let metrics = match lettering.small_caps {
            None => self.extent(chain).metrics,
            Some(scale) => self.small_caps_metrics(chain, scale),
        };
        FontMetrics {
            ascent: metrics.ascent * size,
            descent: metrics.descent * size,
            font_size: metrics.font_size * size,
        }
    }

    /// Distance from `baseline` down to the alphabetic baseline, as in Chrome.
    pub(crate) fn baseline_offset(
        &mut self,
        chain: ChainId,
        baseline: TextBaseline,
        size: f32,
    ) -> f32 {
        if baseline == TextBaseline::Alphabetic {
            return 0.0;
        }
        let lines = self.extent(chain).baselines;
        // Chrome rounds both to 1/64 pixel.
        let rounded = |length: f32| (length * 64.0).round() / 64.0;
        let (em_top, em) = (rounded(lines.em_top * size), rounded(size));
        match baseline {
            TextBaseline::Alphabetic => 0.0,
            TextBaseline::Top => em_top,
            TextBaseline::Middle => em_top - 0.5 * em,
            TextBaseline::Bottom => em_top - em,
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
        let Some(known) = self.chains.get_mut(chain.index) else {
            return &NOTHING;
        };
        let mut has = |size| {
            let words = known.words(size);
            words.is_some_and(|words| words.cache(lettering).find(text))
        };
        // Most words depend on the size if any do.
        let size = if has(chain.size) {
            chain.size
        } else if chain.size.is_some() && has(None) {
            None
        } else {
            let faces = std::mem::take(&mut known.faces);
            let word = self.shape_word(text, &faces, chain.size, lettering);
            let size = chain.size.filter(|_| self.depends_on_size(&word));
            let known = &mut self.chains[chain.index];
            known.faces = faces;
            let words = match size {
                Some(size) => &mut known.at_size(size).words,
                None => &mut known.words,
            };
            words.cache(lettering).insert(text.into(), word);
            size
        };
        let words = self.chains[chain.index].words(size);
        let word = words.and_then(|words| words.cache(lettering).recent.get(text));
        word.unwrap_or(&NOTHING)
    }

    /// By how many ems each pair of `texts` is narrower or wider than its parts, unless it is the same. The first one is
    /// from `known` on, the second one any. Chrome shapes what is between ordinary spaces on its own.
    #[cfg(feature = "bitmap-text")]
    pub(crate) fn pair_kerning(
        &mut self,
        chain: ChainId,
        lettering: Lettering,
        font_size: f32,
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
        let Some(faces) = self.chains.get_mut(chain.index) else {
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
                let word = self.shape_letters(&pair, &faces, chain.size, lettering, PIECE_LENGTH);
                let amount = word.advance - (a + b);
                // Chrome has widths in steps of 1/65536 pixel. A change of half a step or a rounding error is none.
                let ignored = (0.5 / 65536.0 / font_size).max(4e-7 * word.advance.max(1.0));
                if amount.abs() > ignored {
                    found.push((first as u32, second as u32, amount));
                }
            }
        }
        self.chains[chain.index].faces = faces;
        found
    }

    fn shape_letters(
        &mut self,
        text: &str,
        faces: &[ResolvedFace],
        size: Option<u32>,
        lettering: Lettering,
        piece_length: usize,
    ) -> Word {
        if text.len() <= piece_length || text.contains(is_embedding) {
            return self.shape_piece(text, faces, size, lettering);
        }
        let reorders = text.contains(may_reorder);
        let mut word = Word::default();
        let mut start = 0;
        while start < text.len() {
            let piece = first_piece(&text[start..], piece_length, reorders);
            let mut shaped = self.shape_piece(piece, faces, size, lettering);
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

    fn shape_piece(
        &mut self,
        text: &str,
        faces: &[ResolvedFace],
        size: Option<u32>,
        lettering: Lettering,
    ) -> Word {
        match lettering.small_caps {
            Some(scale) if text.contains(char::is_lowercase) => {
                let scale = f32::from_bits(scale);
                self.shape_small_caps(text, faces, size, lettering.spaced, scale)
            }
            _ => self.shape(text, faces, size, lettering.spaced, 1.0),
        }
    }

    fn shape_word(
        &mut self,
        text: &str,
        faces: &[ResolvedFace],
        size: Option<u32>,
        lettering: Lettering,
    ) -> Word {
        let mut word = self.shape_letters(text, faces, size, lettering, PIECE_LENGTH);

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

    /// Draws lowercase letters as smaller capitals, which Chrome does for fonts without the feature for it. They have the
    /// shape that the font has at the size of the others.
    fn shape_small_caps(
        &mut self,
        text: &str,
        faces: &[ResolvedFace],
        size: Option<u32>,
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
                self.shape(&part.to_uppercase(), faces, size, spaced, scale)
            } else {
                self.shape(part, faces, size, spaced, 1.0)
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

    /// Shapes one line without wrapping, in ems. `size` is the font size as bits, if it makes a difference, and `scale`
    /// the size of the letters relative to it.
    fn shape(
        &mut self,
        text: &str,
        chain: &[ResolvedFace],
        size: Option<u32>,
        spaced: bool,
        scale: f32,
    ) -> Word {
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

        let items = itemize(&text, chain, &mut self.parts);
        // Where the size lies for each face of the text.
        let mut opticals: Vec<(usize, i16)> = Vec::new();
        if let Some(size) = size {
            for (_, index) in &items {
                let is_new = opticals.iter().all(|(known, _)| known != index);
                if is_new && chain[*index].has_optical_sizes {
                    let coord = optical_coord(&chain[*index].font, f32::from_bits(size));
                    opticals.push((*index, coord));
                }
            }
            opticals.retain(|(_, coord)| *coord != 0);
        }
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
        for (index, optical) in &opticals {
            let face = &chain[*index];
            let db_id = self.faces.get(&face.id).map(|face| face.db_id);
            let sized = SizedFace {
                id: face.id,
                font: &face.font,
                index: face.index,
                weight: face.weight,
                optical: *optical,
            };
            self.sized.shape(line, &text, &sized, spaced, |glyph| {
                glyph.metadata == *index && Some(glyph.font_id) == db_id
            });
        }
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
            let optical = opticals.iter().find(|(index, _)| *index == glyph.metadata);
            let optical = optical.filter(|_| face == resolved.id);
            word.advance += glyph.w * scale;
            word.glyphs.push(ShapedGlyph {
                face,
                weight: glyph.font_weight.0,
                synthetic_bold: resolved.synthetic_bold,
                synthetic_italic: resolved.synthetic_italic,
                glyph_id: glyph.glyph_id,
                optical: optical.map_or(0, |(_, coord)| *coord),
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
        // A face only gets to see what those before it lack.
        for pair in items.windows(2).filter(|pair| pair[0].1 < pair[1].1) {
            let (before, after) = (&text[pair[0].0.clone()], &text[pair[1].0.clone()]);
            let face = &chain[pair[0].1];
            let kerning = self.kept_kerning(before, after, face, size, spaced) * scale;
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
        size: Option<u32>,
        spaced: bool,
    ) -> f32 {
        let last = before.graphemes(true).next_back().unwrap_or_default();
        let next = after.graphemes(true).next().unwrap_or_default();
        let mut marks = next.chars();
        let Some(mut letter) = marks.next() else {
            return 0.0;
        };
        let charmap = face.font.as_swash().charmap();
        let has_marks = marks.clone().any(|c| !is_ignorable(c)) && !wants_color(next);
        if !has_marks || charmap.map(letter) == 0 {
            return 0.0;
        }
        // Shaping composes them as far as the face has the result.
        for mark in marks {
            let whole = char::compose(letter, mark).filter(|whole| charmap.map(*whole) != 0);
            letter = whole.unwrap_or(letter);
        }
        let pair = format!("{last}{letter}");
        let mut width = |text: &str| {
            let word = self.shape(text, std::slice::from_ref(face), size, spaced, 1.0);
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
            .chunk_by_mut(|a, b| (a.face, a.weight, a.optical) == (b.face, b.weight, b.optical))
        {
            let (face, weight, optical) = (run[0].face, run[0].weight, run[0].optical);
            let index = self.face_index(face).unwrap_or_default();
            let font = self.font(face, weight);
            let upem = font
                .as_ref()
                .map_or(1.0, |font| f32::from(font.metrics().units_per_em));
            let variations = font.as_ref().and_then(|font| {
                Variations::new(font, index, weight, optical, !borders.is_empty())
            });
            for at in 0..run.len() {
                run[at].x += moved;
                let glyph = &run[at];
                let space = text
                    .get(glyph.start..)
                    .filter(|_| has_other_spaces)
                    .and_then(|text| text.chars().next())
                    .and_then(|c| made_space(font.as_ref()?, variations.as_ref(), c));
                // Marks have no advance, whatever the font says.
                let has_width = glyph.advance != 0.0 || space.is_some();
                let rest = if let Some(variations) = variations.as_ref().filter(|_| has_width) {
                    // To the left if the text runs from right to left.
                    let is_mark =
                        |other: &&ShapedGlyph| other.start == glyph.start && other.advance == 0.0;
                    let next = if glyph.runs_to_the_left {
                        run[..at].iter().rev().find(|other| !is_mark(other))
                    } else {
                        run[at + 1..].iter().find(|other| !is_mark(other))
                    };
                    // Numbers in such text do not connect to it.
                    let next = next.filter(|next| {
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
            optical: glyph.optical,
            is_bold: glyph.synthetic_bold,
            is_italic: glyph.synthetic_italic,
        })
    }

    fn ink_bounds_of(&mut self, key: OutlineKey) -> Option<InkBounds> {
        if let Some(bounds) = self.ink_bounds.get(&key) {
            return bounds;
        }
        let (id, weight, glyph_id) = (key.face, key.weight, key.glyph);
        let face_index = self.face_index(id);
        let bounds = self.font(id, weight).and_then(|font| {
            let upem = f32::from(font.metrics().units_per_em);
            let context = &mut self.scale_context;
            let mut scaler = unit_scaler(context, &font, glyph_id, weight, key.optical);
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
            optical: glyph.optical,
            is_bold: glyph.synthetic_bold,
            is_italic: glyph.synthetic_italic,
        };
        if let Some(known) = self.profiles.get(&key) {
            return known;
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
        let context = &mut self.scale_context;
        let mut scaler = unit_scaler(context, &font, glyph_id, weight, key.optical);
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
    text.starts_with(|c| matches!(c, '\u{3400}'..='\u{4DBF}' | '\u{4E00}'..='\u{9FFF}' | '\u{20000}'..='\u{3FFFF}'))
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
fn baselines(face: &ResolvedFace, size: Option<u32>) -> Baselines {
    let metrics = face.font.metrics();
    let upem = f32::from(metrics.units_per_em).max(1.0);
    let (mut ascent, mut descent) = (metrics.ascent / upem, -metrics.descent / upem);
    if let Some(size) = size.filter(|_| face.has_optical_sizes) {
        // cosmic-text only looks at the weight.
        let metrics_at = |optical| {
            let coords = coords_of(&face.font, face.weight, optical, Use::Letters);
            face.font.as_swash().metrics(&coords)
        };
        let optical = optical_coord(&face.font, f32::from_bits(size));
        let (default, sized) = (metrics_at(0), metrics_at(optical));
        ascent += (sized.ascent - default.ascent) / upem;
        descent += (sized.descent - default.descent) / upem;
    }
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

/// The beginning of a long text, such as a Chinese one without spaces, up to a place where nothing connects. cosmic-text
/// takes a time that grows with the square of its length. `reorders` tells whether there are right-to-left letters.
fn first_piece(text: &str, length: usize, reorders: bool) -> &str {
    let mut stands_alone = false;
    // Lines are set from left to right, so nothing changes places across a letter that also is, unless it is in brackets.
    let mut is_in_order = true;
    let mut open = Vec::new();
    let end = text.grapheme_indices(true).find_map(|(at, cluster)| {
        let is_letter = cluster.starts_with(char::is_alphanumeric);
        let connects = !is_letter || !stands_alone && !cluster.starts_with(may_reorder);
        let ends = at >= length.max(1) && is_in_order && open.is_empty() && !connects;
        let is_ideograph = is_ideograph(cluster);
        let joins = cluster.ends_with('\u{200D}');
        stands_alone = (is_ideograph || wants_color(cluster)) && !joins;
        if !reorders {
        } else if cluster.contains(may_reorder) {
            is_in_order = false;
        } else if is_ideograph || cluster.starts_with(|c: char| c.is_ascii_alphabetic()) {
            is_in_order = true;
        } else if let Some(index) = BRACKETS.chars().position(|c| cluster.starts_with(c)) {
            if index % 2 == 0 {
                open.push(index + 1);
            } else if open.last() == Some(&index) {
                open.pop();
            }
        }
        ends.then_some(at)
    });
    &text[..end.unwrap_or(text.len())]
}

/// All brackets that count as pairs when right-to-left text is put in order.
const BRACKETS: &str = "()[]{}༺༻༼༽᚛᚜⁅⁆⁽⁾₍₎⌈⌉⌊⌋〈〉❨❩❪❫❬❭❮❯❰❱❲❳❴❵⟅⟆⟦⟧⟨⟩⟪⟫⟬⟭⟮⟯⦃⦄⦅⦆⦇⦈⦉⦊⦋⦌⦍⦐⦏⦎\
    ⦑⦒⦓⦔⦕⦖⦗⦘⧘⧙⧚⧛⧼⧽⸢⸣⸤⸥⸦⸧⸨⸩⹕⹖⹗⹘⹙⹚⹛⹜〈〉《》「」『』【】〔〕〖〗〘〙〚〛﹙﹚﹛﹜﹝﹞（）［］｛｝｟｠｢｣";

/// Characters that change the direction of everything up to another one.
fn is_embedding(c: char) -> bool {
    matches!(c, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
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

/// Whether shaping makes up a letter that a face lacks, such as an "ö" from an "o" and the dots.
fn has_parts(face: &ResolvedFace, c: char) -> bool {
    let mut buffer = UnicodeBuffer::new();
    buffer.push_str(c.encode_utf8(&mut [0; 4]));
    buffer.guess_segment_properties();
    let shaped = face.font.shaper().shape(buffer, &[]);
    shaped.glyph_infos().iter().all(|info| info.glyph_id != 0)
}

/// Assigns every grapheme cluster to the first face that has all of its characters, or what shaping replaces them by.
/// `parts` has the results of [`has_parts`] so far.
fn itemize(
    text: &str,
    chain: &[ResolvedFace],
    parts: &mut HashMap<(FaceId, char), bool>,
) -> Vec<(Range<usize>, usize)> {
    let charmaps: Vec<_> = chain.iter().map(|f| f.font.as_swash().charmap()).collect();
    let mut covers = |index: usize, cluster: &str| {
        let has = |c: char| charmaps[index].map(c) != 0;
        let all = cluster.chars().all(|c| {
            is_ignorable(c)
                || has(c)
                || is_other_space(c) && has(' ')
                // Other characters have no parts, apart from rare ones.
                || matches!(c, '\u{C0}'..='\u{30FF}')
                    && *parts
                        .entry((chain[index].id, c))
                        .or_insert_with(|| has_parts(&chain[index], c))
        });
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

    /// Divides random texts wherever it is allowed.
    #[test]
    fn pieces_look_like_the_whole_text() {
        let mut fonts = FontLibrary::new();
        for name in [
            "Sans.ttf",
            "Variable.ttf",
            "TC.otf",
            "Hebrew.ttf",
            "Emoji.ttf",
        ] {
            let directory = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fonts");
            let data = std::fs::read(directory.join(format!("RpixiTest{name}"))).unwrap();
            fonts.add(data, &FontDescriptor::default()).unwrap();
        }
        let parts = [
            "T",
            "AV",
            "office",
            "x",
            "To",
            "中",
            "繁體",
            "獲得",
            "א",
            "ב",
            "שלום",
            "עולם",
            "ش",
            "لا",
            "1",
            "100",
            "7",
            "٣",
            " ",
            " ",
            "  ",
            ",",
            ".",
            "-",
            "/",
            "(",
            ")",
            "(",
            ")",
            "[",
            "]",
            "!",
            "「",
            "」",
            "。",
            "،",
            "😀",
            "👍🏽",
            "❤️",
            "e\u{301}",
            "n\u{303}",
            "ש\u{5B8}",
            "\u{301}",
            "\u{A0}",
            "\u{2003}",
            "\u{3000}",
            "\u{200B}",
            "\u{200D}",
            "\u{200E}",
            "\u{200F}",
            "\u{AD}",
            "\t",
        ];
        let mut state = 1_u32;
        let mut random = |count: usize| {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (state >> 16) as usize % count
        };
        let mut divided = 0;
        for index in 0..1200 {
            // A combining mark at the beginning gets another glyph without a width if the whole text may be reordered.
            let mut text: String = (0..3 + random(12))
                .map(|at| parts[random(if at == 0 { 20 } else { parts.len() })])
                .collect();
            if index % 10 == 1 {
                text.insert(0, '\u{202E}');
            }
            let family = ["Sans", "Variable", "TC"][random(3)];
            let style = TextStyle {
                font_family: vec![format!("Rpixi Test {family}")],
                font_weight: [400, 700][random(2)],
                letter_spacing: random(2) as f32,
                font_variant: [FontVariant::Normal, FontVariant::SmallCaps]
                    [usize::from(index % 8 == 0)],
                ..TextStyle::default()
            };
            let chain = fonts.chain(&style).unwrap();
            let faces = std::mem::take(&mut fonts.chains[chain.index].faces);
            let lettering = Lettering::new(&style);
            let mut shape =
                |length| fonts.shape_letters(&text, &faces, chain.size, lettering, length);
            let (pieces, whole) = (shape(1), shape(usize::MAX));
            fonts.chains[chain.index].faces = faces;

            divided += usize::from(first_piece(&text, 1, true).len() < text.len());
            let is_near = |a: f32, b: f32| (a - b).abs() < 1e-4;
            assert!(is_near(pieces.advance, whole.advance), "{text:?}");
            assert_eq!(pieces.glyphs.len(), whole.glyphs.len(), "{text:?}");
            for (piece, whole) in pieces.glyphs.iter().zip(&whole.glyphs) {
                assert!(is_near(piece.x, whole.x), "{text:?}");
                assert!(is_near(piece.advance, whole.advance), "{text:?}");
                let piece = ShapedGlyph {
                    x: whole.x,
                    advance: whole.advance,
                    ..piece.clone()
                };
                assert_eq!(piece, *whole, "{text:?}");
            }
        }
        assert!(divided > 600, "{divided}");
    }

    /// A text that grows a little with every frame.
    #[test]
    fn sizes_that_are_not_used_any_more_are_dropped() {
        let mut fonts = FontLibrary::new();
        for data in [
            include_bytes!("../tests/fonts/RpixiTestOptical.ttf").to_vec(),
            include_bytes!("../tests/fonts/RpixiTestSans.ttf").to_vec(),
        ] {
            fonts.add(data, &FontDescriptor::default()).unwrap();
        }
        let style = |family: &str, font_size| TextStyle {
            font_family: vec![format!("Rpixi Test {family}")],
            font_size,
            ..TextStyle::default()
        };
        let long: String = (0..600).map(|index| format!("{index} ")).collect();
        for (text, frames) in [
            (
                "The quick brown fox jumps over the lazy dog 0123456789",
                1000,
            ),
            (&long, 60),
        ] {
            for frame in 0..frames {
                let style = style("Optical", 8.0 + 130.0 * frame as f32 / frames as f32);
                crate::layout::layout_text(&mut fonts, text, &style).unwrap();
            }
            let chain = &fonts.chains[0];
            assert!(chain.sizes.len() <= CACHED_SIZES);
            let counts = chain
                .sizes
                .iter()
                .map(|size| size.words.plain[0].recent.len());
            let words: usize = counts.sum();
            assert!((1..=3 * CACHED_WORDS).contains(&words), "{words}");
        }
        for outlines in [&fonts.ink_bounds.recent, &fonts.ink_bounds.old] {
            assert!((1..=CACHED_OUTLINES).contains(&outlines.len()));
        }

        fonts
            .add(
                include_bytes!("../tests/fonts/RpixiTestSized.ttf").to_vec(),
                &FontDescriptor::default(),
            )
            .unwrap();
        for family in ["Optical", "Sized"] {
            for (font_weight, letter_spacing) in [(400, 0.0), (900, 0.0), (400, 1.0), (900, 1.0)] {
                for font_size in [9.0, 30.0, 140.0] {
                    let style = TextStyle {
                        font_weight,
                        letter_spacing,
                        ..style(family, font_size)
                    };
                    crate::layout::layout_text(&mut fonts, "office 123", &style).unwrap();
                }
            }
        }
        assert_eq!(fonts.sized.plan_count(), crate::optical::CACHED_PLANS);

        // The letters of other fonts are shared by all sizes, even if the texts could use the first font.
        let known = fonts.ink_bounds.known.len();
        for frame in 0..100 {
            let style = style("Sans", 8.0 + frame as f32);
            let id = fonts.chain(&style).unwrap();
            crate::layout::layout_text(&mut fonts, "office", &style).unwrap();
            let chain = &fonts.chains[id.index];
            assert!(chain.sizes.is_empty() && chain.words.plain[0].recent.len() == 1);
        }
        assert!(fonts.ink_bounds.known.len() < known + 20);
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
            optical: 0,
            is_bold: false,
            is_italic: false,
        };
        for id in [regular, bold] {
            for optical in [0, 1] {
                let key = OutlineKey { optical, ..key(id) };
                fonts.ink_bounds.insert(key, None);
            }
        }
        fonts.remove(bold);
        assert!(removed.upgrade().is_none());
        assert!(open(&mut fonts, regular).upgrade().is_some());
        // The database holds the file.
        assert_eq!(fonts.system.db().len(), 1);
        for outlines in [&fonts.ink_bounds.known, &fonts.ink_bounds.recent] {
            assert!(outlines.len() == 1 && outlines.keys().all(|key| key.face == regular));
        }
        assert_eq!(fonts.system.locale(), "en-US");
    }
}

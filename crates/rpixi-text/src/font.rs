//! Fonts loaded from bytes, font matching and shaping. System fonts are never consulted.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use cosmic_text::{
    Align, Attrs, AttrsList, Ellipsize, Family, FeatureTag, Font, FontFeatures, FontSystem,
    Hinting, ShapeBuffer, ShapeLine, Shaping, Wrap, fontdb,
};
use rpixi_core::interface::SharedResource;
use swash::scale::ScaleContext;
use swash::zeno::Bounds;
use unicode_segmentation::UnicodeSegmentation;

use crate::color_layers;
use crate::error::TextError;
use crate::style::{FontStyle, TextStyle};

/// Glyphs PixiJS measures to obtain the height of a font.
const METRICS_STRING: &str = "|ÉqÅM";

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
    alias: Arc<str>,
    is_color: bool,
}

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
    pub start: usize,
    pub end: usize,
}

/// Bounds of a glyph relative to its origin, in ems, y up.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct InkBounds {
    pub min_x: f32,
    pub min_y: f32,
    pub max_x: f32,
    pub max_y: f32,
}

pub struct FontLibrary {
    system: FontSystem,
    faces: BTreeMap<FaceId, Face>,
    next_id: u32,
    shape_buffer: ShapeBuffer,
    pub(crate) scale_context: ScaleContext,
    ink_bounds: HashMap<(FaceId, u16, u16), Option<InkBounds>>,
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
            shape_buffer: ShapeBuffer::default(),
            scale_context: ScaleContext::new(),
            ink_bounds: HashMap::new(),
            version: 0,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.faces.is_empty()
    }

    /// Adds every face of a TTF, OTF or TTC file. A weight in `descriptor` applies to static faces
    /// only.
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
        self.version += 1;
        Ok(added)
    }

    /// Frees the memory of the face as well. Nothing changes for the others and for text that uses them.
    pub fn remove(&mut self, id: FaceId) {
        let Some(face) = self.faces.remove(&id) else {
            return;
        };
        self.version += 1;
        self.ink_bounds.retain(|key, _| key.0 != id);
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
                    && face.style == FontStyle::Normal
                    && !face.is_color,
                font,
                alias: face.alias.clone(),
                is_color: face.is_color,
            });
        }

        if chain.is_empty() {
            return Err(TextError::NoFonts);
        }
        Ok(chain)
    }

    /// Shapes one line without wrapping. Returns glyphs in visual order and the total advance.
    pub(crate) fn shape(
        &mut self,
        text: &str,
        chain: &[ResolvedFace],
        size: f32,
        ligatures: bool,
    ) -> (Vec<ShapedGlyph>, f32) {
        let Some(first) = chain.first() else {
            return (Vec::new(), 0.0);
        };
        if text.is_empty() {
            return (Vec::new(), 0.0);
        }
        let text = sanitize(text);

        let mut features = FontFeatures::new();
        if !ligatures {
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

        let mut spans = AttrsList::new(&attrs(0));
        for (range, index) in itemize(&text, chain) {
            if index != 0 {
                spans.add_span(range, &attrs(index));
            }
        }

        let line = ShapeLine::new(&mut self.system, &text, &spans, Shaping::Advanced, 1);
        let mut lines = Vec::with_capacity(1);
        line.layout_to_buffer(
            &mut self.shape_buffer,
            size,
            None,
            Wrap::None,
            Ellipsize::None,
            Some(Align::Left),
            &mut lines,
            None,
            Hinting::Disabled,
        );

        let mut glyphs = Vec::new();
        let mut width = 0.0;
        for glyph in lines.iter().flat_map(|line| &line.glyphs) {
            let resolved = chain.get(glyph.metadata).unwrap_or(first);
            // cosmic-text substitutes a face on its own when the chosen one lacks a glyph.
            let face = self
                .faces
                .iter()
                .find(|(_, face)| face.db_id == glyph.font_id)
                .map_or(resolved.id, |(id, _)| *id);
            width += glyph.w;
            glyphs.push(ShapedGlyph {
                face,
                weight: glyph.font_weight.0,
                synthetic_bold: resolved.synthetic_bold,
                synthetic_italic: resolved.synthetic_italic,
                glyph_id: glyph.glyph_id,
                x: glyph.x + glyph.x_offset * size,
                y: glyph.y - glyph.y_offset * size,
                advance: glyph.w,
                start: glyph.start,
                end: glyph.end,
            });
        }
        (glyphs, width)
    }

    /// Advance width of a string, without letter spacing.
    pub fn measure(&mut self, text: &str, chain: &[ResolvedFace], size: f32) -> f32 {
        self.shape(text, chain, size, true).1
    }

    pub fn metrics(&mut self, chain: &[ResolvedFace], size: f32) -> FontMetrics {
        let (glyphs, _) = self.shape(METRICS_STRING, chain, size, true);
        let mut metrics = FontMetrics::default();
        for glyph in &glyphs {
            if let Some(ink) = self.ink_bounds(glyph) {
                metrics.ascent = metrics.ascent.max(ink.max_y * size);
                metrics.descent = metrics.descent.max(-ink.min_y * size);
            }
        }
        metrics.font_size = metrics.ascent + metrics.descent;
        // PixiJS does the same for a font that draws nothing for the sample glyphs.
        if metrics.font_size == 0.0 {
            metrics.ascent = size;
            metrics.font_size = size;
        }
        metrics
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
        let key = (glyph.face, glyph.weight, glyph.glyph_id);
        if let Some(bounds) = self.ink_bounds.get(&key) {
            return *bounds;
        }
        let face_index = self.face_index(glyph.face);
        let bounds = self.font(glyph.face, glyph.weight).and_then(|font| {
            let upem = f32::from(font.metrics().units_per_em);
            let mut scaler = self
                .scale_context
                .builder(font.as_swash())
                .size(0.0)
                .normalized_coords(weight_coords(&font, glyph.weight))
                .build();
            let outline = scaler.scale_outline(glyph.glyph_id);
            let bounds = match outline.filter(|outline| !outline.points().is_empty()) {
                Some(outline) => outline.bounds(),
                None => {
                    let layers =
                        color_layers::scale(font.data(), face_index?, glyph.glyph_id, &mut scaler)
                            .filter(|layers| !layers.is_empty())?;
                    Bounds::from_points(layers.iter().flat_map(|layer| layer.outline.points()))
                }
            };
            if upem == 0.0 {
                return None;
            }
            Some(InkBounds {
                min_x: bounds.min.x / upem,
                min_y: bounds.min.y / upem,
                max_x: bounds.max.x / upem,
                max_y: bounds.max.y / upem,
            })
        });
        self.ink_bounds.insert(key, bounds);
        bounds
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

pub(crate) fn weight_coords(font: &Font, weight: u16) -> Vec<swash::NormalizedCoord> {
    font.as_swash()
        .variations()
        .normalized_coords([(WEIGHT_AXIS, f32::from(weight))])
        .collect()
}

fn unquote(name: &str) -> &str {
    name.trim().trim_matches(['"', '\''])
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
    let preferred = match wanted {
        _ if distance == 0 => true,
        400..=500 if actual > wanted => return (if actual <= 500 { 0 } else { 2 }, distance),
        ..=500 => actual < wanted,
        _ => actual > wanted,
    };
    (if preferred { 0 } else { 1 }, distance)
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

/// Assigns every grapheme cluster to the first face that has all of its characters.
fn itemize(text: &str, chain: &[ResolvedFace]) -> Vec<(std::ops::Range<usize>, usize)> {
    let charmaps: Vec<_> = chain.iter().map(|f| f.font.as_swash().charmap()).collect();
    let covers = |index: usize, cluster: &str| {
        cluster
            .chars()
            .all(|c| is_ignorable(c) || charmaps[index].map(c) != 0)
    };

    let mut items: Vec<(std::ops::Range<usize>, usize)> = Vec::new();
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
        for id in [regular, bold] {
            fonts.ink_bounds.insert((id, 400, 1), None);
        }
        fonts.remove(bold);
        assert!(removed.upgrade().is_none());
        assert!(open(&mut fonts, regular).upgrade().is_some());
        // The database holds the file.
        assert_eq!(fonts.system.db().len(), 1);
        assert_eq!(fonts.ink_bounds.len(), 1);
        assert!(fonts.ink_bounds.contains_key(&(regular, 400, 1)));
        assert_eq!(fonts.system.locale(), "en-US");
    }
}

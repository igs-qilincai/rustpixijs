//! Shaping at the size of the text, for fonts with the axis `opsz`. cosmic-text only knows the weight of a font.

use std::collections::{HashMap, VecDeque};
use std::ops::Range;

use cosmic_text::{Font, ShapeGlyph, ShapeLine};
use harfrust::{
    Direction, Feature, ShapePlan, ShapePlanKey, ShaperData, ShaperInstance, Tag, UnicodeBuffer,
};
use read_fonts::FontRef;
use read_fonts::types::F2Dot14;

use crate::font::FaceId;
use crate::variations::{Use, coords_of};

/// Plans are for a font, a script, a direction and a set of features. Most sizes share them.
pub(crate) const CACHED_PLANS: usize = 8;

/// What is kept to shape the next text.
#[derive(Default)]
pub(crate) struct SizedShaping {
    data: HashMap<FaceId, ShaperData>,
    plans: VecDeque<(FaceId, ShapePlan)>,
    buffer: Option<UnicodeBuffer>,
}

/// A face at a size that is not its default.
pub(crate) struct SizedFace<'a> {
    pub id: FaceId,
    pub font: &'a Font,
    /// Position in the font file.
    pub index: u32,
    pub weight: u16,
    /// Where the size lies on its axis.
    pub optical: i16,
}

impl SizedShaping {
    #[cfg(test)]
    pub fn plan_count(&self) -> usize {
        self.plans.len()
    }

    pub fn remove(&mut self, id: FaceId) {
        self.data.remove(&id);
        self.plans.retain(|(known, _)| *known != id);
    }

    /// Shapes the same parts of `text` again that cosmic-text did with this face. `is_own` tells them by their first
    /// glyph.
    pub fn shape(
        &mut self,
        line: &mut ShapeLine,
        text: &str,
        face: &SizedFace,
        spaced: bool,
        is_own: impl Fn(&ShapeGlyph) -> bool,
    ) {
        let Ok(font) = FontRef::from_index(face.font.data(), face.index) else {
            return;
        };
        let coords = coords_of(face.font, face.weight, face.optical, Use::Shaping);
        let coords = coords.into_iter().map(F2Dot14::from_bits);
        let instance = ShaperInstance::from_coords(&font, coords);
        let data = self
            .data
            .entry(face.id)
            .or_insert_with(|| ShaperData::new(&font));
        let shaper = data.shaper(&font).instance(Some(&instance)).build();
        let units_per_em = f32::from(face.font.metrics().units_per_em);
        let features: &[Feature] = if spaced {
            &[b"liga", b"clig"].map(|tag| Feature::new(Tag::new(tag), 0, ..))
        } else {
            &[]
        };

        for span in &mut line.spans {
            let direction = if span.level.is_rtl() {
                Direction::RightToLeft
            } else {
                Direction::LeftToRight
            };
            for word in &mut span.words {
                let mut start = 0;
                while let Some(first) = word.glyphs.get(start) {
                    let same = |glyph: &&ShapeGlyph| {
                        (glyph.metadata, glyph.font_id) == (first.metadata, first.font_id)
                    };
                    let count = word.glyphs[start..].iter().take_while(same).count();
                    let run = start..start + count;
                    start = run.end;
                    if !is_own(first) {
                        continue;
                    }
                    let (template, part) = (first.clone(), extent(&word.glyphs[run.clone()]));
                    let Some(letters) = text.get(part.clone()) else {
                        continue;
                    };

                    let mut buffer = self.buffer.take().unwrap_or_default();
                    buffer.set_direction(direction);
                    buffer.push_str(letters);
                    buffer.guess_segment_properties();
                    let language = buffer.language();
                    let key = ShapePlanKey::new(Some(buffer.script()), direction)
                        .features(features)
                        .instance(Some(&instance))
                        .language(language.as_ref());
                    let known = self
                        .plans
                        .iter()
                        .position(|(id, plan)| *id == face.id && key.matches(plan));
                    let plan = known.unwrap_or_else(|| {
                        if self.plans.len() >= CACHED_PLANS {
                            self.plans.pop_front();
                        }
                        let script = Some(buffer.script());
                        let language = language.as_ref();
                        let plan = ShapePlan::new(&shaper, direction, script, language, features);
                        self.plans.push_back((face.id, plan));
                        self.plans.len() - 1
                    });
                    let shaped = shaper.shape_with_plan(&self.plans[plan].1, buffer, features);

                    let positions = shaped.glyph_positions().iter();
                    let mut glyphs: Vec<ShapeGlyph> = shaped
                        .glyph_infos()
                        .iter()
                        .zip(positions)
                        .map(|(info, position)| {
                            let ems = |units: i32| units as f32 / units_per_em;
                            ShapeGlyph {
                                start: part.start + info.cluster as usize,
                                end: part.end,
                                x_advance: ems(position.x_advance),
                                y_advance: ems(position.y_advance),
                                x_offset: ems(position.x_offset),
                                y_offset: ems(position.y_offset),
                                glyph_id: info.glyph_id.try_into().unwrap_or(0),
                                ..template.clone()
                            }
                        })
                        .collect();
                    self.buffer = Some(shaped.clear());
                    set_ends(&mut glyphs, direction);
                    start = run.start + glyphs.len();
                    word.glyphs.splice(run, glyphs);
                }
            }
        }
    }
}

/// The bytes that the glyphs of a part stand for.
fn extent(glyphs: &[ShapeGlyph]) -> Range<usize> {
    let start = glyphs.iter().map(|glyph| glyph.start).min();
    let end = glyphs.iter().map(|glyph| glyph.end).max();
    start.unwrap_or(0)..end.unwrap_or(0)
}

/// Every glyph ends where the next cluster begins. `end` is that of the last one so far.
fn set_ends(glyphs: &mut [ShapeGlyph], direction: Direction) {
    let mut next: Option<(usize, usize)> = None;
    let mut set = |glyph: &mut ShapeGlyph| {
        if let Some((start, end)) = next {
            glyph.end = if glyph.start == start { end } else { start };
        }
        next = Some((glyph.start, glyph.end));
    };
    if direction == Direction::RightToLeft {
        glyphs.iter_mut().for_each(&mut set);
    } else {
        glyphs.iter_mut().rev().for_each(&mut set);
    }
}

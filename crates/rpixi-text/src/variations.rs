//! Where variable fonts are more exact in Chrome: it does not round advances and kerning to whole units of the font as
//! shaping does, nor most points of outlines, and it finds other coordinates for a weight.

use std::cmp::Ordering;
use std::collections::BTreeSet;

use cosmic_text::Font;
use read_fonts::tables::avar::{Avar, SegmentMaps};
use read_fonts::tables::fvar::{Fvar, VariationAxisRecord};
use read_fonts::tables::glyf::{Glyf, Glyph};
use read_fonts::tables::gpos::{DeviceOrVariationIndex, PairPos, PositionSubtables, ValueRecord};
use read_fonts::tables::head::Head;
use read_fonts::tables::hmtx::Hmtx;
use read_fonts::tables::hvar::Hvar;
use read_fonts::tables::loca::Loca;
use read_fonts::tables::variations::{DeltaSetIndex, FloatItemDeltaTarget, ItemVariationStore};
use read_fonts::types::{F2Dot14, FWord, Fixed, GlyphId, MajorMinor, Tag};
use read_fonts::{FontData, FontRead, FontReadWithArgs, FontRef, TableProvider};
use swash::scale::{ScaleContext, Scaler};

const WEIGHT_AXIS: Tag = Tag::new(b"wght");

/// Where a weight lies on the axes of a font, as shaping has it.
fn shaped_coords(fvar: &Fvar, avar: Option<&Avar>, weight: u16) -> Vec<F2Dot14> {
    let mut coords = vec![F2Dot14::ZERO; fvar.axes().map_or(0, |axes| axes.len())];
    let weight = Fixed::from_i32(weight.into());
    fvar.user_to_normalized(avar, [(WEIGHT_AXIS, weight)], &mut coords);
    coords
}

/// Where a weight lies on the axes of a font. Empty if it has none.
pub(crate) fn weight_coords(font: &Font, weight: u16) -> Vec<swash::NormalizedCoord> {
    let Some(fvar) = table(font, b"fvar").and_then(|table| Fvar::read(table).ok()) else {
        return Vec::new();
    };
    let avar = table(font, b"avar").and_then(|table| Avar::read(table).ok());
    let mut coords = shaped_coords(&fvar, avar.as_ref(), weight);
    // Later versions let the axes depend on each other.
    if avar
        .as_ref()
        .is_none_or(|avar| avar.version() == MajorMinor::VERSION_1_0)
    {
        let axes = fvar.axes().unwrap_or_default();
        for (index, (axis, coord)) in axes.iter().zip(&mut coords).enumerate() {
            if axis.axis_tag() == WEIGHT_AXIS {
                let map = avar
                    .as_ref()
                    .and_then(|avar| avar.axis_segment_maps().get(index)?.ok());
                *coord = exact_coord(axis, map.as_ref(), weight);
            }
        }
    }
    coords.into_iter().map(F2Dot14::to_bits).collect()
}

/// For the outline of a glyph in units of the font.
///
/// Chrome rounds the points to 1/64 unit, but those of composite glyphs to whole units if the font varies. Without a
/// size, `swash` rounds all of them to whole units.
pub(crate) fn unit_scaler<'a>(
    context: &'a mut ScaleContext,
    font: &'a Font,
    glyph: u16,
    weight: u16,
) -> Scaler<'a> {
    let coords = weight_coords(font, weight);
    let is_exact = coords.iter().any(|coord| *coord != 0) && is_simple(font, glyph) == Some(true);
    let size = if is_exact {
        f32::from(font.metrics().units_per_em)
    } else {
        0.0
    };
    context
        .builder(font.as_swash())
        .size(size)
        .hint(false)
        .normalized_coords(coords)
        .build()
}

/// `None` if the font has other outlines than those of TrueType.
fn is_simple(font: &Font, glyph: u16) -> Option<bool> {
    let is_long = Head::read(table(font, b"head")?)
        .ok()?
        .index_to_loc_format()
        == 1;
    let positions = Loca::read_with_args(table(font, b"loca")?, &is_long).ok()?;
    let glyphs = Glyf::read(table(font, b"glyf")?).ok()?;
    let glyph = positions.get_glyf(glyph.into(), &glyphs).ok()??;
    Some(matches!(glyph, Glyph::Simple(_)))
}

fn table<'a>(font: &'a Font, tag: &[u8; 4]) -> Option<FontData<'a>> {
    let table = font.as_swash().table(swash::Tag::from_be_bytes(*tag))?;
    Some(FontData::new(table))
}

/// `skrifa` and `swash` round all three steps. Chrome only rounds the last one, and there half a step goes up.
fn exact_coord(axis: &VariationAxisRecord, map: Option<&SegmentMaps>, weight: u16) -> F2Dot14 {
    let [min, default, max] = [axis.min_value(), axis.default_value(), axis.max_value()]
        .map(|value| i64::from(value.to_bits()));
    let value = (i64::from(weight) << 16).min(max).max(min);
    let range = if value < default {
        default - min
    } else {
        max - default
    };
    let normalized = ((value - default) << 16).checked_div(range).unwrap_or(0);
    let mapped = map.map_or(normalized, |map| exact_map(map, normalized));
    F2Dot14::from_bits(((mapped + 2) >> 2).clamp(-0x4000, 0x4000) as i16)
}

/// `at` and the result have 16 bits after the point.
fn exact_map(map: &SegmentMaps, at: i64) -> i64 {
    let mut before = None;
    for point in map.axis_value_maps() {
        let from = i64::from(point.from_coordinate().to_bits()) << 2;
        let to = i64::from(point.to_coordinate().to_bits()) << 2;
        if from > at {
            return match before {
                Some((first, start)) => start + (to - start) * (at - first) / (from - first),
                None => at - from + to,
            };
        }
        before = Some((from, to));
    }
    before.map_or(at, |(from, to)| at - from + to)
}

/// A number of font units as shaping has it, and what has to be added to it.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(crate) struct Rounded {
    units: i32,
    pub rest: f32,
}

/// The advance of a space that shaping makes from the ordinary one, because the font lacks it. Chrome rounds none of them.
pub(crate) fn made_space(
    font: &Font,
    variations: Option<&Variations>,
    space: char,
) -> Option<Rounded> {
    let characters = font.as_swash().charmap();
    if characters.map(space) != 0 {
        return None;
    }
    let advance_of = |c| {
        variations?
            .advance(characters.map(c))
            .filter(|_| characters.map(c) != 0)
    };
    let per_em = match space {
        '\u{2001}' | '\u{2003}' | '\u{3000}' => 1.0,
        '\u{2000}' | '\u{2002}' => 2.0,
        '\u{2004}' => 3.0,
        '\u{2005}' => 4.0,
        '\u{205F}' => 4.5,
        '\u{2009}' => 5.0,
        '\u{2006}' => 6.0,
        '\u{200A}' => 16.0,
        '\u{2007}' => return ('0'..='9').find_map(advance_of),
        '\u{2008}' => return advance_of('.').or_else(|| advance_of(',')),
        '\u{202F}' => {
            let space = advance_of(' ')?;
            let units = space.units / 2;
            let exact = (space.units as f32 + space.rest) / 2.0;
            return Some(Rounded {
                units,
                rest: exact - units as f32,
            });
        }
        _ => return None,
    };
    let exact = f32::from(font.metrics().units_per_em) / per_em;
    let units = if space == '\u{205F}' {
        exact.floor()
    } else {
        (exact + 0.5).floor()
    };
    Some(Rounded {
        units: units as i32,
        rest: exact - units,
    })
}

/// Advances and kerning as the font has them.
pub(crate) struct Variations<'a> {
    coords: Vec<F2Dot14>,
    shaped_coords: Vec<F2Dot14>,
    advances: Hmtx<'a>,
    /// `None` if the font is at its default.
    changes: Option<Hvar<'a>>,
    /// Lookups of the feature `kern`.
    kerning: Vec<PositionSubtables<'a>>,
    kerning_changes: Option<ItemVariationStore<'a>>,
}

impl<'a> Variations<'a> {
    /// `None` if shaping rounds nothing and `has_borders` is not set, which is for words that shaping divides.
    pub fn new(font: &'a Font, index: u32, weight: u16, has_borders: bool) -> Option<Self> {
        let coords = weight_coords(font, weight);
        let varies = coords.iter().any(|coord| *coord != 0);
        if !varies && !has_borders {
            return None;
        }
        let font = FontRef::from_index(font.data(), index).ok()?;
        let store = font
            .gdef()
            .ok()
            .and_then(|gdef| gdef.item_var_store()?.ok());
        let (shaped_coords, changes) = if varies {
            let coords = shaped_coords(&font.fvar().ok()?, font.avar().ok().as_ref(), weight);
            (coords, Some(font.hvar().ok()?))
        } else {
            (Vec::new(), None)
        };
        Some(Self {
            coords: coords.into_iter().map(F2Dot14::from_bits).collect(),
            shaped_coords,
            advances: font.hmtx().ok()?,
            changes,
            kerning: if store.is_some() || has_borders {
                kerning_lookups(&font).unwrap_or_default()
            } else {
                Vec::new()
            },
            kerning_changes: store.filter(|_| varies),
        })
    }

    /// What to add to the advance of a glyph. `units` is the one from shaping, with the kerning before `next` unless they
    /// were shaped apart (`is_border`). `space` is from [`made_space`].
    pub fn rest(
        &self,
        glyph: u16,
        space: Option<Rounded>,
        next: Option<u16>,
        is_border: bool,
        units: i32,
    ) -> f32 {
        let advance = space.or_else(|| self.advance(glyph)).unwrap_or_default();
        if units == 0 && advance.units != 0 {
            // Shaping took the room away from marks and invisible characters.
            return 0.0;
        }
        let kerning = next
            .and_then(|next| self.kerning(glyph, next))
            .unwrap_or_default();
        if advance.units.saturating_add(kerning.units) == units {
            advance.rest + kerning.rest
        } else if is_border && advance.units == units {
            advance.rest + kerning.units as f32 + kerning.rest
        } else {
            advance.rest
        }
    }

    fn advance(&self, glyph: u16) -> Option<Rounded> {
        let units = i32::from(self.advances.advance(GlyphId::from(glyph))?);
        let Some(changes) = &self.changes else {
            return Some(Rounded { units, rest: 0.0 });
        };
        let index = match changes.advance_width_mapping() {
            Some(Ok(mapping)) => mapping.get(glyph.into()).ok()?,
            _ => DeltaSetIndex {
                outer: 0,
                inner: glyph,
            },
        };
        let change = self.change(&changes.item_variation_store().ok()?, index)?;
        Some(Rounded {
            units: units.saturating_add(change.units),
            ..change
        })
    }

    fn kerning(&self, first: u16, second: u16) -> Option<Rounded> {
        let mut sum = Rounded::default();
        for lookup in &self.kerning {
            let PositionSubtables::Pair(tables) = lookup else {
                continue;
            };
            // Only the first table with the pair counts.
            let found = tables
                .iter()
                .find_map(|table| pair(&table.ok()?, first.into(), second.into()));
            let Some((value, data)) = found else {
                continue;
            };
            sum.units = sum
                .units
                .saturating_add(value.x_advance().unwrap_or_default().into());
            if let Some(store) = &self.kerning_changes
                && let Some(Ok(DeviceOrVariationIndex::VariationIndex(index))) =
                    value.x_advance_device(data)
            {
                let index = DeltaSetIndex {
                    outer: index.delta_set_outer_index(),
                    inner: index.delta_set_inner_index(),
                };
                // Pairs that are the same everywhere can refer to a change that does not exist.
                let change = self.change(store, index).unwrap_or_default();
                sum.units = sum.units.saturating_add(change.units);
                sum.rest += change.rest;
            }
        }
        Some(sum)
    }

    fn change(&self, store: &ItemVariationStore, index: DeltaSetIndex) -> Option<Rounded> {
        let units = store.compute_delta(index, &self.shaped_coords).ok()?;
        let exact = store.compute_float_delta(index, &self.coords).ok()?;
        let rest = FWord::new(0).apply_float_delta(exact) - units as f32;
        // A damaged font can have any number here.
        Some(Rounded {
            units,
            rest: if rest.abs() <= 1.0 { rest } else { 0.0 },
        })
    }
}

fn kerning_lookups<'a>(font: &FontRef<'a>) -> Option<Vec<PositionSubtables<'a>>> {
    let table = font.gpos().ok()?;
    let features = table.feature_list().ok()?;
    // Scripts and languages mostly share them. If not, the sums do not match the ones from shaping.
    let indices: BTreeSet<u16> = features
        .feature_records()
        .iter()
        .filter(|record| record.feature_tag() == Tag::new(b"kern"))
        .filter_map(|record| record.feature(features.offset_data()).ok())
        .flat_map(|feature| feature.lookup_list_indices())
        .map(|index| index.get())
        .collect();
    let lookups = table.lookup_list().ok()?.lookups();
    let lookups = indices
        .into_iter()
        .filter_map(|index| lookups.get(index.into()).ok()?.subtables().ok());
    Some(lookups.collect())
}

/// What a table does to the first glyph of a pair, and the data that this refers to.
fn pair<'a>(
    table: &PairPos<'a>,
    first: GlyphId,
    second: GlyphId,
) -> Option<(ValueRecord, FontData<'a>)> {
    match table {
        PairPos::Format1(table) => {
            let set = table.coverage().ok()?.get(first)?;
            let set = table.pair_sets().get(set.into()).ok()?;
            let records = set.pair_value_records();
            let (mut start, mut end) = (0, records.len());
            while start < end {
                let middle = start + (end - start) / 2;
                let record = records.get(middle).ok()?;
                match GlyphId::from(record.second_glyph()).cmp(&second) {
                    Ordering::Less => start = middle + 1,
                    Ordering::Greater => end = middle,
                    Ordering::Equal => {
                        return Some((record.value_record1().clone(), set.offset_data()));
                    }
                }
            }
            None
        }
        PairPos::Format2(table) => {
            table.coverage().ok()?.get(first)?;
            let first = table.class_def1().ok()?.get(first);
            let second = table.class_def2().ok()?.get(second);
            let row = table.class1_records().get(first.into()).ok()?;
            let record = row.class2_records().get(second.into()).ok()?;
            Some((record.value_record1().clone(), table.offset_data()))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The coordinates follow from the widths that Chrome 159 measures in a font with these axes. Rounding every step
    /// gives others for all of these weights but the first, the default and the last.
    #[test]
    fn weights_on_both_sides_of_the_default_have_the_coordinates_of_chrome() {
        let mut axis = b"wght".to_vec();
        for value in [100, 400, 900] {
            axis.extend(Fixed::from_i32(value).to_be_bytes());
        }
        axis.extend([0; 4]);
        let axis: &VariationAxisRecord = FontData::new(&axis).read_ref_at(0).unwrap();

        let points: [[i16; 2]; 11] = [
            [-16384, -16384],
            [-14084, -12713],
            [-13344, -4379],
            [-9525, -2131],
            [-2401, -1233],
            [0, 0],
            [7564, 3639],
            [7937, 6419],
            [8317, 10875],
            [12667, 13122],
            [16384, 16384],
        ];
        let mut map = (points.len() as u16).to_be_bytes().to_vec();
        map.extend(points.as_flattened().iter().flat_map(|n| n.to_be_bytes()));
        let map = SegmentMaps::read(FontData::new(&map)).unwrap();

        for (weight, expected) in [
            (100, -16384),
            (106, -15861),
            (133, -13507),
            (154, -5401),
            (202, -2889),
            (370, -841),
            (391, -252),
            (400, 0),
            (415, 236),
            (508, 1702),
            (634, 4410),
            (646, 7870),
            (799, 13479),
            (877, 15723),
            (900, 16384),
        ] {
            let found = exact_coord(axis, Some(&map), weight).to_bits();
            assert_eq!(found, expected, "{weight}");
        }
        // Weights that the font does not have are the nearest one.
        assert_eq!(exact_coord(axis, None, 1).to_bits(), -0x4000);
        assert_eq!(exact_coord(axis, None, 1000).to_bits(), 0x4000);
    }
}

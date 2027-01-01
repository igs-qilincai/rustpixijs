//! What shaping leaves out for variable fonts: it rounds advances and kerning to whole units of the font, browsers do not.

use std::cmp::Ordering;
use std::collections::BTreeSet;

use read_fonts::tables::gpos::{DeviceOrVariationIndex, PairPos, PositionSubtables, ValueRecord};
use read_fonts::tables::hmtx::Hmtx;
use read_fonts::tables::hvar::Hvar;
use read_fonts::tables::variations::{DeltaSetIndex, FloatItemDeltaTarget, ItemVariationStore};
use read_fonts::types::{F2Dot14, FWord, GlyphId, Tag};
use read_fonts::{FontData, FontRef, TableProvider};

/// A number of font units as shaping has it, and what has to be added to it.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
struct Rounded {
    units: i32,
    rest: f32,
}

/// Advances and kerning of a variable font away from its default.
pub(crate) struct Variations<'a> {
    coords: Vec<F2Dot14>,
    advances: Hmtx<'a>,
    changes: Hvar<'a>,
    /// Lookups of the feature `kern`.
    kerning: Vec<PositionSubtables<'a>>,
    kerning_changes: Option<ItemVariationStore<'a>>,
}

impl<'a> Variations<'a> {
    /// `None` if there is nothing to add.
    pub fn new(data: &'a [u8], index: u32, coords: &[i16]) -> Option<Self> {
        if coords.iter().all(|coord| *coord == 0) {
            return None;
        }
        let font = FontRef::from_index(data, index).ok()?;
        let kerning_changes = font
            .gdef()
            .ok()
            .and_then(|gdef| gdef.item_var_store()?.ok());
        Some(Self {
            coords: coords.iter().copied().map(F2Dot14::from_bits).collect(),
            advances: font.hmtx().ok()?,
            changes: font.hvar().ok()?,
            kerning: if kerning_changes.is_some() {
                kerning_lookups(&font).unwrap_or_default()
            } else {
                Vec::new()
            },
            kerning_changes,
        })
    }

    /// What to add to the advance of a glyph. `units` is the one from shaping, with the kerning before `next`.
    pub fn rest(&self, glyph: u16, next: Option<u16>, units: i32) -> f32 {
        let advance = self.advance(glyph).unwrap_or_default();
        let kerning = next
            .and_then(|next| self.kerning(glyph, next))
            .filter(|kerning| advance.units.saturating_add(kerning.units) == units)
            .unwrap_or_default();
        advance.rest + kerning.rest
    }

    fn advance(&self, glyph: u16) -> Option<Rounded> {
        let index = match self.changes.advance_width_mapping() {
            Some(Ok(mapping)) => mapping.get(glyph.into()).ok()?,
            _ => DeltaSetIndex {
                outer: 0,
                inner: glyph,
            },
        };
        let change = self.change(&self.changes.item_variation_store().ok()?, index)?;
        Some(Rounded {
            units: i32::from(self.advances.advance(GlyphId::from(glyph))?)
                .saturating_add(change.units),
            ..change
        })
    }

    fn kerning(&self, first: u16, second: u16) -> Option<Rounded> {
        let store = self.kerning_changes.as_ref()?;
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
            if let Some(Ok(DeviceOrVariationIndex::VariationIndex(index))) =
                value.x_advance_device(data)
            {
                let index = DeltaSetIndex {
                    outer: index.delta_set_outer_index(),
                    inner: index.delta_set_inner_index(),
                };
                let change = self.change(store, index)?;
                sum.units = sum.units.saturating_add(change.units);
                sum.rest += change.rest;
            }
        }
        Some(sum)
    }

    fn change(&self, store: &ItemVariationStore, index: DeltaSetIndex) -> Option<Rounded> {
        let units = store.compute_delta(index, &self.coords).ok()?;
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

use std::rc::Rc;

use super::Scene;
use super::bounds::{Frame, Measure};
use super::emit::{Step, apply};
use super::node::{Flags, State};
use super::space::Space;
use crate::bounds::Bounds;
use crate::interface::{
    Filter, InstructionSet, MaskMethod, NodeId, NodeSlot, SectionIndex, SectionKind,
};
use crate::math::Matrix;

/// A section whose bounds are kept up to date.
pub(super) struct MeasuredSection {
    index: SectionIndex,
    owner: NodeId,
    slot: NodeSlot,
    relation: u32,
    kind: Kind,
    /// Where the node and its mask were when they were measured.
    measured_at: Option<(Matrix, Option<Matrix>)>,
    /// The bounds depend on nodes that are elsewhere.
    is_volatile: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Mask,
    Filter,
    Isolated,
}

impl Scene {
    /// Lists the sections of new instructions.
    pub(super) fn find_sections(&self, space: u32, set: &InstructionSet) -> Vec<MeasuredSection> {
        let mut found = Vec::new();
        let copies = self
            .spaces
            .get(space)
            .map_or(&[][..], |space| &space.copies);
        for (index, section) in set.sections_with_index() {
            let kind = match &section.kind {
                SectionKind::Mask {
                    method: MaskMethod::Stencil,
                    ..
                }
                | SectionKind::PolygonMask { .. }
                | SectionKind::ColorMask { .. } => continue,
                SectionKind::Mask { .. } => Kind::Mask,
                SectionKind::Filter { .. } => Kind::Filter,
                SectionKind::Isolated { .. } => Kind::Isolated,
            };
            let slot = section.slot;
            let Some(state) = set.nodes().get(slot.index()) else {
                continue;
            };
            let copy = copies.binary_search_by_key(&slot.index(), |copied| copied.slot.index());
            let copy = copy.ok().and_then(|position| copies.get(position));
            found.push(MeasuredSection {
                index,
                owner: state.node,
                slot,
                relation: copy.map_or(0, |copied| copied.relation),
                kind,
                measured_at: None,
                is_volatile: false,
            });
        }
        found
    }

    /// Keeps the bounds and filters of sections and cached groups up to date.
    pub(super) fn update_sections(&mut self, root: NodeId) {
        for position in 0..self.below_root.len() {
            let index = self.below_root[position];
            let is_wanted = |space: &&mut Space| space.active && !space.inlined;
            let Some(space) = self.spaces.get_mut(index).filter(is_wanted) else {
                continue;
            };
            let missed = space.last_run + 1 != self.run;
            let (owner, is_cached, group) = (space.owner, space.is_cached, space.group);
            if is_cached && let Some(group) = group {
                let is_measured = |node: &super::node::Node| {
                    node.has(Flags::MEASURED) && !node.has(Flags::REMEASURE)
                };
                if missed
                    || space.has_foreign_masks
                    || !self.nodes.get(owner).is_some_and(is_measured)
                {
                    let frame = Frame::Drawn {
                        node: owner,
                        transform: Matrix::IDENTITY,
                        space: Matrix::IDENTITY,
                    };
                    let mut measure = Measure::new(self, frame);
                    let mut bounds = measure.measure(owner, Matrix::IDENTITY, true);
                    let (seen, is_volatile) = (measure.seen, measure.is_volatile);
                    if !bounds.is_valid() {
                        bounds = Bounds::default();
                    }
                    self.remember_seen(&seen);
                    if let Some(group) = self.groups.get_mut(group) {
                        group.bounds = bounds;
                    }
                    if let Some(space) = self.spaces.get_mut(index) {
                        space.has_foreign_masks = is_volatile;
                    }
                }
            }
            let Some(space) = self.spaces.get_mut(index) else {
                continue;
            };
            if space.sections.is_empty() {
                continue;
            }
            let mut sections = std::mem::take(&mut space.sections);
            for section in &mut sections {
                self.update_section(index, section, missed, root);
            }
            if let Some(space) = self.spaces.get_mut(index) {
                space.sections = sections;
            }
        }
        for id in self.remeasured.drain(..) {
            if let Some(node) = self.nodes.get_mut(id) {
                node.flags.remove(Flags::REMEASURE);
            }
        }
    }

    fn update_section(
        &mut self,
        index: u32,
        section: &mut MeasuredSection,
        missed: bool,
        root: NodeId,
    ) {
        let Some(space) = self.spaces.get(index) else {
            return;
        };
        let Some(group_id) = space.group else {
            return;
        };
        let Some(node) = self.nodes.get(section.owner) else {
            return;
        };
        let states = self
            .groups
            .get(group_id)
            .map(|group| group.instructions.nodes());
        let Some(state) = states.and_then(|states| states.get(section.slot.index())) else {
            return;
        };
        let transform = state.transform;
        let mask = self
            .mask(section.owner)
            .filter(|_| section.kind == Kind::Mask);
        let mask_transform =
            mask.and_then(|mask| self.mask_transform_in(index, section, mask.node));
        let measured_at = Some((transform, mask_transform));
        let is_same = section.measured_at == measured_at
            && !section.is_volatile
            && !missed
            && !node.has(Flags::REMEASURE)
            && section.kind != Kind::Isolated;

        let mut bounds = None;
        if !is_same {
            section.measured_at = measured_at;
            let relation = space.relations.get(section.relation as usize);
            let around = relation.map(|relation| relation.value.transform);
            let mut measure = Measure::new(
                self,
                Frame::Drawn {
                    node: section.owner,
                    transform,
                    space: around.unwrap_or_default(),
                },
            );
            let area = node.effects().and_then(|effects| effects.filter_area);
            let mut content = Bounds::default();
            let mut mask_bounds = Bounds::default();
            match section.kind {
                Kind::Isolated => {
                    if let Some(view) = node.kind.view().filter(|view| !view.bounds().is_empty()) {
                        content.add_bounds(&view.bounds(), Some(&transform));
                    }
                }
                Kind::Filter => match area {
                    Some(area) => content.add_rect(&area, Some(&transform)),
                    None => content = measure.measure(section.owner, transform, true),
                },
                Kind::Mask => {
                    content = measure.measure(section.owner, transform, false);
                    if let Some((mask, transform)) = mask.zip(mask_transform) {
                        mask_bounds = measure.measure(mask.node, transform, true);
                    }
                }
            }
            for bounds in [&mut content, &mut mask_bounds] {
                if !bounds.is_valid() {
                    *bounds = Bounds::default();
                }
            }
            section.is_volatile = measure.is_volatile;
            let seen = measure.seen;
            self.remember_seen(&seen);
            bounds = Some((content, mask_bounds));
        }

        let mut filters = None;
        let mut followed = None;
        if section.kind == Kind::Filter
            && let Some(node) = self.nodes.get(section.owner)
        {
            filters = node.effects().and_then(|effects| effects.filters.clone());
            followed = Some(self.followed(filters.as_deref(), index, root));
        }
        if let Some(group) = self.groups.get_mut(group_id)
            && let Some(space) = self.spaces.get_mut(index)
        {
            let set = &mut group.instructions;
            if std::mem::replace(&mut space.changes_since, self.run) != self.run {
                set.begin_frame();
            }
            if let Some((bounds, mask_bounds)) = bounds {
                set.set_section_bounds(section.index, bounds, mask_bounds);
            }
            if let Some(followed) = followed {
                set.set_followed(section.index, followed);
            }
            let current = set.section(section.index).map(|section| &section.kind);
            if let Some(new) = filters
                && let Some(SectionKind::Filter { filters }) = current
                && !Rc::ptr_eq(&new, filters)
            {
                set.set_filters(section.index, new);
            }
        }
    }

    /// The transform of a mask in the instructions of a space. `None` if the mask is not shown.
    fn mask_transform_in(
        &self,
        index: u32,
        section: &MeasuredSection,
        mask: NodeId,
    ) -> Option<Matrix> {
        if !self.is_drawn(mask) {
            return None;
        }
        let user = self.nodes.get(section.owner)?;
        let node = self.nodes.get(mask)?;
        let parent = node.parent.and_then(|parent| self.nodes.get(parent));
        let around = parent.map_or(node.space, |parent| parent.space);
        let mut relation = section.relation;
        let relations = &self.spaces.get(index)?.relations;
        if around != user.space {
            let is_wanted = |relation: &super::emit::Relation| {
                relation.step == Step::Across
                    && relation.base == section.relation
                    && relation.from == user.space
                    && relation.to == around
            };
            relation = relations.iter().position(is_wanted)? as u32;
        }
        let value = relations.get(relation as usize)?.value;
        let own = self.spaces.get(node.space)?;
        let state = if own.owner == mask && own.group.is_some() && parent.is_some() {
            own.outer
        } else {
            node.state
        };
        let State { transform, .. } = apply(&value, relation, &state);
        Some(transform)
    }

    /// See [`Section::followed`](crate::interface::Section::followed).
    fn followed(
        &self,
        filters: Option<&[Filter]>,
        space: u32,
        root: NodeId,
    ) -> Vec<Option<Matrix>> {
        let filters = filters.unwrap_or_default();
        if filters.iter().all(|filter| filter.follow.is_none()) {
            return Vec::new();
        }
        let owner = self.spaces.get(space).map(|space| space.owner);
        let mut to_group = owner.map_or(Matrix::IDENTITY, |owner| {
            self.chain_transform(owner, Some(root))
        });
        to_group.invert();
        let follow = |filter: &Filter| {
            let node = filter.follow.filter(|node| self.contains(*node))?;
            let mut transform = self.chain_transform(node, Some(root));
            transform.prepend(&to_group);
            Some(transform)
        };
        filters.iter().map(follow).collect()
    }
}

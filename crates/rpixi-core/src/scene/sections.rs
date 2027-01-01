use std::rc::Rc;

use super::Scene;
use super::bounds::{Frame, Measure};
use super::emit::{Relations, Step};
use super::masks::{MaskUse, copied_state};
use super::node::Flags;
use super::space::Space;
use crate::bounds::Bounds;
use crate::interface::{
    Filter, InstructionSet, Mask, MaskMethod, NodeId, NodeSlot, SectionIndex, SectionKind,
};
use crate::math::Matrix;

/// A section whose bounds are kept up to date.
pub(super) struct MeasuredSection {
    index: SectionIndex,
    owner: NodeId,
    slot: NodeSlot,
    relation: u32,
    /// That of its mask.
    mask_relation: u32,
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
    pub(super) fn find_sections(
        &self,
        space: u32,
        set: &InstructionSet,
        relations: &Relations,
    ) -> Vec<MeasuredSection> {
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
            let relation = copy.map_or(0, |copied| copied.relation);
            let mask_relation = self
                .mask_space(state.node)
                .filter(|_| kind == Kind::Mask)
                .and_then(|(from, to)| relations.get(&(Step::Across, relation, from, to)));
            found.push(MeasuredSection {
                index,
                owner: state.node,
                slot,
                relation,
                mask_relation: mask_relation.copied().unwrap_or(relation),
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
        let mask_transform = mask.and_then(|mask| self.mask_transform_in(index, section, &mask));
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
                    None => {
                        content = measure.measure(section.owner, transform, true);
                        // As in PixiJS, nodes in layers count where they are drawn. They can be anywhere.
                        if measure.has_layers {
                            // If a layer draws the owner as well, these instructions can be those of another group.
                            let own = self.fast_bounds(section.owner, Some(node.layer()));
                            content = Bounds::default();
                            if own.is_valid() {
                                content.add_bounds(&own, Some(&around.unwrap_or_default()));
                            }
                            measure.is_volatile = true;
                        }
                    }
                },
                Kind::Mask => {
                    content = measure.measure(section.owner, transform, false);
                    if let Some((mask, transform)) = mask.zip(mask_transform) {
                        mask_bounds = measure.measure_mask(&mask, transform);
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

    /// The spaces of a node and of its mask.
    fn mask_space(&self, user: NodeId) -> Option<(u32, u32)> {
        let node = self.nodes.get(user)?;
        let mask = self.mask(user)?;
        let space = if self.is_texture_mask(&mask) {
            self.texture_mask_space(mask.node)?
        } else {
            self.portal_space(mask.node)?
        };
        Some((node.space, space))
    }

    /// The space that the place of a mask is relative to if only its texture counts.
    pub(super) fn texture_mask_space(&self, id: NodeId) -> Option<u32> {
        let own = self.nodes.get(id)?.space;
        Some(self.hidden_masks.get(&id).map_or(own, |place| place.space))
    }

    /// The space in which a node is drawn as a mask or in a layer. For render groups, it is that around them.
    pub(super) fn portal_space(&self, id: NodeId) -> Option<u32> {
        let node = self.nodes.get(id)?;
        let parent = node.parent.and_then(|parent| self.nodes.get(parent));
        // The top of a tree without a parent is the owner of its space.
        Some(parent.map_or(node.space, |parent| parent.space))
    }

    /// The transform of a mask in the instructions of a space. `None` if the mask is not there.
    fn mask_transform_in(
        &self,
        index: u32,
        section: &MeasuredSection,
        mask: &Mask,
    ) -> Option<Matrix> {
        let user = self.nodes.get(section.owner)?;
        let node = self.nodes.get(mask.node)?;
        if !matches!(self.mask_use(user), MaskUse::Shown | MaskUse::Hidden) {
            return None;
        }
        let relation = section.mask_relation;
        let value = self
            .spaces
            .get(index)?
            .relations
            .get(relation as usize)?
            .value;
        let is_texture = self.is_texture_mask(mask);
        // Nodes that were never shown are in no space.
        let own = self.spaces.get(node.space);
        let own = own.filter(|own| own.owner == mask.node && own.group.is_some());
        if let Some(own) = own.filter(|_| node.parent.is_some() && !is_texture) {
            let mut transform = value.transform;
            transform.append(&own.outer.transform);
            return Some(transform);
        }
        let hidden = &self.hidden_masks;
        let (state, _) = copied_state(hidden, (&value, relation), (mask.node, node), is_texture);
        Some(state.transform)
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

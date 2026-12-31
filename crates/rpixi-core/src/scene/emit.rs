use std::collections::HashSet;
use std::rc::Rc;

use super::{Node, Scene};
use crate::bounds::Bounds;
use crate::interface::{
    ChildEmitter, ContractError, EmitContext, Filter, FrameError, FrameReport, InstructionSet,
    InstructionWriter, Mask, MaskMethod, NodeId, NodeKind, NodeSlot, NodeState, RenderGroupId,
    SectionKind,
};
use crate::math::Matrix;

impl Scene {
    pub(super) fn emit_group(&mut self, id: RenderGroupId, root: NodeId, report: &mut FrameReport) {
        let Some(group) = self.groups.get_mut(id) else {
            return;
        };
        let old = std::mem::take(&mut group.instructions);
        for state in old.nodes() {
            if let Some(node) = self.nodes.get_mut(state.node) {
                node.view.slots.retain(|(group, _)| *group != id);
            }
        }
        let (instructions, slots) = self.emit(old, root, false, report);
        for (node, slot) in slots {
            if let Some(node) = self.nodes.get_mut(node) {
                node.view.slots.push((id, slot));
            }
        }
        if let Some(group) = self.groups.get_mut(id) {
            group.instructions = instructions;
        }
    }

    /// Writes the instructions of a node with everything below it that takes part in the current frame.
    /// Reuses the memory of `old`.
    pub(super) fn emit(
        &self,
        old: InstructionSet,
        root: NodeId,
        merge_groups: bool,
        report: &mut FrameReport,
    ) -> (InstructionSet, Vec<(NodeId, NodeSlot)>) {
        let mut emitter = Emitter {
            scene: self,
            merge_groups,
            inserted: Vec::new(),
            slots: Vec::new(),
        };
        let mut writer = InstructionWriter::new(old);
        emitter.emit_content(&mut writer, root);
        let slots = emitter.slots;
        let (instructions, errors) = writer.finish();
        let errors = errors.into_iter().map(|(node, error)| FrameError {
            node: Some(node),
            kind: error.into(),
        });
        report.errors.extend(errors);
        (instructions, slots)
    }

    /// Keeps the bounds and filters of sections up to date.
    pub(super) fn update_sections(&mut self, nodes: &[NodeId], root: NodeId) {
        for id in nodes {
            let Some(group_id) = self.render_group(*id) else {
                continue;
            };
            let Some(group) = self.groups.get(group_id) else {
                continue;
            };
            let mut changes = Vec::new();
            let set = &group.instructions;
            for (index, section) in set.sections_with_index() {
                let Some(owner) = set
                    .nodes()
                    .get(section.slot.index())
                    .map(|state| state.node)
                else {
                    continue;
                };
                let Some(node) = self.nodes.get(owner) else {
                    continue;
                };
                let transform = node.inherited.transform;
                let mut bounds = Bounds::default();
                let mut mask_bounds = Bounds::default();
                let mut new_filters = None;
                let mut followed = Vec::new();
                match &section.kind {
                    SectionKind::Mask { method, .. } => {
                        if *method != MaskMethod::Stencil
                            && let Some(mask) = node.effects.mask
                            && let Some(mask_node) = self.nodes.get(mask.node)
                        {
                            bounds = self.content_bounds(owner, transform);
                            if self.is_current(mask.node) {
                                let transform = mask_node.inherited.transform;
                                mask_bounds = self.content_bounds(mask.node, transform);
                            }
                        }
                    }
                    SectionKind::Filter { filters } => {
                        match &node.effects.filter_area {
                            Some(area) => bounds.add_rect(area, Some(&transform)),
                            None => bounds = self.content_bounds(owner, transform),
                        }
                        new_filters = node.effects.filters.clone();
                        followed = self.followed(new_filters.as_deref(), *id, root);
                        new_filters.take_if(|new| Rc::ptr_eq(new, filters));
                    }
                    SectionKind::Isolated { .. } => {
                        if let Some(view) =
                            node.kind.view().filter(|view| !view.bounds().is_empty())
                        {
                            bounds.add_bounds(&view.bounds(), Some(&transform));
                        }
                    }
                    SectionKind::PolygonMask { .. } | SectionKind::ColorMask { .. } => continue,
                }
                changes.push((index, bounds, mask_bounds, new_filters, followed));
            }
            let content = group
                .cache
                .map(|_| self.content_bounds(*id, Matrix::IDENTITY));
            let Some(group) = self.groups.get_mut(group_id) else {
                continue;
            };
            for (index, bounds, mask_bounds, filters, followed) in changes {
                let set = &mut group.instructions;
                set.set_section_bounds(index, bounds, mask_bounds);
                set.set_followed(index, followed);
                if let Some(filters) = filters {
                    set.set_filters(index, filters);
                }
            }
            if let Some(content) = content {
                group.bounds = content;
            }
        }
    }

    /// See [`Section::followed`](crate::interface::Section::followed). `owner` is the node with the render
    /// group.
    fn followed(
        &self,
        filters: Option<&[Filter]>,
        owner: NodeId,
        root: NodeId,
    ) -> Vec<Option<Matrix>> {
        let filters = filters.unwrap_or_default();
        if filters.iter().all(|filter| filter.follow.is_none()) {
            return Vec::new();
        }
        let mut to_group = Self::world_transform(&self.nodes, owner, Some(root));
        to_group.invert();
        let follow = |filter: &Filter| {
            let node = filter.follow.filter(|node| self.contains(*node))?;
            let mut transform = Self::world_transform(&self.nodes, node, Some(root));
            transform.prepend(&to_group);
            Some(transform)
        };
        filters.iter().map(follow).collect()
    }
}

struct Emitter<'a> {
    scene: &'a Scene,
    /// Whether everything goes into one set.
    merge_groups: bool,
    /// For each view that is being emitted, the children it has inserted.
    inserted: Vec<HashSet<NodeId>>,
    slots: Vec<(NodeId, NodeSlot)>,
}

impl Emitter<'_> {
    fn emit_node(&mut self, writer: &mut InstructionWriter, id: NodeId) {
        // All others were neither prepared nor validated.
        if !self.scene.is_current(id) {
            return;
        }
        match self.scene.nodes.get(id).and_then(|node| node.group) {
            Some(group) if !self.merge_groups => writer.group(group),
            _ => self.emit_content(writer, id),
        }
    }

    fn emit_content(&mut self, writer: &mut InstructionWriter, id: NodeId) {
        let Some(node) = self.scene.nodes.get(id) else {
            return;
        };
        let mask = node.effects.mask;
        let mask = mask.filter(|mask| self.scene.nodes.contains_key(mask.node));
        let has_effects =
            mask.is_some() || node.effects.color_mask.is_some() || node.effects.has_filters();
        let view = node.kind.view();
        if view.is_none() && !has_effects {
            self.emit_children(writer, node, &HashSet::new());
            return;
        }

        let slot = writer.begin_node(NodeState {
            node: id,
            transform: node.inherited.transform,
            tint: node.inherited.tint,
            alpha: node.inherited.alpha,
            blend: node.inherited.blend,
            round_pixels: node.round_pixels,
        });
        self.slots.push((id, slot));

        // None of these sections can fail, because a node is open and they have no key.
        let mut open = 0;
        if let Some(channels) = node.effects.color_mask {
            open += u32::from(
                writer
                    .begin_section(SectionKind::ColorMask { channels })
                    .is_ok(),
            );
        }
        if let Some(mask) = mask {
            open += u32::from(writer.begin_section(self.mask_section(&mask)).is_ok());
            self.emit_node(writer, mask.node);
            _ = writer.mask_ready();
        }
        if let Some(filters) = node.effects.filters.clone()
            && node.effects.has_filters()
        {
            open += u32::from(
                writer
                    .begin_section(SectionKind::Filter { filters })
                    .is_ok(),
            );
        }

        self.inserted.push(HashSet::new());
        if let Some(view) = view {
            writer.begin_scope(slot);
            view.emit(&mut EmitContext::new(id, slot, writer, self));
            writer.end_node();
        }
        let inserted = self.inserted.pop().unwrap_or_default();
        self.emit_children(writer, node, &inserted);

        for _ in 0..open {
            _ = writer.end_section();
        }
        writer.end_node();
    }

    fn emit_children(
        &mut self,
        writer: &mut InstructionWriter,
        node: &Node,
        except: &HashSet<NodeId>,
    ) {
        for &child in &node.children {
            if !except.contains(&child) && !self.is_mask(child) {
                self.emit_node(writer, child);
            }
        }
    }

    /// Masks are only drawn for the nodes that use them.
    fn is_mask(&self, id: NodeId) -> bool {
        let node = self.scene.nodes.get(id);
        node.is_some_and(|node| !node.masked.is_empty())
    }

    fn mask_section(&self, mask: &Mask) -> SectionKind {
        let is_sprite = self
            .scene
            .nodes
            .get(mask.node)
            .is_some_and(|node| matches!(node.kind, NodeKind::Sprite(_)));
        let default = if is_sprite {
            MaskMethod::Alpha
        } else {
            MaskMethod::Stencil
        };
        SectionKind::Mask {
            method: mask.method.unwrap_or(default),
            inverse: mask.inverse,
            channel: mask.channel,
        }
    }
}

impl ChildEmitter for Emitter<'_> {
    fn emit_child(
        &mut self,
        writer: &mut InstructionWriter,
        parent: NodeId,
        child: NodeId,
    ) -> Result<(), ContractError> {
        if self.scene.nodes.get(child).and_then(|node| node.parent) != Some(parent) {
            return Err(ContractError::NotAChild(child));
        }
        if let Some(inserted) = self.inserted.last_mut()
            && !inserted.insert(child)
        {
            return Err(ContractError::ChildTwice(child));
        }
        if !self.is_mask(child) {
            self.emit_node(writer, child);
        }
        Ok(())
    }
}

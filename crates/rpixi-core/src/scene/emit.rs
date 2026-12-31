use std::collections::HashSet;
use std::rc::Rc;

use slotmap::SlotMap;

use super::{Node, Scene};
use crate::bounds::Bounds;
use crate::interface::{
    ChildEmitter, ContractError, EmitContext, FrameError, FrameReport, InstructionSet,
    InstructionWriter, Mask, MaskMethod, NodeId, NodeKind, NodeSlot, NodeState, RenderGroupId,
    SectionKind,
};

impl Scene {
    pub(super) fn emit_group(
        &mut self,
        id: RenderGroupId,
        root: NodeId,
        frame: &HashSet<NodeId>,
        report: &mut FrameReport,
    ) {
        let Some(group) = self.groups.get_mut(id) else {
            return;
        };
        let old = std::mem::take(&mut group.instructions);
        for state in old.nodes() {
            if let Some(node) = self.nodes.get_mut(state.node) {
                node.view.slots.retain(|(group, _)| *group != id);
            }
        }
        let (instructions, slots) = self.emit(old, root, frame, false, report);
        for (node, slot) in slots {
            if let Some(node) = self.nodes.get_mut(node) {
                node.view.slots.push((id, slot));
            }
        }
        if let Some(group) = self.groups.get_mut(id) {
            group.instructions = instructions;
        }
    }

    /// Writes the instructions of a node with everything below it that is in `frame`. Reuses the memory of
    /// `old`.
    pub(super) fn emit(
        &self,
        old: InstructionSet,
        root: NodeId,
        frame: &HashSet<NodeId>,
        merge_groups: bool,
        report: &mut FrameReport,
    ) -> (InstructionSet, Vec<(NodeId, NodeSlot)>) {
        let mut emitter = Emitter {
            nodes: &self.nodes,
            frame,
            merge_groups,
            masks: self.masks(),
            active_masks: Vec::new(),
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

    fn masks(&self) -> HashSet<NodeId> {
        let masks = self.nodes.values().filter_map(|node| node.effects.mask);
        masks.map(|mask| mask.node).collect()
    }

    /// Keeps the bounds and filters of sections up to date.
    pub(super) fn update_sections(&mut self, nodes: &[NodeId]) {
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
                match &section.kind {
                    SectionKind::Mask { method, .. } => {
                        if *method != MaskMethod::Stencil
                            && let Some(mask) = node.effects.mask
                            && let Some(mask_node) = self.nodes.get(mask.node)
                        {
                            bounds = self.content_bounds(owner, transform);
                            mask_bounds =
                                self.content_bounds(mask.node, mask_node.inherited.transform);
                        }
                    }
                    SectionKind::Filter { filters } => {
                        match &node.effects.filter_area {
                            Some(area) => bounds.add_rect(area, Some(&transform)),
                            None => bounds = self.content_bounds(owner, transform),
                        }
                        new_filters = node.effects.filters.clone();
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
                changes.push((index, bounds, mask_bounds, new_filters));
            }
            let content = group
                .cache
                .map(|_| self.content_bounds(*id, crate::math::Matrix::IDENTITY));
            let Some(group) = self.groups.get_mut(group_id) else {
                continue;
            };
            for (index, bounds, mask_bounds, filters) in changes {
                let set = &mut group.instructions;
                set.set_section_bounds(index, bounds, mask_bounds);
                if let Some(filters) = filters {
                    set.set_filters(index, filters);
                }
            }
            if let Some(content) = content {
                group.bounds = content;
            }
        }
    }
}

struct Emitter<'a> {
    nodes: &'a SlotMap<NodeId, Node>,
    /// Nodes that were prepared and validated. All others are left out.
    frame: &'a HashSet<NodeId>,
    /// Whether everything goes into one set.
    merge_groups: bool,
    /// Nodes that are only drawn as masks.
    masks: HashSet<NodeId>,
    /// Masks that are being emitted. They cannot be masked by themselves.
    active_masks: Vec<NodeId>,
    /// For each view that is being emitted, the children it has inserted.
    inserted: Vec<Vec<NodeId>>,
    slots: Vec<(NodeId, NodeSlot)>,
}

impl Emitter<'_> {
    fn emit_node(&mut self, writer: &mut InstructionWriter, id: NodeId) {
        if !self.frame.contains(&id) {
            return;
        }
        match self.nodes.get(id).and_then(|node| node.group) {
            Some(group) if !self.merge_groups => writer.group(group),
            _ => self.emit_content(writer, id),
        }
    }

    fn emit_content(&mut self, writer: &mut InstructionWriter, id: NodeId) {
        let Some(node) = self.nodes.get(id) else {
            return;
        };
        let mask = node.effects.mask.filter(|mask| {
            self.nodes.contains_key(mask.node) && !self.active_masks.contains(&mask.node)
        });
        let has_effects =
            mask.is_some() || node.effects.color_mask.is_some() || node.effects.has_filters();
        let view = node.kind.view();
        if view.is_none() && !has_effects {
            self.emit_children(writer, node, &[]);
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
            self.active_masks.push(mask.node);
            self.emit_node(writer, mask.node);
            self.active_masks.pop();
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

        self.inserted.push(Vec::new());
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

    fn emit_children(&mut self, writer: &mut InstructionWriter, node: &Node, except: &[NodeId]) {
        for &child in &node.children {
            if !except.contains(&child) && !self.masks.contains(&child) {
                self.emit_node(writer, child);
            }
        }
    }

    fn mask_section(&self, mask: &Mask) -> SectionKind {
        let is_sprite = self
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
        if self.nodes.get(child).and_then(|node| node.parent) != Some(parent) {
            return Err(ContractError::NotAChild(child));
        }
        let inserted = self.inserted.last_mut();
        if let Some(inserted) = inserted {
            if inserted.contains(&child) {
                return Err(ContractError::ChildTwice(child));
            }
            inserted.push(child);
        }
        if !self.masks.contains(&child) {
            self.emit_node(writer, child);
        }
        Ok(())
    }
}

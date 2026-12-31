use std::collections::HashSet;

use super::{Callback, Inherited, Node, Scene, Values};
use crate::interface::{
    Counters, FrameError, FrameErrorKind, FrameInput, FrameReport, InstructionSet, NodeId,
    NodeKind, OnRenderContext, Pending, Preload, PrepareContext, RenderFrame, RenderGroup,
    RenderGroups, Revision, SceneError, Structure, TextureId, UpdateContext, ValidateContext,
    ViewInputs, ViewServices,
};
use crate::math::Matrix;

/// The last frame, for renderers.
#[derive(Clone, Copy)]
pub(super) struct CurrentFrame {
    root: NodeId,
    resolution: f32,
    counters: Counters,
}

/// The order of steps in here is part of the interface.
impl Scene {
    /// Brings the instructions up to date with the scene.
    pub fn update(&mut self, input: &FrameInput) -> FrameReport {
        let mut report = std::mem::take(&mut self.pending);
        self.frame = None;
        self.run_callbacks(input);
        if let Err(error) = self.set_render_group(input.root, true) {
            report.errors.push(FrameError {
                node: None,
                kind: error.into(),
            });
            return report;
        }
        self.resolution = input.resolution;

        let nodes = &self.nodes;
        self.resources
            .maintain(&mut self.textures, &|node| nodes.contains_key(node));
        self.collect_changes();

        let shown = self.prepare(input.root, Some(input.root), false, &mut report);
        self.inherit(&shown, true);
        self.find_masks(&shown);
        self.move_instructions(&shown);
        self.validate(&shown, Some(input.root), &mut report);
        self.write_instructions(&shown, &mut report);
        self.update_sections(&shown, input.root);

        self.report_late_changes(&mut report);
        self.frame = Some(CurrentFrame {
            root: input.root,
            resolution: input.resolution,
            counters: report.counters,
        });
        report
    }

    /// What renderers draw. `None` if the root of the last frame is hidden or gone, then the target should
    /// stay as it is.
    pub fn render_frame(&mut self) -> Option<RenderFrame<'_>> {
        let frame = self.frame?;
        let root = self.nodes.get(frame.root).filter(|root| root.visible)?;
        Some(RenderFrame {
            root: root.group?,
            groups: &self.groups,
            textures: &mut self.textures,
            resolution: frame.resolution,
            counters: frame.counters,
        })
    }

    /// Lets the views of a node and of everything below it do their expensive work before they are shown,
    /// such as filling a glyph atlas. Works for hidden nodes and for nodes without a parent.
    ///
    /// The instructions of the scene stay as they are, and resources are not maintained. What the views
    /// reported is taken into account in the next frame.
    pub fn preload(&mut self, node: NodeId) -> Result<Preload, SceneError> {
        self.node(node)?;
        let mut report = FrameReport::default();
        self.collect_changes();
        let mut around = self.prepare_parents(node, None, &mut report);
        let nodes = self.prepare(node, None, true, &mut report);
        around.extend(&nodes);
        self.inherit(&around, false);
        self.validate(&nodes, None, &mut report);
        self.report_late_changes(&mut report);

        let old = InstructionSet::default();
        let (instructions, _) = self.emit(old, node, true, &mut report);
        let mut groups = RenderGroups::default();
        let root = groups.insert(RenderGroup {
            instructions,
            ..RenderGroup::default()
        });
        Ok(Preload {
            report,
            groups,
            root,
            resolution: self.resolution,
        })
    }

    /// Prepares what the bounds of a node depend on.
    pub(super) fn prepare_query(&mut self, node: NodeId) -> Result<(), SceneError> {
        self.node(node)?;
        let mut report = std::mem::take(&mut self.pending);
        self.collect_changes();
        self.prepare_parents(node, None, &mut report);
        self.prepare(node, None, true, &mut report);
        self.pending = report;
        Ok(())
    }

    fn run_callbacks(&mut self, input: &FrameInput) {
        let mut waiting = self.subtree(input.root);
        waiting.retain(|node| {
            let node = self.nodes.get(*node);
            node.is_some_and(|node| matches!(node.on_render, Callback::Set(_)))
        });
        for id in waiting {
            // An earlier callback may have removed it.
            if !self.is_inside(id, input.root) {
                continue;
            }
            let Some(node) = self.nodes.get_mut(id) else {
                continue;
            };
            let Callback::Set(mut callback) = std::mem::take(&mut node.on_render) else {
                continue;
            };
            node.on_render = Callback::Running;
            callback(
                self,
                &OnRenderContext {
                    node: id,
                    delta_ms: input.delta_ms,
                    resolution: input.resolution,
                },
            );
            if let Some(node) = self.nodes.get_mut(id)
                && matches!(node.on_render, Callback::Running)
            {
                node.on_render = Callback::Set(callback);
            }
        }
    }

    /// Finds the views that depend on something that changed outside of them.
    fn collect_changes(&mut self) {
        for node in self.queue.take() {
            if let Some(node) = self.nodes.get_mut(node) {
                node.view.prepared = false;
            }
        }

        let mut changed = Vec::new();
        for (key, seen) in &mut self.versions {
            let version = self.resources.version(*key);
            if *seen != version {
                *seen = version;
                changed.push(*key);
            }
        }
        let resized = self.textures.pending_layouts(self.layouts);
        self.layouts = self.textures.layout_revision();
        if changed.is_empty() && resized == Pending::Nothing {
            return;
        }
        for node in self.nodes.values_mut() {
            let view = &mut node.view;
            for (inputs, done) in [
                (&mut view.prepare_inputs, &mut view.prepared),
                (&mut view.validate_inputs, &mut view.validated),
            ] {
                let new_version = inputs.resources.iter().any(|key| changed.contains(key));
                let new_size = depends_on(inputs, &resized);
                *done &= !new_version && !new_size;
                if new_size {
                    inputs.textures.retain(|id| self.textures.contains(*id));
                }
            }
        }
    }

    fn report_late_changes(&self, report: &mut FrameReport) {
        let mut late = |name| {
            report.errors.push(FrameError {
                node: None,
                kind: FrameErrorKind::LateVersion(name),
            });
            report.needs_frame = true;
        };
        for (key, seen) in &self.versions {
            if self.resources.version(*key) != *seen {
                late(key.name());
            }
        }
        // A view may resize its own texture, so this is no mistake.
        let resized = self.textures.pending_layouts(self.layouts);
        report.needs_frame |= !self.queue.is_empty()
            || resized != Pending::Nothing
                && self.nodes.values().any(|node| {
                    depends_on(&node.view.prepare_inputs, &resized)
                        || depends_on(&node.view.validate_inputs, &resized)
                });
    }

    /// Prepares the views that decide where a node is. Returns its parents up to `top`, topmost first.
    fn prepare_parents(
        &mut self,
        node: NodeId,
        top: Option<NodeId>,
        report: &mut FrameReport,
    ) -> Vec<NodeId> {
        let parent = |node: NodeId| self.parent(node).filter(|_| Some(node) != top);
        let mut parents: Vec<_> =
            std::iter::successors(parent(node), |node| parent(*node)).collect();
        parents.reverse();
        for &parent in &parents {
            self.prepare_view(parent, top, report);
        }
        parents
    }

    /// Returns the nodes that take part in the frame, parents first. Masks without a parent follow the node
    /// that uses them.
    fn prepare(
        &mut self,
        start: NodeId,
        top: Option<NodeId>,
        hidden: bool,
        report: &mut FrameReport,
    ) -> Vec<NodeId> {
        self.current = Revision::next();
        let mut done = Vec::new();
        let mut masks = HashSet::new();
        let mut followed = Vec::new();
        let mut stack = vec![start];
        while let Some(id) = stack.pop() {
            // Whether the view around the first node shows it does not matter here.
            let is_shown =
                |node: &Node| hidden || node.visible && (id == start || node.placement.visible);
            if !self.nodes.get(id).is_some_and(is_shown) {
                continue;
            }
            self.prepare_view(id, top, report);
            done.push(id);
            if let Some(node) = self.nodes.get_mut(id) {
                node.shown_in = Some(self.current);
                stack.extend(node.children.iter().rev());
                let filters = node.effects.filters.as_deref().unwrap_or_default();
                followed.extend(filters.iter().filter_map(|filter| filter.follow));
                let mask = node.effects.mask.map(|mask| mask.node);
                stack.extend(mask.filter(|mask| {
                    self.parent(*mask).is_none() && *mask != start && masks.insert(*mask)
                }));
            }
        }
        for node in followed {
            // It may be hidden.
            self.prepare_parents(node, top, report);
        }
        done
    }

    fn prepare_view(&mut self, id: NodeId, top: Option<NodeId>, report: &mut FrameReport) {
        let Some(node) = self.nodes.get(id) else {
            return;
        };
        if node.kind.view().is_none() {
            return;
        }
        let state = &node.view;
        let mut values = Values {
            resolution: self.resolution,
            ..state.prepared_with
        };
        if state.prepare_inputs.world_transform {
            values.world_transform = Self::world_transform(&self.nodes, id, top);
        }
        if state.prepared && !values.differ_in(&state.prepared_with, &state.prepare_inputs) {
            return;
        }

        // The view is taken out, so that it can use the scene.
        let Some(node) = self.nodes.get_mut(id) else {
            return;
        };
        let mut kind = std::mem::replace(&mut node.kind, NodeKind::Container);
        let mut inputs = std::mem::take(&mut node.view.prepare_inputs);
        let nodes = &self.nodes;
        let world_transform = || Self::world_transform(nodes, id, top);
        let services = ViewServices {
            textures: &mut self.textures,
            resources: &self.resources,
            queue: &self.queue,
            counters: &mut report.counters,
            errors: &mut report.errors,
            resolution: self.resolution,
        };
        let children = nodes.get(id).map_or(&[][..], |node| &node.children);
        let is_child = |child| nodes.get(child).is_some_and(|node| node.parent == Some(id));
        let mut ctx = PrepareContext::new(id, services, &world_transform, children, &is_child);
        if let Some(view) = kind.view_mut() {
            view.prepare(&mut ctx);
        }
        let placements = ctx.finish(&mut inputs);
        if inputs.world_transform {
            values.world_transform = world_transform();
        }
        self.watch(&inputs);
        if let Some(node) = self.nodes.get_mut(id) {
            node.kind = kind;
            node.view.prepared = true;
            node.view.validated = false;
            node.view.in_use = true;
            node.view.prepare_inputs = inputs;
            node.view.prepared_with = values;
        }
        for (child, placement) in placements {
            if let Some(node) = self.nodes.get_mut(child) {
                let shown = node.is_shown();
                node.placement = placement;
                if shown != node.is_shown() {
                    self.structure_changed(child);
                }
            }
        }
    }

    /// Remembers the versions of resources that are used for the first time.
    fn watch(&mut self, inputs: &ViewInputs) {
        for key in &inputs.resources {
            if !self.versions.iter().any(|(other, _)| other == key) {
                self.versions.push((*key, self.resources.version(*key)));
            }
        }
    }

    /// Computes transforms, tint, alpha and blend modes. The first node inherits nothing, and is not placed by the
    /// view around it either.
    fn inherit(&mut self, nodes: &[NodeId], update_groups: bool) {
        for &id in nodes {
            let Some(node) = self.nodes.get(id) else {
                continue;
            };
            let is_first = Some(&id) == nodes.first();
            let from = node
                .parent
                .filter(|_| !is_first)
                .and_then(|parent| self.nodes.get(parent))
                .map_or_else(Inherited::default, |parent| parent.inherited);
            let (local, alpha) = if is_first {
                (node.transform, node.alpha)
            } else {
                (node.local_transform(), node.placement.alpha * node.alpha)
            };
            let mut own = Inherited {
                world_transform: from.world_transform,
                surface_transform: from.surface_transform,
                transform: from.transform,
                tint: multiply(from.tint, node.tint),
                alpha: from.alpha * alpha,
                total_tint: multiply(from.total_tint, node.tint),
                total_alpha: from.total_alpha * alpha,
                blend: node.blend.or(from.blend),
            };
            own.world_transform.append(&local);
            own.surface_transform.append(&local);
            own.transform.append(&local);
            if let Some(group) = node.group.and_then(|group| self.groups.get_mut(group)) {
                if update_groups {
                    group.transform = own.surface_transform;
                    group.tint = own.total_tint;
                    group.alpha = own.total_alpha;
                    group.blend = own.blend;
                }
                own = if group.cache.is_some() {
                    // Its texture is drawn with transform, tint, alpha and blend mode as a whole.
                    Inherited {
                        world_transform: own.world_transform,
                        ..Inherited::default()
                    }
                } else {
                    Inherited {
                        surface_transform: if is_first {
                            Matrix::IDENTITY
                        } else {
                            own.surface_transform
                        },
                        transform: Matrix::IDENTITY,
                        tint: [255; 3],
                        alpha: 1.0,
                        ..own
                    }
                };
            }
            if let Some(node) = self.nodes.get_mut(id) {
                node.inherited = own;
            }
        }
    }

    /// Masks can appear and disappear together with the nodes around them.
    fn find_masks(&mut self, nodes: &[NodeId]) {
        for &id in nodes {
            let mask = self.nodes.get(id).and_then(|node| node.effects.mask);
            let has_mask = mask.is_some_and(|mask| self.is_current(mask.node));
            if let Some(node) = self.nodes.get_mut(id)
                && std::mem::replace(&mut node.has_mask, has_mask) != has_mask
            {
                self.structure_changed(id);
            }
        }
    }

    /// Whether the node takes part in the current frame.
    pub(super) fn is_current(&self, node: NodeId) -> bool {
        let node = self.nodes.get(node);
        node.is_some_and(|node| node.shown_in == Some(self.current))
    }

    /// Passes transforms, tint and alpha on to the instructions that stay. Another blend mode needs new ones.
    fn move_instructions(&mut self, nodes: &[NodeId]) {
        for (_, group) in self.groups.iter_mut() {
            group.instructions.begin_frame();
        }
        for node in nodes.iter().filter_map(|id| self.nodes.get(*id)) {
            for (id, slot) in &node.view.slots {
                if self.outdated.contains(id) {
                    continue;
                }
                let Some(group) = self.groups.get_mut(*id) else {
                    continue;
                };
                let Inherited {
                    transform,
                    tint,
                    alpha,
                    blend,
                    ..
                } = node.inherited;
                let set = &mut group.instructions;
                if set.nodes().get(slot.index()).map(|state| state.blend) == Some(blend) {
                    set.set_node(*slot, transform, tint, alpha, node.round_pixels);
                } else {
                    self.outdated.insert(*id);
                }
            }
        }
    }

    fn validate(&mut self, nodes: &[NodeId], top: Option<NodeId>, report: &mut FrameReport) {
        for &id in nodes {
            let Some(node) = self.nodes.get(id) else {
                continue;
            };
            let state = &node.view;
            let values = Values {
                resolution: self.resolution,
                world_transform: node.inherited.world_transform,
                alpha: node.inherited.total_alpha,
                blend: node.inherited.blend,
            };
            if node.kind.view().is_none()
                || state.validated
                    && !values.differ_in(&state.validated_with, &state.validate_inputs)
            {
                continue;
            }

            let Some(node) = self.nodes.get_mut(id) else {
                continue;
            };
            let mut kind = std::mem::replace(&mut node.kind, NodeKind::Container);
            let mut inputs = std::mem::take(&mut node.view.validate_inputs);
            let nodes = &self.nodes;
            let world_transform = || Self::world_transform(nodes, id, top);
            let services = ViewServices {
                textures: &mut self.textures,
                resources: &self.resources,
                queue: &self.queue,
                counters: &mut report.counters,
                errors: &mut report.errors,
                resolution: self.resolution,
            };
            let mut ctx =
                ValidateContext::new(id, services, &world_transform, values.alpha, values.blend);
            let structure = match kind.view_mut() {
                Some(view) => view.validate(&mut ctx),
                None => Structure::Unchanged,
            };
            ctx.finish(&mut inputs);
            self.watch(&inputs);
            if let Some(node) = self.nodes.get_mut(id) {
                node.kind = kind;
                node.view.validated = true;
                node.view.written = false;
                node.view.validate_inputs = inputs;
                node.view.validated_with = values;
            }
            if structure == Structure::Changed {
                self.structure_changed(id);
            }
        }
    }

    fn write_instructions(&mut self, nodes: &[NodeId], report: &mut FrameReport) {
        for &id in nodes {
            self.update_view(id, report);
        }
        for &id in nodes {
            if let Some(group) = self.render_group(id)
                && self.outdated.remove(&group)
            {
                self.emit_group(group, id, report);
                report.rebuilt_groups.push(group);
            }
        }
        for id in nodes {
            if let Some(node) = self.nodes.get_mut(*id) {
                node.view.written = true;
            }
        }
    }

    /// Lets a view write into the instructions that contain it already.
    fn update_view(&mut self, id: NodeId, report: &mut FrameReport) {
        let Some(node) = self.nodes.get(id).filter(|node| !node.view.written) else {
            return;
        };
        let Some(view) = node.kind.view() else {
            return;
        };
        for (group_id, slot) in &node.view.slots {
            if self.outdated.contains(group_id) {
                continue;
            }
            let Some(group) = self.groups.get_mut(*group_id) else {
                continue;
            };
            let mut ctx = UpdateContext::new(id, *slot, &mut group.instructions);
            view.update(&mut ctx);
            let failed = ctx.finish();
            if !failed.is_empty() {
                self.outdated.insert(*group_id);
            }
            let failed = failed.into_iter().map(|error| FrameError {
                node: Some(id),
                kind: error.into(),
            });
            report.errors.extend(failed);
            report.updated_views.push(id);
        }
    }
}

/// Whether a view has looked at a texture that got another size or is gone.
fn depends_on(inputs: &ViewInputs, resized: &Pending<'_, TextureId>) -> bool {
    match resized {
        Pending::Nothing => false,
        Pending::Parts(parts) => parts.iter().any(|(_, id)| inputs.textures.contains(id)),
        Pending::Everything => !inputs.textures.is_empty(),
    }
}

/// Multiplies like PixiJS, which drops the fraction.
fn multiply(a: [u8; 3], b: [u8; 3]) -> [u8; 3] {
    std::array::from_fn(|i| (u16::from(a[i]) * u16::from(b[i]) / 255) as u8)
}

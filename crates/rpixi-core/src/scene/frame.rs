use super::{Callback, Inherited, Scene, Values};
use crate::interface::{
    Counters, FrameError, FrameErrorKind, FrameInput, FrameReport, InstructionSet, NodeId,
    NodeKind, OnRenderContext, Pending, Preload, PrepareContext, RenderFrame, RenderGroup,
    RenderGroupId, RenderGroups, SceneError, Structure, TextureId, UpdateContext, ValidateContext,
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
        self.move_instructions(&shown);
        self.validate(&shown, Some(input.root), &mut report);
        self.write_instructions(&shown, &mut report);
        self.update_sections(&shown);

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
        let root = self.nodes.get(frame.root).filter(|root| root.is_shown())?;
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
        let mut around = self.prepare_parents(node, &mut report);
        let nodes = self.prepare(node, None, true, &mut report);
        around.extend(&nodes);
        self.inherit(&around, false);
        self.validate(&nodes, None, &mut report);
        self.report_late_changes(&mut report);

        let frame = nodes.into_iter().collect();
        let old = InstructionSet::default();
        let (instructions, _) = self.emit(old, node, &frame, true, &mut report);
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
        self.prepare_parents(node, &mut report);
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
            let mut callback = match std::mem::replace(&mut node.on_render, Callback::Running) {
                Callback::Set(callback) => callback,
                other => {
                    node.on_render = other;
                    continue;
                }
            };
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

    /// Returns the parents, topmost first.
    fn prepare_parents(&mut self, node: NodeId, report: &mut FrameReport) -> Vec<NodeId> {
        let mut parents: Vec<_> =
            std::iter::successors(self.parent(node), |node| self.parent(*node)).collect();
        parents.reverse();
        for &parent in &parents {
            self.prepare_view(parent, None, report);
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
        let mut done = Vec::new();
        let mut stack = vec![start];
        while let Some(id) = stack.pop() {
            if !self
                .nodes
                .get(id)
                .is_some_and(|node| hidden || node.is_shown())
            {
                continue;
            }
            self.prepare_view(id, top, report);
            done.push(id);
            if let Some(node) = self.nodes.get(id) {
                stack.extend(node.children.iter().rev());
                stack.extend(node.effects.mask.map(|mask| mask.node).filter(|mask| {
                    self.parent(*mask).is_none() && !done.contains(mask) && !stack.contains(mask)
                }));
            }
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
        let mut ctx = PrepareContext::new(id, services, &world_transform, children);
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

    /// Computes transforms, tint, alpha and blend modes. The first node inherits nothing.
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
            let local = node.local_transform();
            let alpha = node.placement.alpha * node.alpha;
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

    /// Passes transforms, tint and alpha on to the instructions that stay.
    fn move_instructions(&mut self, nodes: &[NodeId]) {
        for group in self.groups_in(nodes) {
            if let Some(group) = self.groups.get_mut(group) {
                group.instructions.begin_frame();
            }
        }
        for node in nodes.iter().filter_map(|id| self.nodes.get(*id)) {
            for (group, slot) in &node.view.slots {
                if !self.outdated.contains(group)
                    && let Some(group) = self.groups.get_mut(*group)
                {
                    let Inherited {
                        transform,
                        tint,
                        alpha,
                        ..
                    } = node.inherited;
                    let round = node.round_pixels;
                    let set = &mut group.instructions;
                    set.set_node(*slot, transform, tint, alpha, round);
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
        for group in self.groups_in(nodes) {
            if !self.outdated.contains(&group) {
                self.update_group(group, nodes, report);
            }
        }
        let frame = nodes.iter().copied().collect();
        for &id in nodes {
            if let Some(group) = self.render_group(id)
                && self.outdated.remove(&group)
            {
                self.emit_group(group, id, &frame, report);
                report.rebuilt_groups.push(group);
            }
        }
        for id in nodes {
            if let Some(node) = self.nodes.get_mut(*id) {
                node.view.written = true;
            }
        }
    }

    fn update_group(&mut self, id: RenderGroupId, nodes: &[NodeId], report: &mut FrameReport) {
        let Some(group) = self.groups.get_mut(id) else {
            return;
        };
        for &node_id in nodes {
            let Some(node) = self.nodes.get(node_id).filter(|node| !node.view.written) else {
                continue;
            };
            let Some(view) = node.kind.view() else {
                continue;
            };
            for (_, slot) in node.view.slots.iter().filter(|(group, _)| *group == id) {
                let mut ctx = UpdateContext::new(node_id, *slot, &mut group.instructions);
                view.update(&mut ctx);
                let failed = ctx.finish();
                if !failed.is_empty() {
                    self.outdated.insert(id);
                }
                report
                    .errors
                    .extend(failed.into_iter().map(|error| FrameError {
                        node: Some(node_id),
                        kind: error.into(),
                    }));
                report.updated_views.push(node_id);
            }
        }
    }

    pub(super) fn groups_in(&self, nodes: &[NodeId]) -> Vec<RenderGroupId> {
        let groups = nodes.iter().filter_map(|id| self.render_group(*id));
        groups.collect()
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

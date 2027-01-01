use std::collections::HashMap;

use super::Scene;
use super::dependencies::Dependencies;
use super::emit::{Emitter, Place};
use super::masks::{Hidden, copied_state};
use super::node::{Callback, Flags, Inputs, ManyInputs, Node, State, Values};
use super::space::{Space, Spaces};
use super::sprite::Sprite;
use crate::interface::{
    BlendMode, Counters, FrameError, FrameErrorKind, FrameInput, FrameReport, InstructionSet,
    NodeId, NodeKind, NodeSlot, OnRenderContext, Placement, Preload, PrepareContext, RenderFrame,
    RenderGroup, RenderGroups, SceneError, Structure, TextureLibrary, UpdateContext,
    ValidateContext, View, ViewInputs, ViewServices,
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
    /// Brings the instructions up to date with the scene. The cost depends on what changed since the last frame
    /// with this root, not on the size of the scene.
    ///
    /// Callbacks from `set_on_render` cannot call it. That is reported, changes nothing, and the frame they belong to
    /// goes on.
    pub fn update(&mut self, input: &FrameInput) -> FrameReport {
        if self.in_callbacks {
            let mut report = FrameReport::default();
            report.errors.push(FrameError {
                node: None,
                kind: FrameErrorKind::UpdateInCallback,
            });
            return report;
        }
        let mut report = std::mem::take(&mut self.pending);
        if let Some(last) = self.root.filter(|last| *last != input.root) {
            self.remember_visible(last);
        }
        self.frame = None;
        self.run_callbacks(input);
        if let Some(last) = self.root.filter(|last| *last != input.root)
            && self.nodes.get(last).is_some_and(Node::is_layer)
        {
            // Layers only have a render group while they are the root.
            _ = self.change_render_group(last, false);
        }
        if let Err(error) = self.change_render_group(input.root, true) {
            report.errors.push(FrameError {
                node: None,
                kind: error.into(),
            });
            return report;
        }

        let nodes = &self.nodes;
        self.resources
            .maintain(&mut self.textures, &|node| nodes.contains_key(node));
        self.fit_sprites(true);
        self.collect_changes();
        let root_changed = self.root.replace(input.root) != Some(input.root);
        let resolution_changed = self.resolution.to_bits() != input.resolution.to_bits();
        self.resolution = input.resolution;
        if self.work || root_changed || resolution_changed {
            self.work = false;
            self.run += 1;
            self.bring_up_to_date(input.root, &mut report);
            self.remember_hidden(input.root);
        }

        self.report_late_changes(&mut report);
        self.frame = Some(CurrentFrame {
            root: input.root,
            resolution: input.resolution,
            counters: report.counters,
        });
        report
    }

    fn bring_up_to_date(&mut self, root: NodeId, report: &mut FrameReport) {
        self.clean_lists();
        self.sort_changed_children();
        self.settle_all(root);
        let mut views = self.prepare(root, report);
        self.prepare_followed(root, report);
        self.find_portals(&mut views);
        self.place_groups();
        self.validate(&views, root, report);
        self.sort_layers();
        self.write_states();
        for position in 0..self.below_root.len() {
            let index = self.below_root[position];
            if self.is_active(index) {
                self.update_copies(index);
            }
        }
        self.update_views(&views, report);
        for position in 0..self.below_root.len() {
            let index = self.below_root[position];
            // Nobody refers to the instructions of those that are inlined.
            let is_wanted = |space: &Space| space.active && space.outdated && !space.inlined;
            if self.spaces.get(index).is_some_and(is_wanted) {
                self.emit_space(index, report);
            }
        }
        self.update_sections(root);
        for position in 0..self.below_root.len() {
            let index = self.below_root[position];
            let is_current = |space: &&mut Space| space.active && !space.inlined;
            if let Some(space) = self.spaces.get_mut(index).filter(is_current) {
                space.last_run = self.run;
            }
        }
        self.todo = views;
        self.todo.clear();
    }

    pub(super) fn is_active(&self, index: u32) -> bool {
        self.spaces.get(index).is_some_and(|space| space.active)
    }

    /// What renderers draw. `None` if the root of the last frame is hidden or gone, then the target should
    /// stay as it is.
    pub fn render_frame(&mut self) -> Option<RenderFrame<'_>> {
        let frame = self.frame?;
        let is_visible = self.nodes.get(frame.root)?.has(Flags::VISIBLE);
        Some(RenderFrame {
            root: self.render_group(frame.root).filter(|_| is_visible)?,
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
        Ok(self.collect_preload(node, false))
    }

    /// Like [`Self::preload`], but only uploads this view, without its children,
    /// masks or effects. Pass the resolution of the intended first draw. This
    /// leaves the resolution and instructions of the current frame unchanged.
    pub fn preload_view(&mut self, node: NodeId, resolution: f32) -> Result<Preload, SceneError> {
        self.node(node)?;
        let previous = std::mem::replace(&mut self.resolution, resolution);
        let preload = self.collect_preload(node, true);
        self.resolution = previous;
        Ok(preload)
    }

    fn collect_preload(&mut self, node: NodeId, single_view: bool) -> Preload {
        let mut report = FrameReport::default();
        self.collect_changes();
        self.prepare_parents(node, None, &mut report);

        // The node inherits what is around it, but is drawn without that.
        let mut around = State::default();
        let mut next = self.parent(node);
        while let Some(parent) = next.and_then(|id| self.nodes.get(id)) {
            let state = self.inner_state(parent, parent.placed_state());
            around = state.inherited(&around);
            next = parent.parent;
        }
        let mut start = State::START;
        start.paint.blend = around.paint.blend.or(BlendMode::Normal);
        let mut states = HashMap::new();
        let mut order = Vec::new();
        let mut stack = vec![(node, start)];
        while let Some((id, around)) = stack.pop() {
            if states.contains_key(&id) {
                continue;
            }
            self.prepare_view(id, None, &mut report);
            let Some(node) = self.nodes.get(id) else {
                continue;
            };
            let state = around.inherited(&node.placed_state());
            states.insert(id, state);
            order.push(id);
            if single_view {
                break;
            }
            let inner = self.inner_state(node, state);
            let children = node.children.as_slice().iter().rev();
            stack.extend(children.map(|child| (*child, inner)));
            let mask = self.mask(id).map(|mask| mask.node);
            let mask = mask.filter(|mask| self.parent(*mask).is_none());
            stack.extend(mask.map(|mask| (mask, State::START)));
        }
        for &id in &order {
            if self.nodes.get(id).is_some_and(|node| node.has(Flags::VIEW)) {
                let state = states.get(&id).copied().unwrap_or_default();
                let paint = around.paint.with(&state.paint);
                let values = Values {
                    resolution: self.resolution,
                    alpha: paint.alpha,
                    blend: state.paint.blend,
                    ..Values::default()
                };
                self.validate_view(id, values, None, &mut report);
                // The instructions of the scene do not have it yet.
                self.queue_view(id);
                self.work = true;
            }
        }
        self.report_late_changes(&mut report);

        let mut emitter = Emitter::new(self, u32::MAX);
        emitter.states = Some(&states);
        emitter.single_view = single_view;
        let instructions = emitter.write(InstructionSet::default(), node, &mut report);
        let mut groups = RenderGroups::default();
        let root = groups.insert(RenderGroup {
            instructions,
            ..RenderGroup::default()
        });
        Preload {
            report,
            groups,
            root,
            resolution: self.resolution,
        }
    }

    fn run_callbacks(&mut self, input: &FrameInput) {
        if self.callbacks.is_empty() {
            return;
        }
        let revision = (self.tree_revision, self.callback_revision);
        let waiting = self.callbacks_in_order(input.root, revision);
        self.in_callbacks = true;
        for &id in &waiting {
            // An earlier callback may have removed it.
            if !self.is_inside(id, input.root) {
                continue;
            }
            let Some(extras) = self.nodes.get_mut(id).and_then(|node| node.extras.as_mut()) else {
                continue;
            };
            let Callback::Set(mut callback) = std::mem::take(&mut extras.on_render) else {
                continue;
            };
            extras.on_render = Callback::Running;
            callback(
                self,
                &OnRenderContext {
                    node: id,
                    delta_ms: input.delta_ms,
                    resolution: input.resolution,
                },
            );
            // It may have replaced the whole scene.
            self.in_callbacks = true;
            if let Some(extras) = self.nodes.get_mut(id).and_then(|node| node.extras.as_mut())
                && matches!(extras.on_render, Callback::Running)
            {
                extras.on_render = Callback::Set(callback);
            }
        }
        self.in_callbacks = false;
        self.ordered_callbacks = Some((input.root, revision, waiting));
    }

    /// The nodes with a callback below the root, in the order of the tree.
    fn callbacks_in_order(&mut self, root: NodeId, revision: (u64, u64)) -> Vec<NodeId> {
        if let Some((known_root, known, nodes)) = self.ordered_callbacks.take()
            && known_root == root
            && known == revision
        {
            return nodes;
        }
        self.clean_lists();
        let mut found: Vec<(Vec<u32>, NodeId)> = Vec::new();
        for &id in &self.callbacks {
            let is_set = self.nodes.get(id).is_some_and(|node| {
                let extras = node.extras.as_ref();
                extras.is_some_and(|extras| matches!(extras.on_render, Callback::Set(_)))
            });
            if !is_set {
                continue;
            }
            let mut path = Vec::new();
            let mut next = Some(id);
            while let Some(node) = next.filter(|node| *node != root) {
                next = self.parent(node);
                if let Some(parent) = next {
                    path.push(self.child_position(parent, node).unwrap_or(0) as u32);
                }
            }
            if next == Some(root) {
                path.reverse();
                found.push((path, id));
            }
        }
        found.sort_unstable();
        found.into_iter().map(|(_, id)| id).collect()
    }

    /// Finds the views that depend on something that changed outside of them, before anyone looks at them.
    pub(super) fn collect_changes(&mut self) {
        self.fit_sprites(false);
        if !self.queue.is_empty() {
            for node in self.queue.take() {
                self.view_changed(node);
            }
        }
        if self
            .dependencies
            .have_changes(&self.resources, &self.textures)
        {
            let mut found = std::mem::take(&mut self.stack);
            let start = found.len();
            self.dependencies
                .collect(&mut self.nodes, &self.resources, &self.textures, &mut found);
            for &id in &found[start..] {
                self.queue_view(id);
                self.bounds_changed(Some(id));
                self.work = true;
            }
            found.truncate(start);
            self.stack = found;
        }
    }

    fn report_late_changes(&mut self, report: &mut FrameReport) {
        for name in self.dependencies.late_resources(&self.resources) {
            report.errors.push(FrameError {
                node: None,
                kind: FrameErrorKind::LateVersion(name),
            });
            report.needs_frame = true;
        }
        // A view may resize its own texture, so this is no mistake.
        report.needs_frame |=
            !self.queue.is_empty() || self.dependencies.has_late_textures(&self.textures);
    }

    /// Lets the view of a node run in the next frame.
    pub(super) fn view_changed(&mut self, node: NodeId) {
        if let Some(entry) = self.nodes.get_mut(node)
            && entry.has(Flags::VIEW)
        {
            entry.flags.remove(Flags::PREPARED);
            self.work = true;
            self.queue_view(node);
            self.bounds_changed(Some(node));
        }
    }
}

/// Views that prepare.
impl Scene {
    /// Prepares all shown views that need it, parents first. Returns those that may have to be validated, too.
    fn prepare(&mut self, root: NodeId, report: &mut FrameReport) -> Vec<NodeId> {
        let mut views = std::mem::take(&mut self.todo);
        let mut next = 0;
        loop {
            for position in 0..self.below_root.len() {
                let index = self.below_root[position];
                if let Some(space) = self.spaces.get_mut(index).filter(|space| space.active) {
                    views.append(&mut space.stale);
                }
            }
            if next == views.len() {
                self.find_changed_readers(root, &mut views);
            }
            if next == views.len() {
                return views;
            }
            let mut kept = next;
            while let Some(&id) = views.get(next) {
                next += 1;
                if !self.finish_sprite(id, report) {
                    views[kept] = id;
                    kept += 1;
                    self.prepare_in_order(id, root, report);
                }
            }
            views.truncate(kept);
            next = kept;
        }
    }

    /// Does all steps for a sprite whose instructions stay. Returns whether that was possible. With many sprites, coming
    /// back to the nodes for every step takes longer than the steps themselves.
    fn finish_sprite(&mut self, id: NodeId, report: &mut FrameReport) -> bool {
        let Some(node) = self.nodes.get_mut(id) else {
            return true;
        };
        if !matches!(node.kind, NodeKind::Sprite(_))
            // Those around it have to run before it.
            || self.nests_views
            // New instructions contain it anyway.
            || !self.restructured.is_empty()
        {
            return false;
        }
        node.flags.remove(Flags::QUEUED);
        let mut old = Inputs::None;
        if !node.has(Flags::PREPARED) {
            old = prepare_sprite(&mut self.dependencies, &self.textures, id, node);
        }
        let mut target = UpdateTarget {
            id,
            spaces: &mut self.spaces,
            groups: &mut self.groups,
            run: self.run,
            report,
        };
        target.write_all(node, &self.copies, &self.hidden_masks);
        self.dependencies.release(&old, &mut self.nodes);
        true
    }

    /// Adds the views that have read something in `prepare` that is different now.
    fn find_changed_readers(&self, root: NodeId, views: &mut Vec<NodeId>) {
        for &id in &self.readers {
            if self.is_drawn(id) && self.has_changed_values(id, Some(root)) {
                views.push(id);
            }
        }
    }

    fn has_changed_values(&self, id: NodeId, top: Option<NodeId>) -> bool {
        let Some(Inputs::Many(inputs)) = self.nodes.get(id).map(|node| &node.inputs) else {
            return false;
        };
        let read = &inputs.prepare;
        !self
            .values_for_prepare(id, top, read)
            .are_as(&inputs.prepared_with, read)
    }

    /// What a view can read in `prepare`. The transform is only there if it has read that.
    fn values_for_prepare(&self, id: NodeId, top: Option<NodeId>, read: &ViewInputs) -> Values {
        Values {
            resolution: self.resolution,
            world_transform: if read.world_transform {
                self.chain_transform(id, top)
            } else {
                Matrix::IDENTITY
            },
            ..Values::default()
        }
    }

    pub(super) fn needs_prepare(&self, id: NodeId, top: Option<NodeId>) -> bool {
        self.nodes.get(id).is_some_and(|node| {
            node.has(Flags::VIEW)
                && (!node.has(Flags::PREPARED)
                    || node.has(Flags::READER) && self.has_changed_values(id, top))
        })
    }

    /// Prepares a view after those above it.
    fn prepare_in_order(&mut self, id: NodeId, root: NodeId, report: &mut FrameReport) {
        if self.nests_views {
            let above = |id: NodeId| self.parent(id).filter(|_| id != root);
            let mut waiting: Vec<_> = std::iter::successors(above(id), |id| above(*id)).collect();
            waiting.retain(|id| self.needs_prepare(*id, Some(root)));
            for &id in waiting.iter().rev() {
                self.prepare_shown(id, root, report);
            }
        }
        self.prepare_shown(id, root, report);
    }

    fn prepare_shown(&mut self, id: NodeId, root: NodeId, report: &mut FrameReport) {
        let is_shown = self
            .nodes
            .get(id)
            .is_some_and(|node| node.has(Flags::SHOWN) && self.is_active(node.space));
        if is_shown && self.prepare_view(id, Some(root), report) {
            self.settle_all(root);
        }
    }

    /// Prepares the views that decide where masks and the nodes are that filters follow. They may be hidden.
    fn prepare_followed(&mut self, root: NodeId, report: &mut FrameReport) {
        let mut followed = self.hidden_masks_to_prepare();
        if self.following.is_empty() && followed.is_empty() {
            return;
        }
        for &id in &self.following {
            if self.is_drawn(id)
                && let Some(effects) = self.nodes.get(id).and_then(|node| node.effects())
            {
                let filters = effects.filters.as_deref().unwrap_or_default();
                followed.extend(filters.iter().filter_map(|filter| filter.follow));
            }
        }
        for node in followed {
            self.prepare_parents(node, Some(root), report);
        }
    }

    /// Prepares the views that decide where a node is.
    pub(super) fn prepare_parents(
        &mut self,
        node: NodeId,
        top: Option<NodeId>,
        report: &mut FrameReport,
    ) {
        if !self.nests_views {
            return;
        }
        let parent = |node: NodeId| self.parent(node).filter(|_| Some(node) != top);
        let parents: Vec<_> = std::iter::successors(parent(node), |node| parent(*node)).collect();
        for &parent in parents.iter().rev() {
            self.prepare_view(parent, top, report);
        }
    }

    /// Returns whether the view has placed something in another way.
    pub(super) fn prepare_view(
        &mut self,
        id: NodeId,
        top: Option<NodeId>,
        report: &mut FrameReport,
    ) -> bool {
        if let Some(node) = self.nodes.get(id)
            && matches!(node.kind, NodeKind::Sprite(_))
        {
            if !node.has(Flags::PREPARED) {
                self.prepare_sprite(id);
            }
            return false;
        }
        if !self.needs_prepare(id, top) {
            return false;
        }
        self.bounds_changed(Some(id));
        let Some(node) = self.nodes.get_mut(id) else {
            return false;
        };
        node.flags.insert(Flags::PREPARED | Flags::IN_USE);
        node.flags.remove(Flags::VALIDATED);

        let mut read = std::mem::take(&mut self.read);
        node.inputs.load(&mut read);
        let (known_textures, known_resources) = (read.textures.len(), read.resources.len());
        let services = ViewServices {
            textures: &mut self.textures,
            resources: &self.resources,
            queue: &self.queue,
            counters: &mut report.counters,
            errors: &mut report.errors,
            resolution: self.resolution,
        };
        // The view is taken out, so that it can use the scene.
        let mut kind = std::mem::replace(&mut node.kind, NodeKind::Container);
        node.children.close_gaps();
        let nodes = &self.nodes;
        let world_transform = || Self::chain_of(nodes, id, top);
        let children = nodes
            .get(id)
            .map_or(&[][..], |node| node.children.as_slice());
        let is_child = |child| nodes.get(child).is_some_and(|node| node.parent == Some(id));
        let mut ctx = PrepareContext::new(id, services, &world_transform, children, &is_child);
        if let Some(view) = kind.view_mut() {
            view.prepare(&mut ctx);
        }
        let placements = ctx.finish(&mut read);
        if let Some(node) = self.nodes.get_mut(id) {
            node.kind = kind;
        }
        for &texture in &read.textures[known_textures..] {
            self.dependencies
                .add_texture(texture, id, &self.nodes, &self.textures);
        }
        for &resource in &read.resources[known_resources..] {
            self.dependencies
                .add_resource(resource, id, &self.nodes, &self.resources);
        }
        let is_reader = read.resolution || read.world_transform;
        let values = self.values_for_prepare(id, top, &read);
        if let Some(node) = self.nodes.get_mut(id) {
            node.inputs.store_prepare(&mut read, values);
        }
        self.read = read;
        if is_reader {
            self.add_reader(id);
        }
        let mut changed = false;
        for (child, placement) in placements {
            changed |= self.place(child, placement);
        }
        changed
    }

    pub(super) fn prepare_sprite(&mut self, id: NodeId) {
        if let Some(node) = self.nodes.get_mut(id) {
            let old = prepare_sprite(&mut self.dependencies, &self.textures, id, node);
            self.dependencies.release(&old, &mut self.nodes);
        }
    }

    fn add_reader(&mut self, id: NodeId) {
        if let Some(node) = self.nodes.get_mut(id)
            && !node.has(Flags::READER)
        {
            node.flags.insert(Flags::READER);
            self.readers.push(id);
        }
    }

    /// Returns whether that is another place.
    fn place(&mut self, child: NodeId, placement: Placement) -> bool {
        let Some(node) = self.nodes.get_mut(child) else {
            return false;
        };
        if node.has(Flags::PLACED) || placement != Placement::default() {
            node.flags.insert(Flags::PLACED);
        }
        let extras = node.extras_mut();
        if std::mem::replace(&mut extras.placement, placement) == placement {
            return false;
        }
        let was_hidden = node.has(Flags::PLACED_HIDDEN);
        node.flags.set(Flags::PLACED_HIDDEN, !placement.visible);
        self.state_changed(child);
        if was_hidden == placement.visible {
            self.appearance_changed(child);
        }
        true
    }
}

/// Sprites look at nothing but their texture, and there are many of them. They have nothing to validate. Returns inputs
/// that still have to be released.
#[inline]
fn prepare_sprite(
    dependencies: &mut Dependencies,
    textures: &TextureLibrary,
    id: NodeId,
    node: &mut Node,
) -> Inputs {
    let NodeKind::Sprite(sprite) = &mut node.kind else {
        return Inputs::None;
    };
    node.flags
        .insert(Flags::PREPARED | Flags::IN_USE | Flags::VALIDATED);
    node.flags.remove(Flags::WRITTEN);
    let old = match node.inputs {
        Inputs::Sprite(input) => Some(input.texture),
        _ => None,
    };
    let new = sprite
        .texture()
        .map(|texture| dependencies.sprite_texture(texture, old, textures));
    let layout = new.and_then(|texture| dependencies.sprite_layout(texture));
    sprite.arrange(layout, textures);
    if new == old {
        return Inputs::None;
    }
    let new = new.map(|texture| dependencies.add_sprite(texture, id));
    std::mem::replace(&mut node.inputs, new.map_or(Inputs::None, Inputs::Sprite))
}

/// Views that validate and write.
impl Scene {
    fn validate(&mut self, views: &[NodeId], root: NodeId, report: &mut FrameReport) {
        for &id in views {
            let is_done = |node: &Node| node.has(Flags::PREPARED | Flags::VALIDATED);
            let Some(node) = self.nodes.get_mut(id) else {
                continue;
            };
            node.flags.remove(Flags::QUEUED);
            let is_sprite = matches!(node.kind, NodeKind::Sprite(_));
            if !node.has(Flags::SHOWN) || is_sprite && is_done(node) {
                continue;
            }
            self.validate_shown(id, root, report);
            // Its render group may have been hidden by a view that ran later. It is still waiting then.
            if !self.nodes.get(id).is_some_and(is_done) {
                self.queue_view(id);
            }
        }
        for position in 0..self.readers.len() {
            let id = self.readers[position];
            if self.is_drawn(id) {
                self.validate_shown(id, root, report);
            }
        }
    }

    fn validate_shown(&mut self, id: NodeId, root: NodeId, report: &mut FrameReport) {
        let Some(node) = self.nodes.get(id).filter(|node| node.has(Flags::PREPARED)) else {
            return;
        };
        let Some(space) = self.spaces.get(node.space).filter(|space| space.active) else {
            return;
        };
        let paint = space.paint.with(&node.state.paint);
        let mut values = Values {
            resolution: self.resolution,
            alpha: paint.alpha,
            blend: paint.blend,
            ..Values::default()
        };
        if let Inputs::Many(inputs) = &node.inputs {
            let read = &inputs.validate;
            if read.world_transform {
                values.world_transform = self.chain_transform(id, Some(root));
            }
            if node.has(Flags::VALIDATED) && values.are_as(&inputs.validated_with, read) {
                return;
            }
        } else if node.has(Flags::VALIDATED) {
            return;
        }
        self.validate_view(id, values, Some(root), report);
    }

    /// `values` does not need the world transform if the view has not read it before.
    fn validate_view(
        &mut self,
        id: NodeId,
        mut values: Values,
        top: Option<NodeId>,
        report: &mut FrameReport,
    ) {
        let Some(node) = self.nodes.get_mut(id) else {
            return;
        };
        if matches!(node.kind, NodeKind::Sprite(_)) {
            return;
        }
        node.flags.insert(Flags::VALIDATED);
        node.flags.remove(Flags::WRITTEN);
        let mut kind = std::mem::replace(&mut node.kind, NodeKind::Container);
        let mut read = match &mut node.inputs {
            Inputs::Many(inputs) => std::mem::take(&mut inputs.validate),
            _ => ViewInputs::default(),
        };
        let (known_textures, known_resources) = (read.textures.len(), read.resources.len());
        let nodes = &self.nodes;
        let world_transform = || Self::chain_of(nodes, id, top);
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
        ctx.finish(&mut read);
        if let Some(node) = self.nodes.get_mut(id) {
            node.kind = kind;
        }
        for &texture in &read.textures[known_textures..] {
            self.dependencies
                .add_texture(texture, id, &self.nodes, &self.textures);
        }
        for &resource in &read.resources[known_resources..] {
            self.dependencies
                .add_resource(resource, id, &self.nodes, &self.resources);
        }
        if read.world_transform {
            values.world_transform = self.chain_transform(id, top);
        }
        let is_reader = read.resolution || read.world_transform || read.alpha || read.blend;
        if let Some(node) = self.nodes.get_mut(id) {
            node.inputs.store_validate(read, values);
        }
        if is_reader {
            self.add_reader(id);
        }
        if structure == Structure::Changed {
            self.restructure(id);
        }
    }

    /// Passes transforms, tint and alpha on to the instructions that stay. Another blend mode needs new ones.
    fn write_states(&mut self) {
        for position in 0..self.below_root.len() {
            let Some(space) = self.spaces.get_mut(self.below_root[position]) else {
                continue;
            };
            if !space.active || space.moved.is_empty() {
                continue;
            }
            let index = self.below_root[position];
            let mut moved = std::mem::take(&mut space.moved);
            let group = space.group.and_then(|group| self.groups.get_mut(group));
            let mut set = group.map(|group| &mut group.instructions);
            if let Some(set) = &mut set
                && !space.outdated
                && std::mem::replace(&mut space.changes_since, self.run) != self.run
            {
                set.begin_frame();
            }
            let mut copied = Vec::new();
            for &id in &moved {
                let Some(node) = self.nodes.get_mut(id) else {
                    continue;
                };
                if node.space != index || !node.has(Flags::MOVED) {
                    continue;
                }
                node.flags.remove(Flags::MOVED);
                if node.has(Flags::COPIED) {
                    copied.push(id);
                }
                let (Some(set), Some(slot)) = (&mut set, node.slot.get()) else {
                    continue;
                };
                if space.outdated {
                    continue;
                }
                let current = set.nodes().get(slot.index());
                let Some(current) = current.filter(|state| state.node == id) else {
                    continue;
                };
                let State { transform, paint } = node.state;
                if current.blend == paint.blend {
                    let round = node.has(Flags::ROUND_PIXELS);
                    set.set_node(slot, transform, paint.tint, paint.alpha, round);
                } else {
                    space.outdated = true;
                }
            }
            moved.clear();
            space.moved = moved;
            for id in copied {
                self.write_copies(id);
            }
        }
    }

    /// Passes the state of a node on to the places where it is drawn besides its own.
    pub(super) fn write_copies(&mut self, id: NodeId) {
        let (Some(places), Some(node)) = (self.copies.get(&id), self.nodes.get(id)) else {
            return;
        };
        for &Place {
            space,
            slot,
            relation,
            is_texture_mask,
        } in places
        {
            let Some(space) = self.spaces.get_mut(space) else {
                continue;
            };
            if space.outdated {
                continue;
            }
            let Some(value) = space.relations.get(relation as usize) else {
                continue;
            };
            let (state, round) = copied_state(
                &self.hidden_masks,
                (&value.value, relation),
                (id, node),
                is_texture_mask,
            );
            let group = space.group.and_then(|group| self.groups.get_mut(group));
            let Some(set) = group.map(|group| &mut group.instructions) else {
                continue;
            };
            let current = set.nodes().get(slot.index()).map(|state| state.blend);
            if current != Some(state.paint.blend) {
                space.outdated = true;
                continue;
            }
            if std::mem::replace(&mut space.changes_since, self.run) != self.run {
                set.begin_frame();
            }
            let State { transform, paint } = state;
            set.set_node(slot, transform, paint.tint, paint.alpha, round);
        }
    }

    /// Lets the views write into the instructions that contain them already.
    fn update_views(&mut self, views: &[NodeId], report: &mut FrameReport) {
        report.updated_views.reserve(views.len());
        for &id in views {
            self.update_view(id, report);
        }
        for position in 0..self.readers.len() {
            let id = self.readers[position];
            self.update_view(id, report);
        }
    }

    fn update_view(&mut self, id: NodeId, report: &mut FrameReport) {
        let Some(node) = self.nodes.get_mut(id) else {
            return;
        };
        let mut target = UpdateTarget {
            id,
            spaces: &mut self.spaces,
            groups: &mut self.groups,
            run: self.run,
            report,
        };
        target.write_all(node, &self.copies, &self.hidden_masks);
    }
}

struct UpdateTarget<'a> {
    id: NodeId,
    spaces: &'a mut Spaces,
    groups: &'a mut RenderGroups,
    run: u64,
    report: &'a mut FrameReport,
}

impl UpdateTarget<'_> {
    /// Lets the view of a node write into all places where it is drawn, unless they are up to date.
    #[inline]
    fn write_all(
        &mut self,
        node: &mut Node,
        copies: &HashMap<NodeId, Vec<Place>>,
        hidden_masks: &HashMap<NodeId, Hidden>,
    ) {
        let id = self.id;
        let is_shown = node.has(Flags::SHOWN) || hidden_masks.contains_key(&id);
        if !node.has(Flags::VALIDATED) || !is_shown || node.has(Flags::WRITTEN) {
            return;
        }
        node.flags.insert(Flags::WRITTEN);
        if let Some(slot) = node.slot.get() {
            match &node.kind {
                // There are many of them.
                NodeKind::Sprite(sprite) => self.write_sprite(sprite, node.space, slot),
                kind => {
                    if let Some(view) = kind.view() {
                        self.write(view, node.space, slot);
                    }
                }
            }
        }
        if node.has(Flags::COPIED)
            && let (Some(places), Some(view)) = (copies.get(&id), node.kind.view())
        {
            for place in places {
                self.write(view, place.space, place.slot);
            }
        }
    }

    /// Like [`Self::write`] for a view that has only one element.
    fn write_sprite(&mut self, sprite: &Sprite, space: u32, slot: NodeSlot) {
        let id = self.id;
        let Some((space, set, report)) = self.open(space, slot) else {
            return;
        };
        let (texture, rect, uvs) = sprite.drawn_quad();
        if let Err(error) = set.update_quad(slot, Sprite::KEY, texture, rect, uvs) {
            space.outdated = true;
            report.errors.push(FrameError {
                node: Some(id),
                kind: error.into(),
            });
        }
        report.updated_views.push(id);
    }

    /// The instructions of a space and the frame report, if the instructions stay and contain the view.
    #[inline]
    fn open(
        &mut self,
        space: u32,
        slot: NodeSlot,
    ) -> Option<(&mut Space, &mut InstructionSet, &mut FrameReport)> {
        let space = self.spaces.get_mut(space).filter(|space| !space.outdated)?;
        if !space.active {
            space.outdated = true;
            return None;
        }
        let set = &mut self.groups.get_mut(space.group?)?.instructions;
        if set.nodes().get(slot.index())?.node != self.id {
            return None;
        }
        if std::mem::replace(&mut space.changes_since, self.run) != self.run {
            set.begin_frame();
        }
        Some((space, set, self.report))
    }

    /// Lets a view write into one of the places where it is drawn.
    fn write(&mut self, view: &(impl View + ?Sized), space: u32, slot: NodeSlot) {
        let id = self.id;
        let Some((space, set, report)) = self.open(space, slot) else {
            return;
        };
        let mut ctx = UpdateContext::new(id, slot, set);
        view.update(&mut ctx);
        let failed = ctx.finish();
        if !failed.is_empty() {
            space.outdated = true;
            let failed = failed.into_iter().map(|error| FrameError {
                node: Some(id),
                kind: error.into(),
            });
            report.errors.extend(failed);
        }
        report.updated_views.push(id);
    }
}

impl Inputs {
    /// Takes out what was read in `prepare`. `read` lends its memory.
    fn load(&mut self, read: &mut ViewInputs) {
        read.resources.clear();
        read.textures.clear();
        read.resolution = false;
        read.world_transform = false;
        match self {
            Self::None | Self::Sprite(_) => {}
            Self::Texture(id) => read.textures.push(*id),
            Self::Many(inputs) => std::mem::swap(read, &mut inputs.prepare),
        }
    }

    fn store_prepare(&mut self, read: &mut ViewInputs, values: Values) {
        if let Self::Many(inputs) = self {
            std::mem::swap(read, &mut inputs.prepare);
            inputs.prepared_with = values;
            return;
        }
        let is_simple = read.resources.is_empty() && !read.resolution && !read.world_transform;
        match read.textures[..] {
            [] if is_simple => *self = Self::None,
            [id] if is_simple => *self = Self::Texture(id),
            _ => {
                *self = Self::Many(Box::new(ManyInputs {
                    prepare: std::mem::take(read),
                    prepared_with: values,
                    ..ManyInputs::default()
                }));
            }
        }
    }

    fn store_validate(&mut self, read: ViewInputs, values: Values) {
        if read == ViewInputs::default() {
            return;
        }
        if !matches!(self, Self::Many(_)) {
            let mut inputs = ManyInputs::default();
            if let Self::Texture(id) = self {
                inputs.prepare.textures.push(*id);
            }
            *self = Self::Many(Box::new(inputs));
        }
        if let Self::Many(inputs) = self {
            inputs.validate = read;
            inputs.validated_with = values;
        }
    }
}

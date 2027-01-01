// Ported from PixiJS v8.24.0 src/scene/container/bounds/getLocalBounds.ts, getGlobalBounds.ts,
// src/scene/container/container-mixins/getFastGlobalBoundsMixin.ts and src/rendering/mask/utils
// (MIT, see THIRD_PARTY_NOTICES.md).

use std::collections::HashMap;

use super::Scene;
use super::masks::MaskUse;
use super::node::{Flags, Node};
use crate::bounds::Bounds;
use crate::interface::{Mask, NodeId, NodeKind, SceneError, View};
use crate::math::{Matrix, Point};
use crate::shapes::Rectangle;

/// In which coordinates bounds are measured, which decides where masks are.
#[derive(Clone, Copy)]
pub(super) enum Frame {
    /// Those of a node.
    Local(NodeId),
    /// Those around the topmost parent.
    Global,
    /// The last world transform of each node, including those outside the viewport.
    Previous,
    /// Those into which `transform` leads from a node. `space` leads there from the space that contains the node.
    Drawn {
        node: NodeId,
        transform: Matrix,
        space: Matrix,
    },
}

/// Collects the bounds of nodes with everything below them.
pub(super) struct Measure<'a> {
    scene: &'a Scene,
    frame: Frame,
    /// The bounds of masks, so that those that are used within each other are not measured again and again.
    masks: HashMap<(NodeId, Option<NodeId>, bool), Bounds>,
    /// Everything that was looked at.
    pub seen: Vec<NodeId>,
    /// Whether the result depends on nodes that are elsewhere.
    pub is_volatile: bool,
    /// Counts nodes in layers where these draw them, instead of below their parents. Only for what was drawn.
    pub with_layers: bool,
}

impl<'a> Measure<'a> {
    pub fn new(scene: &'a Scene, frame: Frame) -> Self {
        Self {
            scene,
            frame,
            masks: HashMap::new(),
            seen: Vec::new(),
            is_volatile: false,
            with_layers: false,
        }
    }

    /// The bounds of a node, whether it is visible or not. `with_mask` includes its own mask.
    pub fn measure(&mut self, id: NodeId, transform: Matrix, with_mask: bool) -> Bounds {
        let mut bounds = Bounds::default();
        self.add_content(id, transform, &mut bounds);
        if with_mask {
            self.apply_mask(id, &mut bounds);
        }
        bounds
    }

    /// The bounds of a mask that is applied to its user.
    pub fn measure_mask(&mut self, mask: &Mask, transform: Matrix) -> Bounds {
        let scene = self.scene;
        let is_drawn = matches!(self.frame, Frame::Drawn { .. });
        let Some(node) = scene.nodes.get(mask.node) else {
            return Bounds::default();
        };
        if !is_drawn || !scene.is_texture_mask(mask) {
            return self.measure(mask.node, transform, true);
        }
        let mut bounds = Bounds::default();
        self.seen.push(mask.node);
        if let Some(own) = node.kind.view().map(View::bounds)
            && !own.is_empty()
        {
            bounds.add_bounds(&own, Some(&transform));
        }
        // Only the bounds of its own mask count.
        if scene.mask_use(node) != MaskUse::Nothing {
            self.apply_mask(mask.node, &mut bounds);
        }
        bounds
    }

    fn is_measured(&self, node: &Node) -> bool {
        // Masks only count for those who use them.
        !node.has(Flags::IS_MASK)
            && match self.frame {
                Frame::Drawn { .. } => node.is_displayed(),
                _ => node.is_visible(),
            }
    }

    fn add_content(&mut self, id: NodeId, transform: Matrix, bounds: &mut Bounds) {
        let scene = self.scene;
        let mut stack = vec![(id, transform)];
        while let Some((id, transform)) = stack.pop() {
            let Some(node) = scene.nodes.get(id) else {
                continue;
            };
            self.seen.push(id);
            if let NodeKind::RenderLayer(layer) = &node.kind {
                let children = if self.with_layers {
                    layer.children()
                } else {
                    &[]
                };
                for &child in children {
                    let Some(node) = scene.nodes.get(child) else {
                        continue;
                    };
                    if node.has(Flags::IS_MASK) || !scene.is_drawn(child) {
                        // Nobody would say when that changes.
                        self.is_volatile = true;
                        continue;
                    }
                    let transform = self.transform_elsewhere(child, node, None);
                    self.add_node(child, node, transform, &mut stack, bounds);
                }
                continue;
            }
            let area = node.extras.as_ref().and_then(|extras| extras.bounds_area);
            if let Some(area) = area {
                bounds.add_rect(&area, Some(&transform));
                continue;
            }
            if let Some(view) = node.kind.view() {
                let own = view.bounds();
                if !own.is_empty() {
                    bounds.add_bounds(&own, Some(&transform));
                }
            }
            for &child in node.children.entries() {
                let Some(node) = scene.nodes.get(child) else {
                    continue;
                };
                if self.with_layers && node.has(Flags::LAYERED) {
                    continue;
                }
                // A layer that is hidden itself does not hide its nodes.
                let is_layer = self.with_layers && node.is_layer() && !node.has(Flags::IS_MASK);
                if !is_layer && !self.is_measured(node) {
                    continue;
                }
                let child_transform = if matches!(self.frame, Frame::Previous) {
                    scene.previous_transform(child)
                } else {
                    super::node::product(&transform, &node.placed_transform())
                };
                self.add_node(child, node, child_transform, &mut stack, bounds);
            }
        }
    }

    /// Adds what is below another node, now or from the stack.
    fn add_node(
        &mut self,
        id: NodeId,
        node: &Node,
        transform: Matrix,
        stack: &mut Vec<(NodeId, Matrix)>,
        bounds: &mut Bounds,
    ) {
        if node.has(Flags::MASKED) && !node.is_layer() {
            let masked = self.measure(id, transform, true);
            if !masked.is_empty() {
                bounds.add_bounds(&masked, Some(&Matrix::IDENTITY));
            }
        } else if node.children.is_empty()
            && node.extras.is_none()
            && let Some(view) = node.kind.view()
        {
            self.seen.push(id);
            let own = view.bounds();
            if !own.is_empty() {
                bounds.add_bounds(&own, Some(&transform));
            }
        } else {
            stack.push((id, transform));
        }
    }

    /// Reduces the bounds of a node to those of its mask.
    fn apply_mask(&mut self, id: NodeId, bounds: &mut Bounds) {
        let Some(mask) = self.scene.mask(id) else {
            return;
        };
        let is_drawn = matches!(self.frame, Frame::Drawn { .. });
        let user = self.scene.nodes.get(id).filter(|_| is_drawn);
        let is_ignored = user.is_some_and(|user| self.scene.mask_use(user) == MaskUse::Ignored);
        // PixiJS getGlobalBounds calls effect.addBounds without passing
        // skipUpdateTransform. The mask and all of its children use current transforms.
        let frame = self.frame;
        if matches!(frame, Frame::Previous) {
            self.frame = Frame::Global;
        }
        if !mask.inverse
            && !is_ignored
            && let Some(mask) = self.mask_bounds(id, &mask)
        {
            bounds.add_bounds_mask(&mask);
        }
        self.frame = frame;
    }

    /// The bounds of the mask that a node uses.
    fn mask_bounds(&mut self, user: NodeId, mask: &Mask) -> Option<Bounds> {
        let node = self.scene.nodes.get(mask.node)?;
        // Without a parent, it is where its user is.
        let around = match self.frame {
            Frame::Drawn { .. } if node.parent.is_none() => self.scene.group_owner(user),
            _ => None,
        };
        let key = (mask.node, around, self.scene.is_texture_mask(mask));
        if let Some(bounds) = self.masks.get(&key) {
            return Some(bounds.clone());
        }
        let is_visible = match self.frame {
            Frame::Local(_) => true,
            Frame::Global | Frame::Previous => node.is_visible(),
            Frame::Drawn { .. } => {
                let user = self.scene.nodes.get(user);
                let mask_use = user.map(|user| self.scene.mask_use(user));
                matches!(mask_use, Some(MaskUse::Shown | MaskUse::Hidden))
            }
        };
        let transform = self.transform_elsewhere(mask.node, node, around);
        let mut bounds = if !is_visible {
            Bounds::default()
        } else if let Frame::Local(_) = self.frame {
            // As in PixiJS, masks within it are relative to it.
            let mut inner = Measure::new(self.scene, Frame::Local(mask.node));
            let bounds = inner.measure(mask.node, transform, true);
            self.seen.append(&mut inner.seen);
            self.is_volatile |= inner.is_volatile;
            bounds
        } else {
            self.measure_mask(mask, transform)
        };
        if !bounds.is_valid() {
            bounds.set(0.0, 0.0, 0.0, 0.0);
        }
        self.masks.insert(key, bounds.clone());
        Some(bounds)
    }

    /// The nodes between a mask and the measured node move the mask, but they may not count themselves. The same goes
    /// for nodes in layers.
    fn watch_parents(&mut self, node: NodeId, root: NodeId) {
        let scene = self.scene;
        let parents = std::iter::successors(scene.parent(node), |node| scene.parent(*node));
        self.seen.extend(parents.take_while(|node| *node != root));
    }

    /// The transform of a mask, or of a node that a layer draws.
    fn transform_elsewhere(&mut self, id: NodeId, node: &Node, around: Option<NodeId>) -> Matrix {
        let scene = self.scene;
        match self.frame {
            Frame::Local(root) => {
                let (transform, is_inside) = scene.transform_within(id, root);
                self.is_volatile |= !is_inside;
                self.watch_parents(id, root);
                transform
            }
            Frame::Global => scene.chain_transform(id, None),
            Frame::Previous => scene.previous_transform(id),
            Frame::Drawn {
                node: root,
                transform,
                space,
            } => {
                let (inner, is_inside) = scene.transform_within(id, root);
                let mut result = transform;
                if is_inside {
                    self.watch_parents(id, root);
                    result.append(&inner);
                    return result;
                }
                self.is_volatile = true;
                if node.parent.is_none() {
                    // In the coordinates of the space of its user.
                    result = match around {
                        Some(owner) if owner != root && scene.is_inside(owner, root) => {
                            result.append(&scene.transform_within(owner, root).0);
                            result
                        }
                        _ => space,
                    };
                    result.append(&node.local);
                } else {
                    let mut to_root = scene.chain_transform(root, None);
                    to_root.invert();
                    result.append(&to_root);
                    result.append(&inner);
                }
                result
            }
        }
    }
}

impl Scene {
    /// The transform of a node relative to another one, and whether it is somewhere below that. If not, the
    /// transform is the global one, as in PixiJS.
    fn transform_within(&self, node: NodeId, root: NodeId) -> (Matrix, bool) {
        let mut transform = Matrix::IDENTITY;
        let mut next = Some(node);
        while let Some(id) = next
            && let Some(node) = self.nodes.get(id)
        {
            if id == root {
                return (transform, true);
            }
            transform.prepend(&node.placed_transform());
            next = node.parent;
        }
        (transform, false)
    }

    /// The closest node with a render group that is or contains a node.
    fn group_owner(&self, node: NodeId) -> Option<NodeId> {
        let has_group = |id: &NodeId| self.render_group(*id).is_some();
        std::iter::successors(Some(node), |node| self.parent(*node)).find(has_group)
    }

    /// Bounds of a node with everything below it, in its local coordinates. Empty if there is nothing.
    ///
    /// Views that changed are prepared before. What they report is part of the next
    /// [`FrameReport`](crate::interface::FrameReport).
    pub fn local_bounds(&mut self, node: NodeId) -> Result<Bounds, SceneError> {
        self.prepare_query(node)?;
        let entry = self.node(node)?;
        if entry.has(Flags::MEASURED | Flags::HAS_BOUNDS)
            && let Some(extras) = &entry.extras
        {
            return Ok(extras.local_bounds.clone());
        }
        let mut measure = Measure::new(self, Frame::Local(node));
        let mut bounds = measure.measure(node, Matrix::IDENTITY, true);
        let Measure {
            seen, is_volatile, ..
        } = measure;
        if !bounds.is_valid() {
            bounds = Bounds::default();
        }
        self.remember_seen(&seen);
        if !is_volatile {
            let entry = self.node_mut(node)?;
            entry.extras_mut().local_bounds = bounds.clone();
            entry.flags.insert(Flags::HAS_BOUNDS);
        }
        Ok(bounds)
    }

    /// Bounds of a node with everything below it, in the coordinates around its topmost parent. Empty if it is
    /// not visible.
    pub fn global_bounds(&mut self, node: NodeId) -> Result<Bounds, SceneError> {
        self.prepare_query(node)?;
        let entry = self.node(node)?;
        if !entry.is_visible() || entry.has(Flags::IS_MASK) {
            return Ok(Bounds::default());
        }
        let transform = self.chain_transform(node, None);
        let mut measure = Measure::new(self, Frame::Global);
        let bounds = measure.measure(node, transform, true);
        Ok(if bounds.is_valid() {
            bounds
        } else {
            Bounds::default()
        })
    }

    /// Bounds of a node in the coordinates around the root of the last frame, as they were in that frame. Faster than
    /// [`Scene::global_bounds`], and larger if a render group is rotated. Nodes that were not shown do not count.
    ///
    /// `with_layers` counts nodes in layers where they are drawn instead of where their parent is.
    pub fn fast_global_bounds(
        &self,
        node: NodeId,
        with_layers: bool,
    ) -> Result<Bounds, SceneError> {
        let entry = self.node(node)?;
        let mut bounds = self.fast_bounds(node, with_layers.then_some(entry.layer()));
        if !bounds.is_valid() {
            return Ok(Bounds::default());
        }
        bounds.apply_matrix(&self.chain(entry.space).0);
        Ok(bounds)
    }

    /// The fast bounds of a node, relative to the space that contains it. `layers` is `None` if they do not count,
    /// otherwise the one in which the node is.
    fn fast_bounds(&self, top: NodeId, layers: Option<Option<NodeId>>) -> Bounds {
        enum Step {
            Begin,
            /// Everything below a node with effects or a render group was added.
            EndSeparate,
            /// Everything in a layer or below a node in a layer was added.
            EndLayered,
            /// A layer draws a node of another render group, in which everything has another place.
            BeginElsewhere,
            /// Everything of that node was added. The matrix leads to where the layer is.
            EndElsewhere(Matrix),
        }
        let mut bounds = Bounds::default();
        // Those of the nodes around that are collected for themselves, which can be in other coordinates.
        let mut open = Vec::new();
        // As in PixiJS, a node counts in its layer and also below others in the same layer. Every such level can double
        // what has to be looked at, so nothing is measured twice.
        let mut known: HashMap<NodeId, Bounds> = HashMap::new();
        // Without recursion, because containers can be nested very deeply.
        let mut steps = vec![(top, layers, Step::Begin)];
        while let Some((id, layers, step)) = steps.pop() {
            let Some(node) = self.nodes.get(id) else {
                continue;
            };
            match step {
                Step::Begin => {}
                Step::EndSeparate => {
                    let own = std::mem::replace(&mut bounds, open.pop().unwrap_or_default());
                    self.add_separate_bounds(id, node, id == top, own, &mut bounds);
                    continue;
                }
                Step::EndLayered => {
                    let own = std::mem::replace(&mut bounds, open.pop().unwrap_or_default());
                    join(&mut bounds, &own);
                    known.insert(id, own);
                    continue;
                }
                Step::BeginElsewhere => open.push(std::mem::take(&mut bounds)),
                Step::EndElsewhere(transform) => {
                    let own = std::mem::replace(&mut bounds, open.pop().unwrap_or_default());
                    if own.is_valid() {
                        bounds.add_bounds(&own, Some(&transform));
                    }
                    continue;
                }
            }
            if let Some(layer) = layers {
                if node.layer().is_some() && node.layer() != layer && !node.is_layer() {
                    continue;
                }
                if node.is_layer() || node.has(Flags::LAYERED) && !node.children.is_empty() {
                    if let Some(own) = known.get(&id) {
                        join(&mut bounds, own);
                        continue;
                    }
                    open.push(std::mem::take(&mut bounds));
                    steps.push((id, layers, Step::EndLayered));
                }
            }
            if let NodeKind::RenderLayer(layer) = &node.kind {
                if layers.is_some() {
                    for &child in layer.children() {
                        let layers = Some(Some(id));
                        let space = self.portal_space(child).unwrap_or(node.space);
                        if space == node.space {
                            steps.push((child, layers, Step::Begin));
                        } else {
                            let mut transform = self.inverse_chain(node.space);
                            transform.append(&self.chain(space).0);
                            steps.push((child, layers, Step::EndElsewhere(transform)));
                            steps.push((child, layers, Step::BeginElsewhere));
                        }
                    }
                }
                continue;
            }
            let is_known = node.has(Flags::ENTERED | Flags::SHOWN) || node.has(Flags::OWNER);
            if !is_known || !node.is_displayed() || node.has(Flags::IS_MASK) {
                continue;
            }
            if node.flags.intersects(Flags::EFFECTS | Flags::OWNER) {
                open.push(std::mem::take(&mut bounds));
                steps.push((id, layers, Step::EndSeparate));
            }
            let area = node.extras.as_ref().and_then(|extras| extras.bounds_area);
            if let Some(area) = area {
                bounds.add_rect(&area, Some(&node.state.transform));
                continue;
            }
            if let Some(view) = node.kind.view() {
                let view = view.bounds();
                if !view.is_empty() {
                    bounds.add_bounds(&view, Some(&node.state.transform));
                }
            }
            let children = node.children.entries().iter();
            steps.extend(children.map(|child| (*child, layers, Step::Begin)));
        }
        bounds
    }

    /// Adds the bounds of a node that has effects or a render group to those around it.
    fn add_separate_bounds(
        &self,
        id: NodeId,
        node: &Node,
        is_top: bool,
        mut own: Bounds,
        bounds: &mut Bounds,
    ) {
        // Transformed, it would not be empty any more.
        if own.is_empty() {
            return;
        }
        if node.has(Flags::EFFECTS)
            && let Some(mask) = self.mask(id)
            && !mask.inverse
        {
            let world = self.chain(node.space).0;
            own.apply_matrix(&world);
            let mut measure = Measure::new(self, Frame::Global);
            if let Some(mask) = measure.mask_bounds(id, &mask) {
                own.add_bounds_mask(&mask);
            }
            if own.is_empty() {
                return;
            }
            let mut inverse = world;
            inverse.invert();
            own.apply_matrix(&inverse);
        }
        if own.is_valid() {
            // The caller adds the transform of the node it asked for.
            let space = self.spaces.get(node.space).filter(|_| !is_top);
            let group = space.filter(|space| space.owner == id && space.group.is_some());
            let transform = group.map_or(Matrix::IDENTITY, |space| space.outer.transform);
            bounds.add_bounds(&own, Some(&transform));
        }
    }

    /// Whether the view of a node contains a point in local coordinates. Views that changed are prepared
    /// before, as for [`Scene::local_bounds`].
    pub fn view_contains(&mut self, node: NodeId, point: Point) -> Result<bool, SceneError> {
        self.global_transform(node)?;
        self.prepare_in_query(node, None);
        let view = self.node(node)?.kind.view();
        Ok(view.is_some_and(|view| view.contains_point(point)))
    }

    /// Prepares what the bounds of a node depend on.
    pub(super) fn prepare_query(&mut self, node: NodeId) -> Result<(), SceneError> {
        self.node(node)?;
        let mut report = std::mem::take(&mut self.pending);
        self.collect_changes();
        self.prepare_parents(node, None, &mut report);
        self.prepare_below(node, &mut report);
        self.pending = report;
        Ok(())
    }

    /// Prepares the views that the bounds of a node depend on: those of itself, of everything visible below it, and
    /// of the masks there.
    fn prepare_below(&mut self, node: NodeId, report: &mut crate::interface::FrameReport) {
        let mut seen_masks = std::collections::HashSet::new();
        let mut stack = std::mem::take(&mut self.stack);
        let start = stack.len();
        stack.push(node);
        while stack.len() > start
            && let Some(id) = stack.pop()
        {
            let Some(node) = self.nodes.get(id) else {
                continue;
            };
            // Everything that counts was measured, so nothing there has changed.
            if node.has(Flags::MEASURED | Flags::HAS_BOUNDS) && self.readers.is_empty() {
                continue;
            }
            if node.has(Flags::VIEW) && (!node.has(Flags::PREPARED) || node.has(Flags::READER)) {
                self.prepare_view(id, None, report);
            }
            let Some(node) = self.nodes.get(id) else {
                continue;
            };
            let children = node.children.entries().iter();
            stack.extend(children.filter(|child| {
                let child = self.nodes.get(**child);
                child.is_some_and(|child| child.is_visible() && !child.has(Flags::IS_MASK))
            }));
            if node.has(Flags::MASKED)
                && let Some(mask) = self.mask(id).filter(|mask| !mask.inverse)
                && let mask = mask.node
                && seen_masks.insert(mask)
            {
                // It can be anywhere.
                self.prepare_parents(mask, None, report);
                stack.push(mask);
            }
        }
        stack.truncate(start);
        self.stack = stack;
    }

    /// Remembers whose changes have an effect on something that was measured.
    pub(super) fn remember_seen(&mut self, seen: &[NodeId]) {
        for id in seen {
            if let Some(node) = self.nodes.get_mut(*id)
                && !node.has(Flags::MEASURED)
            {
                node.flags.insert(Flags::MEASURED);
            }
        }
    }

    /// The bounds of a node changed, and with them those of everything around it.
    #[inline]
    pub(super) fn bounds_changed(&mut self, node: Option<NodeId>) {
        // Nobody has asked for them since the last change in most cases.
        if node
            .and_then(|node| self.nodes.get(node))
            .is_some_and(|node| node.has(Flags::MEASURED))
        {
            self.forget_bounds(node);
        }
    }

    fn forget_bounds(&mut self, node: Option<NodeId>) {
        let mut waiting = Vec::new();
        let mut next = node;
        while let Some(id) = next.or_else(|| waiting.pop()) {
            next = None;
            let Some(node) = self
                .nodes
                .get_mut(id)
                .filter(|node| node.has(Flags::MEASURED))
            else {
                continue;
            };
            node.flags.remove(Flags::MEASURED | Flags::HAS_BOUNDS);
            if node.flags.intersects(Flags::EFFECTS | Flags::OWNER) && !node.has(Flags::REMEASURE) {
                node.flags.insert(Flags::REMEASURE);
                self.remeasured.push(id);
            }
            // Their sections notice themselves if it only moves.
            if node.has(Flags::IS_MASK) {
                waiting.extend(node.masked());
            }
            next = node.parent;
        }
    }

    /// Replaces the bounds of a node and everything below it, in local coordinates.
    pub fn set_bounds_area(
        &mut self,
        node: NodeId,
        area: Option<Rectangle>,
    ) -> Result<(), SceneError> {
        let entry = self.node_mut(node)?;
        if area.is_some() || entry.extras.is_some() {
            entry.extras_mut().bounds_area = area;
        }
        self.work = true;
        self.bounds_changed(Some(node));
        Ok(())
    }

    pub fn bounds_area(&self, node: NodeId) -> Option<Rectangle> {
        self.nodes.get(node)?.extras.as_ref()?.bounds_area
    }
}

/// Adds bounds in the same coordinates. A matrix would lose what is infinite.
fn join(bounds: &mut Bounds, other: &Bounds) {
    if other.min_x < bounds.min_x {
        bounds.min_x = other.min_x;
    }
    if other.min_y < bounds.min_y {
        bounds.min_y = other.min_y;
    }
    if other.max_x > bounds.max_x {
        bounds.max_x = other.max_x;
    }
    if other.max_y > bounds.max_y {
        bounds.max_y = other.max_y;
    }
}

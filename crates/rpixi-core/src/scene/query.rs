// The behavior of the methods follows PixiJS v8.24.0 src/scene/container/container-mixins/findMixin.ts,
// toLocalGlobalMixin.ts and getGlobalMixin.ts (MIT, see THIRD_PARTY_NOTICES.md).

use super::Scene;
use super::node::{Flags, Node, Paint, State};
use crate::interface::{EventMode, HitArea, NodeId, NodeKind, SceneError, View};
use crate::math::{Matrix, Point};

/// Coordinates. Views that place their children are prepared before if they changed.
impl Scene {
    /// From the coordinates of a node to those around its topmost parent, including the transform of that one.
    pub fn global_transform(&mut self, node: NodeId) -> Result<Matrix, SceneError> {
        self.node(node)?;
        self.collect_changes();
        if self.nests_views {
            let mut report = std::mem::take(&mut self.pending);
            self.prepare_parents(node, None, &mut report);
            self.pending = report;
        }
        Ok(self.chain_transform(node, None))
    }

    /// Where a node is in global coordinates.
    pub fn global_position(&mut self, node: NodeId) -> Result<Point, SceneError> {
        let position = self.position(node);
        match self.node(node)?.parent {
            Some(parent) => self.to_global(parent, position),
            None => Ok(position),
        }
    }

    /// Converts a point from the coordinates of a node to global ones.
    pub fn to_global(
        &mut self,
        node: NodeId,
        point: impl Into<Point>,
    ) -> Result<Point, SceneError> {
        Ok(self.global_transform(node)?.apply(point.into()))
    }

    /// Converts a point to the coordinates of a node, from those of another one or from global ones.
    pub fn to_local(
        &mut self,
        node: NodeId,
        point: impl Into<Point>,
        from: Option<NodeId>,
    ) -> Result<Point, SceneError> {
        let mut point = point.into();
        if let Some(from) = from {
            point = self.to_global(from, point)?;
        }
        Ok(self.global_transform(node)?.apply_inverse(point))
    }

    /// The alpha of a node multiplied with that of everything around it.
    pub fn global_alpha(&self, node: NodeId) -> Result<f32, SceneError> {
        Ok(self.global_paint(node)?.alpha)
    }

    /// The tint of a node multiplied with that of everything around it.
    pub fn global_tint(&self, node: NodeId) -> Result<[u8; 3], SceneError> {
        Ok(self.global_paint(node)?.tint)
    }

    fn global_paint(&self, node: NodeId) -> Result<Paint, SceneError> {
        let mut entry = self.node(node)?;
        let mut paint = entry.placed_state().paint;
        while let Some(parent) = entry.parent {
            entry = self.node(parent)?;
            paint = entry.placed_state().paint.with(&paint);
        }
        Ok(paint)
    }

    /// The global transform as it was in the last frame that contained the node. This is faster, but does not know
    /// later changes. `None` if the node was not shown.
    pub fn drawn_transform(&self, node: NodeId) -> Option<Matrix> {
        Some(self.drawn_state(node)?.transform)
    }

    /// The global alpha as it was in the last frame that contained the node.
    pub fn drawn_alpha(&self, node: NodeId) -> Option<f32> {
        Some(self.drawn_state(node)?.paint.alpha)
    }

    /// The global tint as it was in the last frame that contained the node.
    pub fn drawn_tint(&self, node: NodeId) -> Option<[u8; 3]> {
        Some(self.drawn_state(node)?.paint.tint)
    }

    fn drawn_state(&self, node: NodeId) -> Option<State> {
        let entry = self.nodes.get(node)?;
        if !self.is_drawn(node) {
            return None;
        }
        Some(self.space_state(entry.space).with(&entry.state))
    }
}

/// Labels.
impl Scene {
    /// Names a node, for finding it again. Several nodes can have the same label.
    pub fn set_label(
        &mut self,
        node: NodeId,
        label: impl Into<Box<str>>,
    ) -> Result<(), SceneError> {
        let label = label.into();
        self.node_mut(node)?.extras_mut().label = Some(label);
        Ok(())
    }

    /// As in PixiJS, sprites and graphics without a label of their own are called like their type.
    pub fn label(&self, node: NodeId) -> Option<&str> {
        let node = self.nodes.get(node)?;
        let label = node
            .extras
            .as_ref()
            .and_then(|extras| extras.label.as_deref());
        label.or(match node.kind {
            NodeKind::Sprite(_) => Some("Sprite"),
            NodeKind::Graphics(_) => Some("Graphics"),
            _ => None,
        })
    }

    /// The first child with a label. `deep` also looks below the children, but prefers those that are higher up.
    pub fn child_by_label(&self, node: NodeId, label: &str, deep: bool) -> Option<NodeId> {
        self.find_child(node, deep, |found| found == label)
    }

    /// All children with a label. `deep` also looks below the children.
    pub fn children_by_label(&self, node: NodeId, label: &str, deep: bool) -> Vec<NodeId> {
        self.find_children(node, deep, |found| found == label)
    }

    /// Like [`Scene::child_by_label`], for labels that fulfill a condition.
    pub fn find_child(
        &self,
        node: NodeId,
        deep: bool,
        mut matches: impl FnMut(&str) -> bool,
    ) -> Option<NodeId> {
        let mut found = None;
        self.visit_labels(node, deep, |child, label| {
            if matches(label) {
                found = Some(child);
            }
            found.is_none()
        });
        found
    }

    /// Like [`Scene::children_by_label`], for labels that fulfill a condition.
    pub fn find_children(
        &self,
        node: NodeId,
        deep: bool,
        mut matches: impl FnMut(&str) -> bool,
    ) -> Vec<NodeId> {
        let mut found = Vec::new();
        self.visit_labels(node, deep, |child, label| {
            if matches(label) {
                found.push(child);
            }
            true
        });
        found
    }

    /// Goes on as long as `visit` returns true. All children come first, then what is below each of them.
    fn visit_labels(&self, node: NodeId, deep: bool, mut visit: impl FnMut(NodeId, &str) -> bool) {
        let mut stack = vec![node];
        while let Some(id) = stack.pop() {
            let children = self.children(id);
            for &child in children {
                if let Some(label) = self.label(child)
                    && !visit(child, label)
                {
                    return;
                }
            }
            if deep {
                let has_children = |id: &&NodeId| {
                    self.nodes
                        .get(**id)
                        .is_some_and(|node| !node.children.is_empty())
                };
                stack.extend(children.iter().rev().filter(has_children));
            }
        }
    }

    /// Whether the node was part of the last frame: it and everything around it up to the root was shown.
    pub fn is_shown(&self, node: NodeId) -> bool {
        self.nodes
            .get(node)
            .is_some_and(|node| !node.has(Flags::NEW))
            && self.is_drawn(node)
    }
}

/// A node as hit tests see it.
#[derive(Clone, Copy)]
pub(crate) struct Candidate<'a> {
    node: &'a Node,
    event_mode: EventMode,
}

impl<'a> Candidate<'a> {
    pub const fn event_mode(&self) -> EventMode {
        self.event_mode
    }

    pub fn interactive_children(&self) -> bool {
        let extras = self.node.extras.as_ref();
        extras.is_none_or(|extras| !extras.ignores_children)
    }

    /// Whether the node or something below it can be hit. `mode` is what it inherits, or its own one.
    pub fn can_be_hit(&self, mode: EventMode) -> bool {
        const SHOWN: Flags = Flags::VISIBLE.union(Flags::RENDERABLE);
        const HIDDEN: Flags = Flags::PLACED_HIDDEN.union(Flags::IS_MASK);
        if !self.node.has(SHOWN) || self.node.flags.intersects(HIDDEN) {
            return false;
        }
        let has_children = self.interactive_children() && !self.node.children.is_empty();
        match self.event_mode() {
            EventMode::None => false,
            EventMode::Passive if !self.interactive_children() => false,
            _ => has_children || mode.is_interactive(),
        }
    }

    pub const fn needs_prepare(&self) -> bool {
        self.node.has(Flags::VIEW)
            && (!self.node.has(Flags::PREPARED) || self.node.has(Flags::READER))
    }

    /// From its coordinates to those of its parent.
    pub fn transform(&self) -> Matrix {
        self.node.placed_transform()
    }

    pub fn hit_area(&self) -> Option<&'a HitArea> {
        self.node.extras.as_ref()?.hit_area.as_ref()
    }

    pub fn view(&self) -> Option<&'a dyn View> {
        self.node.kind.view()
    }
}

/// For hit tests.
impl Scene {
    pub(crate) fn candidate(&self, node: NodeId) -> Option<Candidate<'_>> {
        let node = self.nodes.get(node)?;
        Some(Candidate {
            node,
            event_mode: node.event_mode(self.default_event_mode),
        })
    }

    /// Takes note of everything that changed outside of the scene.
    pub(crate) fn start_query(&mut self) {
        self.collect_changes();
    }

    /// Runs the view of a node if it changed. Those above it must have run already.
    pub(crate) fn prepare_in_query(&mut self, node: NodeId, top: Option<NodeId>) {
        if !self.needs_prepare(node, top) {
            return;
        }
        let mut report = std::mem::take(&mut self.pending);
        self.prepare_view(node, top, &mut report);
        self.pending = report;
    }

    /// Where the mask of a node is in the coordinates around the root.
    pub(crate) fn mask_transform(&self, user: NodeId, mask: NodeId, root: NodeId) -> Matrix {
        if self.parent(mask).is_some() {
            return self.chain_transform(mask, Some(root));
        }
        // Without a parent, it is in the coordinates of the render group that contains its user. A layer counts as none,
        // even if it was the root of a frame.
        let above = |node: &NodeId| self.parent(*node).filter(|_| *node != root);
        let is_group = |node: &Node| !node.is_layer() && self.group_id(node).is_some();
        let mut around = std::iter::successors(Some(user), above);
        let owner = around.find(|node| self.nodes.get(*node).is_some_and(is_group));
        let mut transform = self.chain_transform(owner.unwrap_or(root), Some(root));
        transform.append(&self.transform(mask));
        transform
    }
}

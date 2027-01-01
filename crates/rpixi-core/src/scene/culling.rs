// Ported from PixiJS v8.24.0 src/culling/Culler.ts and cullingMixin.ts
// (MIT, see THIRD_PARTY_NOTICES.md).

use std::collections::{HashMap, HashSet};

use super::Scene;
use super::bounds::{Frame, Measure};
use super::node::{Flags, product};
use crate::interface::{NodeId, SceneError};
use crate::math::Matrix;
use crate::shapes::Rectangle;

/// The scene skips transforms below a hidden node. PixiJS still computes them,
/// so the previous frame can tell the culler when a subtree moves back into view.
#[derive(Default)]
pub(super) struct History {
    active: bool,
    roots: HashSet<NodeId>,
    previous: HashMap<NodeId, (NodeId, Matrix)>,
    stack: Vec<(NodeId, Matrix)>,
}

impl History {
    pub fn set_hidden(&mut self, node: NodeId, hidden: bool) {
        if !self.active {
            return;
        }
        if hidden {
            self.roots.insert(node);
        } else {
            self.roots.remove(&node);
        }
    }
}

impl Scene {
    fn enable_history(&mut self) {
        if !self.culling.active {
            self.culling.active = true;
            self.culling.roots.extend(
                self.nodes
                    .iter()
                    .filter_map(|(id, node)| (!node.shows_content()).then_some(id)),
            );
        }
    }

    /// Whether [`Scene::cull`] tests this node. Off by default.
    pub fn cullable(&self, node: NodeId) -> bool {
        self.nodes
            .get(node)
            .and_then(|n| n.extras.as_ref())
            .is_some_and(|e| e.cullable)
    }

    /// Applies on the next visit by [`Scene::cull`].
    pub fn set_cullable(&mut self, node: NodeId, enabled: bool) -> Result<(), SceneError> {
        let entry = self.node_mut(node)?;
        if enabled || entry.extras.is_some() {
            entry.extras_mut().cullable = enabled;
        }
        if enabled {
            self.enable_history();
        }
        Ok(())
    }

    /// Whether [`Scene::cull`] can descend into this node. On by default.
    pub fn cullable_children(&self, node: NodeId) -> bool {
        self.nodes.get(node).is_some_and(|entry| {
            entry
                .extras
                .as_ref()
                .is_none_or(|e| !e.skip_culling_children)
        })
    }

    /// Does not change the flags of children that will be skipped.
    pub fn set_cullable_children(&mut self, node: NodeId, enabled: bool) -> Result<(), SceneError> {
        let entry = self.node_mut(node)?;
        if !enabled || entry.extras.is_some() {
            entry.extras_mut().skip_culling_children = !enabled;
        }
        Ok(())
    }

    pub fn cull_area(&self, node: NodeId) -> Option<Rectangle> {
        self.nodes.get(node)?.extras.as_ref()?.cull_area
    }

    /// Tests a rectangle in local coordinates instead of computing bounds for culling.
    /// The area's rotation and skew count. This does not replace the node's bounds.
    pub fn set_cull_area(
        &mut self,
        node: NodeId,
        area: Option<Rectangle>,
    ) -> Result<(), SceneError> {
        let entry = self.node_mut(node)?;
        if area.is_some() || entry.extras.is_some() {
            entry.extras_mut().cull_area = area;
        }
        Ok(())
    }

    /// Updates [`Scene::culled`] for the subtree against a global viewport.
    /// Call before [`Scene::update`]. Excluded nodes still count toward bounds and hit testing.
    ///
    /// With `skip_update_transform`, the test uses the transforms from the previous
    /// frame (identity initially), as in the default PixiJS culler. Pass `false` to
    /// include changes made since then. Filter padding does not extend the bounds.
    pub fn cull(
        &mut self,
        root: NodeId,
        viewport: Rectangle,
        skip_update_transform: bool,
    ) -> Result<(), SceneError> {
        self.node(root)?;
        self.enable_history();
        let mut stack = std::mem::take(&mut self.stack);
        let start = stack.len();
        stack.push(root);
        while stack.len() > start
            && let Some(id) = stack.pop()
        {
            let Some(node) = self.nodes.get(id) else {
                continue;
            };
            // Masks are excluded from measurement and ordinary instruction building.
            let eligible = !node.has(Flags::IS_MASK);
            let outside = eligible
                && self.cullable(id)
                && self.outside(id, viewport, skip_update_transform)?;
            self.set_culled(id, outside)?;
            if eligible && !outside && self.renderable(id) && self.cullable_children(id) {
                stack.extend(self.node(id)?.children.entries().iter().rev());
            }
        }
        self.stack = stack;
        Ok(())
    }

    fn outside(
        &mut self,
        id: NodeId,
        viewport: Rectangle,
        previous: bool,
    ) -> Result<bool, SceneError> {
        if let Some(area) = self.cull_area(id) {
            let transform = if previous {
                self.previous_transform(id)
            } else {
                self.global_transform(id)?
            };
            return Ok(!viewport.intersects_transformed(&area, &transform));
        }
        let bounds = if previous {
            self.prepare_query(id)?;
            if self.node(id)?.is_visible() {
                let transform = self.previous_transform(id);
                Measure::new(self, Frame::Previous).measure(id, transform, true)
            } else {
                Default::default()
            }
        } else {
            self.global_bounds(id)?
        };
        let area = bounds.rectangle();
        Ok(area.x >= viewport.right()
            || area.y >= viewport.bottom()
            || area.right() <= viewport.x
            || area.bottom() <= viewport.y)
    }

    pub(super) fn previous_transform(&self, id: NodeId) -> Matrix {
        self.drawn_transform(id)
            .or_else(|| self.culling.previous.get(&id).map(|&(_, matrix)| matrix))
            .unwrap_or_default()
    }

    /// Visible nodes usually keep the transform in the active render group.
    /// Switching to another root retires that group before the next cull.
    pub(super) fn remember_visible(&mut self, root: NodeId) {
        if !self.culling.active {
            return;
        }
        let mut stack = std::mem::take(&mut self.stack);
        let start = stack.len();
        stack.push(root);
        while stack.len() > start
            && let Some(id) = stack.pop()
        {
            let Some(node) = self.nodes.get(id) else {
                continue;
            };
            if let Some(matrix) = self.drawn_transform(id) {
                self.culling.previous.insert(id, (root, matrix));
            }
            stack.extend(node.children.entries());
        }
        self.stack = stack;
    }

    pub(super) fn remember_hidden(&mut self, root: NodeId) {
        let history = &mut self.culling;
        // Drawing an unrelated offscreen tree must not forget the stage.
        history.previous.retain(|id, (owner, _)| {
            *owner != root && self.nodes.contains_key(*owner) && self.nodes.contains_key(*id)
        });
        if history.roots.is_empty() {
            return;
        }
        history.roots.retain(|id| self.nodes.contains_key(*id));
        let mut stack = std::mem::take(&mut history.stack);
        for &id in &self.culling.roots {
            if self.is_inside(id, root) {
                stack.push((id, self.chain_transform(id, Some(root))));
            }
        }
        while let Some((id, transform)) = stack.pop() {
            if self
                .culling
                .previous
                .insert(id, (root, transform))
                .is_some_and(|(owner, _)| owner == root)
            {
                continue;
            }
            if let Some(node) = self.nodes.get(id) {
                for &child in node.children.entries() {
                    if let Some(child_node) = self.nodes.get(child) {
                        stack.push((child, product(&transform, &child_node.placed_transform())));
                    }
                }
            }
        }
        self.culling.stack = stack;
    }
}

// The behavior follows PixiJS v8.24.0 src/scene/layers/RenderLayer.ts (MIT, see THIRD_PARTY_NOTICES.md).

use std::cell::Cell;
use std::cmp::Ordering;
use std::fmt;
use std::rc::Rc;

use super::Scene;
use super::children::Children;
use super::node::Flags;
use super::sort::merge_sort;
use crate::interface::{NodeId, NodeKind, SceneError};

/// Decides which of two nodes in a layer is lower.
pub type LayerOrder = Rc<dyn Fn(&Scene, NodeId, NodeId) -> Ordering>;

/// Draws nodes at its own place in the scene that have their parent elsewhere.
///
/// Those nodes still get transform, tint, alpha and visibility from their parents, but not their masks and filters.
/// They need a parent to be drawn, and removing them from it also takes them out of the layer.
#[derive(Default)]
pub struct RenderLayer {
    children: Children,
    is_sortable: bool,
    order: Option<LayerOrder>,
    /// Whether it is among the layers that the scene looks at.
    is_listed: bool,
}

impl RenderLayer {
    pub fn new() -> Self {
        Self::default()
    }

    /// Sorts the nodes whenever the instructions around the layer are written again, by their z index if there is no
    /// other order.
    #[must_use]
    pub fn sortable(mut self) -> Self {
        self.is_sortable = true;
        self
    }

    /// Sorts by something else than the z index.
    #[must_use]
    pub fn ordered_by(
        mut self,
        order: impl Fn(&Scene, NodeId, NodeId) -> Ordering + 'static,
    ) -> Self {
        self.order = Some(Rc::new(order));
        self
    }

    /// The nodes in the layer, lowest first.
    pub fn children(&self) -> &[NodeId] {
        self.children.as_slice()
    }

    pub const fn is_sortable(&self) -> bool {
        self.is_sortable
    }

    pub(super) const fn set_sortable(&mut self, sortable: bool) {
        self.is_sortable = sortable;
    }

    /// Whether it has to stay among the layers that the scene looks at.
    pub(super) fn stays_listed(&mut self) -> bool {
        self.is_listed = !self.children.is_empty();
        self.is_listed
    }
}

/// The nodes in the layer belong to that layer only, so the new one is empty.
impl Clone for RenderLayer {
    fn clone(&self) -> Self {
        Self {
            children: Children::default(),
            is_sortable: self.is_sortable,
            order: self.order.clone(),
            is_listed: false,
        }
    }
}

impl fmt::Debug for RenderLayer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RenderLayer")
            .field("children", &self.children())
            .field("is_sortable", &self.is_sortable)
            .finish_non_exhaustive()
    }
}

impl From<RenderLayer> for NodeKind {
    fn from(layer: RenderLayer) -> Self {
        Self::RenderLayer(layer)
    }
}

/// What a node knows about the layer it is in.
pub(super) struct Layered {
    pub layer: NodeId,
    /// Whether the node took part in the last frame.
    pub shown: bool,
    /// Where it probably is in the layer.
    index: Cell<u32>,
}

impl Scene {
    /// Draws a node on top of the others in a layer instead of at its own place, and takes it out of another layer.
    pub fn attach_to_layer(&mut self, layer: NodeId, node: NodeId) -> Result<(), SceneError> {
        self.node(node)?;
        if !matches!(self.node(layer)?.kind, NodeKind::RenderLayer(_)) {
            return Err(SceneError::NoChildrenAllowed(layer));
        }
        if self.layer_of(node) == Some(layer) {
            return Ok(());
        }
        if self.is_part_of(layer, node) {
            return Err(SceneError::Cycle(node));
        }
        self.reserve_depth(layer, node)?;
        self.detach_from_layer(node)?;

        let mut index = Cell::new(0);
        if let NodeKind::RenderLayer(entry) = &mut self.node_mut(layer)?.kind {
            index = Cell::new(entry.children.push(node));
            if !std::mem::replace(&mut entry.is_listed, true) {
                self.layers.push(layer);
            }
        }
        let entry = self.node_mut(node)?;
        entry.flags.insert(Flags::LAYERED);
        entry.extras_mut().layer = Some(Layered {
            layer,
            shown: false,
            index,
        });
        self.layered_nodes.push(node);
        self.layer_changed(layer, node);
        Ok(())
    }

    /// Draws a node at its own place again. Does nothing if it is in no layer.
    pub fn detach_from_layer(&mut self, node: NodeId) -> Result<(), SceneError> {
        let entry = self.node_mut(node)?;
        let layered = entry.extras.as_mut().and_then(|extras| extras.layer.take());
        let Some(Layered { layer, index, .. }) = layered else {
            return Ok(());
        };
        entry.flags.remove(Flags::LAYERED);
        if let Some(NodeKind::RenderLayer(layer)) =
            self.nodes.get_mut(layer).map(|layer| &mut layer.kind)
            && let Some(position) = layer.children.find(node, &index)
        {
            layer.children.remove(position);
        }
        self.lists_outdated = true;
        self.heights_exact = false;
        self.layer_changed(layer, node);
        Ok(())
    }

    /// Draws all nodes of a layer at their own places again.
    pub fn detach_all_from_layer(&mut self, layer: NodeId) -> Result<(), SceneError> {
        self.node(layer)?;
        for node in self.layer_children(layer).to_vec().into_iter().rev() {
            self.detach_from_layer(node)?;
        }
        Ok(())
    }

    fn layer_changed(&mut self, layer: NodeId, node: NodeId) {
        self.reach_changed = true;
        self.restructure(layer);
        // It may also be a mask.
        self.appearance_changed(node);
    }

    /// The nodes in a layer, lowest first.
    pub fn layer_children(&self, layer: NodeId) -> &[NodeId] {
        match self.nodes.get(layer).map(|layer| &layer.kind) {
            Some(NodeKind::RenderLayer(layer)) => layer.children(),
            _ => &[],
        }
    }

    /// The layer in which a node is.
    pub fn layer_of(&self, node: NodeId) -> Option<NodeId> {
        self.nodes.get(node)?.layer()
    }

    /// Sorts the nodes in a layer now, whether the layer is sortable or not.
    pub fn sort_layer(&mut self, layer: NodeId) -> Result<(), SceneError> {
        let NodeKind::RenderLayer(entry) = &self.node(layer)?.kind else {
            return Ok(());
        };
        let mut sorted = entry.children().to_vec();
        match entry.order.clone() {
            Some(order) => merge_sort(&mut sorted, |a, b| order(self, *a, *b)),
            None => self.sort_by_z_index(&mut sorted),
        }
        let entry = &mut self.node_mut(layer)?.kind;
        if let NodeKind::RenderLayer(entry) = entry
            && entry.children() != sorted
        {
            entry.children.list().copy_from_slice(&sorted);
            for (position, node) in sorted.iter().enumerate() {
                let extras = self.nodes.get(*node).and_then(|node| node.extras.as_ref());
                if let Some(layered) = extras.and_then(|extras| extras.layer.as_ref()) {
                    layered.index.set(position as u32);
                }
            }
            self.restructure(layer);
        }
        Ok(())
    }

    /// Sorts the layers whose instructions are about to be written.
    pub(super) fn sort_layers(&mut self) {
        for position in 0..self.layers.len() {
            let id = self.layers[position];
            let Some(node) = self.nodes.get_mut(id) else {
                continue;
            };
            let NodeKind::RenderLayer(layer) = &mut node.kind else {
                continue;
            };
            layer.children.close_gaps();
            let is_sortable = layer.is_sortable;
            let space = self.spaces.get(node.space);
            if is_sortable && space.is_some_and(|space| space.outdated) {
                // The layer exists.
                _ = self.sort_layer(id);
            }
        }
    }
}

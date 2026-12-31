//! Which part masks take in a frame. As in PixiJS, a sprite masks with nothing but its texture, even where it is hidden.

use std::collections::HashMap;

use super::Scene;
use super::emit::apply;
use super::node::{Flags, Node, State};
use crate::interface::{Mask, MaskMethod, NodeId, NodeKind};
use crate::math::Matrix;

/// What the mask of a node does in the current frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum MaskUse {
    /// The mask is not there, so nothing of the node is visible.
    #[default]
    Nothing,
    Shown,
    /// The mask is a sprite that would not be drawn, see [`Hidden`].
    Hidden,
    /// The node is drawn as if it had no mask.
    Ignored,
}

/// Where a mask is that is not shown, so that it has no state.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Hidden {
    pub space: u32,
    /// Relative to the space.
    pub transform: Matrix,
}

impl Scene {
    /// Whether only the texture of a mask counts. Its children, masks, filters, tint and alpha do not.
    pub(super) fn is_texture_mask(&self, mask: &Mask) -> bool {
        let node = self.nodes.get(mask.node);
        node.is_some_and(|node| matches!(node.kind, NodeKind::Sprite(_)))
            && self.mask_method(mask) == MaskMethod::Alpha
    }

    pub(super) fn mask_use(&self, user: &Node) -> MaskUse {
        let extras = user.extras.as_ref();
        extras.map_or(MaskUse::Nothing, |extras| extras.mask_use)
    }

    /// Finds out what the masks do. `all` if any of them may have been shown or hidden. Hidden ones do not tell when they
    /// move, so they are looked at in every frame. Adds sprites that have to be written again to `views`.
    pub(super) fn find_masks(&mut self, all: bool, views: &mut Vec<NodeId>) {
        let mut unseen = std::mem::take(&mut self.unseen_masks);
        if all {
            unseen.clear();
            if !self.hidden_masks.is_empty() {
                let mut hidden = std::mem::take(&mut self.hidden_masks);
                hidden.retain(|mask, _| {
                    let node = self.nodes.get(*mask);
                    node.is_some_and(|node| node.has(Flags::IS_MASK)) && !self.is_drawn(*mask)
                });
                self.hidden_masks = hidden;
            }
            for position in 0..self.masked_nodes.len() {
                let user = self.masked_nodes[position];
                if self.look_at_mask(user, views) {
                    unseen.push(user);
                }
            }
        } else {
            unseen.retain(|user| self.look_at_mask(*user, views));
        }
        self.unseen_masks = unseen;
    }

    /// Returns whether the mask of a node is hidden, but may matter.
    fn look_at_mask(&mut self, user: NodeId, views: &mut Vec<NodeId>) -> bool {
        let Some(mask) = self.mask(user) else {
            return false;
        };
        let mut new = MaskUse::Nothing;
        let mut is_unseen = false;
        if self.is_drawn(mask.node) {
            new = MaskUse::Shown;
        } else if self.is_texture_mask(&mask) {
            is_unseen = true;
            let is_visible = self.nodes.get(mask.node).is_some_and(Node::is_visible);
            if let Some(place) = self.hidden_place(mask.node) {
                new = if is_visible || mask.inverse {
                    self.place_hidden_mask(mask.node, place, views);
                    MaskUse::Hidden
                } else {
                    // Its bounds are empty then, and PixiJS leaves out masks without bounds.
                    MaskUse::Ignored
                };
            }
        }
        if let Some(extras) = self
            .nodes
            .get_mut(user)
            .and_then(|node| node.extras.as_mut())
            && std::mem::replace(&mut extras.mask_use, new) != new
        {
            self.restructure(user);
            self.bounds_changed(Some(user));
        }
        is_unseen
    }

    fn place_hidden_mask(&mut self, mask: NodeId, place: Hidden, views: &mut Vec<NodeId>) {
        let has = |scene: &Self, flag| scene.nodes.get(mask).is_some_and(|node| node.has(flag));
        if !has(self, Flags::PREPARED) {
            self.prepare_sprite(mask);
        }
        if !has(self, Flags::WRITTEN) {
            views.push(mask);
        }
        match self.hidden_masks.insert(mask, place) {
            Some(old) if old == place => {}
            Some(old) if old.space == place.space => self.write_copies(mask),
            _ => self.appearance_of_portal_changed(mask),
        }
    }

    /// Where a node is that is not shown: relative to the space of the closest node around it that is. `None` if it is
    /// not below the root.
    fn hidden_place(&self, id: NodeId) -> Option<Hidden> {
        let mut transform = Matrix::IDENTITY;
        let mut found = None;
        let mut next = Some(id);
        while let Some(current) = next {
            let node = self.nodes.get(current)?;
            if current != id {
                let is_known = node.has(Flags::ENTERED | Flags::SHOWN);
                if !is_known {
                    found = None;
                } else if found.is_none() {
                    let State {
                        transform: mut around,
                        ..
                    } = node.state;
                    around.append(&transform);
                    found = Some(Hidden {
                        space: node.space,
                        transform: around,
                    });
                }
                if node.has(Flags::OWNER) {
                    if self.is_active(node.space) {
                        return found;
                    }
                    found = None;
                }
            } else if node.parent.is_none() && node.has(Flags::OWNER) {
                // The transform of a render group belongs to its space.
                let transform = match self.render_group(id) {
                    Some(_) => Matrix::IDENTITY,
                    None => node.placed_transform(),
                };
                return Some(Hidden {
                    space: node.space,
                    transform,
                });
            }
            transform.prepend(&node.placed_transform());
            next = node.parent;
        }
        None
    }

    /// Prepares the views that decide where hidden masks are.
    pub(super) fn hidden_masks_to_prepare(&self) -> Vec<NodeId> {
        if !self.nests_views {
            return Vec::new();
        }
        let hidden = |user: &NodeId| {
            let mask = self.mask(*user).filter(|_| self.is_drawn(*user))?;
            (self.is_texture_mask(&mask) && !self.is_drawn(mask.node)).then_some(mask.node)
        };
        self.masked_nodes.iter().filter_map(hidden).collect()
    }
}

/// How a node is drawn at another place than its own, and whether its position is rounded. `relation` is what comes on
/// top of its own state.
pub(super) fn copied_state(
    hidden: &HashMap<NodeId, Hidden>,
    (value, relation): (&State, u32),
    (id, node): (NodeId, &Node),
    is_texture_mask: bool,
) -> (State, bool) {
    if !is_texture_mask {
        let state = apply(value, relation, &node.state);
        return (state, node.has(Flags::ROUND_PIXELS));
    }
    let transform = match hidden.get(&id) {
        Some(place) => place.transform,
        None => node.state.transform,
    };
    let state = State {
        transform,
        ..State::START
    };
    let state = State {
        transform: apply(value, relation, &state).transform,
        ..State::START
    };
    (state, false)
}

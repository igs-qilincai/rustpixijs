// The behavior of the methods follows PixiJS v8.24.0 src/scene/container/Container.ts and
// src/scene/container/container-mixins/childrenHelperMixin.ts (MIT, see THIRD_PARTY_NOTICES.md).

use std::collections::{HashMap, HashSet};
use std::ops::Range;

use slotmap::{SecondaryMap, SlotMap};

use super::lifecycle::NodeEvent;
use super::node::{Flags, Node};
use super::{ChildError, Scene};
use crate::interface::{NodeId, NodeKind, Placement, RemoveContext, SceneError, View};
use crate::math::Matrix;

/// How many levels there can be below a node, counting children, masks and what is drawn in layers.
pub const MAX_DEPTH: u32 = 8192;

/// How many of the levels below a node can be render groups, masks or views other than sprites and graphics.
///
/// Most of the scene does without recursion, but views that insert children and renderers with nested render groups
/// use the stack for every level. This is what fits into the 1 MB of a browser without optimizations.
pub const MAX_NESTED: u32 = 256;

/// How much there is below a node.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Height {
    levels: u16,
    /// Those that count for [`MAX_NESTED`].
    nested: u16,
}

impl Height {
    const MAX: Self = Self {
        levels: MAX_DEPTH as u16,
        nested: MAX_NESTED as u16,
    };

    /// The height of a node with a part of this height.
    fn above(self, is_nested: bool) -> Self {
        Self {
            levels: self.levels + 1,
            nested: self.nested + u16::from(is_nested),
        }
    }

    fn max(self, other: Self) -> Self {
        Self {
            levels: self.levels.max(other.levels),
            nested: self.nested.max(other.nested),
        }
    }

    const fn is_within(self, other: Self) -> bool {
        self.levels <= other.levels && self.nested <= other.nested
    }
}

impl Scene {
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a node without a parent.
    pub fn create(&mut self, kind: impl Into<NodeKind>) -> NodeId {
        self.nodes.insert(Node::new(kind.into()))
    }

    pub fn create_view(&mut self, view: impl View) -> NodeId {
        self.create(NodeKind::Custom(Box::new(view)))
    }

    pub fn contains(&self, node: NodeId) -> bool {
        self.nodes.contains_key(node)
    }

    pub fn parent(&self, node: NodeId) -> Option<NodeId> {
        self.nodes.get(node)?.parent
    }

    /// The children of a node, lowest first. Asking again and again while removing children from the middle of a
    /// large list is slow, [`Scene::remove_children`] is not.
    pub fn children(&self, node: NodeId) -> &[NodeId] {
        self.nodes
            .get(node)
            .map_or(&[], |node| node.children.as_slice())
    }

    /// Whether `node` is `ancestor` or somewhere below it.
    pub fn is_inside(&self, node: NodeId, ancestor: NodeId) -> bool {
        std::iter::successors(Some(node), |node| self.parent(*node)).any(|node| node == ancestor)
    }

    /// Adds a node on top of the other children. A node that has a parent already changes to the new one
    /// without leaving the scene. Nothing can become a part of itself, not even through a mask or a layer.
    pub fn add_child(&mut self, parent: NodeId, child: NodeId) -> Result<(), SceneError> {
        if self.node(child)?.parent == Some(parent) {
            // As in PixiJS, it stays there even if the children are sorted.
            self.move_child(parent, child, usize::MAX);
            return Ok(());
        }
        self.insert_child(parent, child, usize::MAX)?;
        // PixiJS does this for no other way to add children.
        if self.z_index(child) != 0.0 {
            self.z_index_changed(child);
        }
        Ok(())
    }

    /// Like [`Scene::add_child`], at an index of the children.
    pub fn add_child_at(
        &mut self,
        parent: NodeId,
        child: NodeId,
        index: usize,
    ) -> Result<(), ChildError> {
        self.node(child)?;
        let count = self.node(parent)?.children.len();
        if index > count {
            return Err(ChildError::Index { index, count });
        }
        Ok(self.insert_child(parent, child, index)?)
    }

    fn insert_child(
        &mut self,
        parent: NodeId,
        child: NodeId,
        index: usize,
    ) -> Result<(), SceneError> {
        self.check_child(parent, child)?;
        let old_parent = self.node(child)?.parent;
        if old_parent == Some(parent) {
            if self.move_child(parent, child, index) {
                self.children_need_sort(parent);
            }
            return Ok(());
        }
        if old_parent.is_some() {
            let old_place = self.unlink(child);
            if self.has_listeners() {
                self.notify_unlinked(old_place, child);
                // The listeners may have changed anything.
                self.check_child(parent, child)?;
                if self.node(child)?.parent.is_some() {
                    self.unlink(child);
                }
            }
        }
        let index = self.link(parent, child, index);
        if old_parent.is_some() {
            self.follow_parent(parent, child);
        }
        if self.has_listeners() {
            self.notify(parent, &NodeEvent::ChildAdded { child, index });
            self.notify(child, &NodeEvent::Added { parent });
        }
        Ok(())
    }

    /// Nodes that have a state are below others that have one. A node came from somewhere else, so this may not be the
    /// case any more.
    fn follow_parent(&mut self, parent: NodeId, child: NodeId) {
        let is_entered = |node: &NodeId| {
            self.nodes
                .get(*node)
                .is_some_and(|node| node.has(Flags::ENTERED))
        };
        if is_entered(&parent) || !is_entered(&child) {
            return;
        }
        let mut around = std::iter::successors(Some(parent), |node| self.parent(*node));
        if !around.any(|node| is_entered(&node)) {
            self.leave(child);
            return;
        }
        // The parent is new in the scene. Views do not have to know that.
        let mut stack = vec![child];
        while let Some(id) = stack.pop() {
            // Render groups have their states for themselves.
            if let Some(node) = self.nodes.get_mut(id)
                && !node.has(Flags::OWNER)
            {
                node.flags.remove(Flags::STATE);
                node.flags.insert(Flags::NEW);
                stack.extend(node.children.entries());
            }
        }
    }

    fn check_child(&mut self, parent: NodeId, child: NodeId) -> Result<(), SceneError> {
        self.node(child)?;
        let kind = &self.node(parent)?.kind;
        if let NodeKind::RenderLayer(_) = kind {
            return Err(SceneError::NoChildrenAllowed(parent));
        }
        let is_expected = kind.accepts_children();
        if self.is_part_of(parent, child) {
            return Err(SceneError::Cycle(child));
        }
        self.reserve_depth(parent, child)?;
        if !is_expected && !std::mem::replace(&mut self.warned_of_children, true) {
            log::warn!("{parent:?} got a child, but only containers are meant to have children");
        }
        Ok(())
    }

    /// Changes the place among the children of the same parent. Returns whether it was at another one.
    fn move_child(&mut self, parent: NodeId, child: NodeId, index: usize) -> bool {
        let Some(position) = self.child_position(parent, child) else {
            return false;
        };
        let Some(entry) = self.nodes.get_mut(parent) else {
            return false;
        };
        if index >= entry.children.len() - 1 {
            if position + 1 == entry.children.entries().len() {
                return false;
            }
            entry.children.remove(position);
            let position = entry.children.push(child);
            if let Some(child) = self.nodes.get(child) {
                child.index.set(position);
            }
        } else {
            let position = entry.children.dense_position(position);
            if position == index {
                return false;
            }
            let list = entry.children.list();
            list.remove(position);
            list.insert(index, child);
            if let Some(child) = self.nodes.get(child) {
                child.index.set(index as u32);
            }
        }
        self.order_changed(parent);
        true
    }

    /// Returns the index of the child, which must not have a parent.
    fn link(&mut self, parent: NodeId, child: NodeId, index: usize) -> usize {
        let Some(entry) = self.nodes.get_mut(parent) else {
            return 0;
        };
        let count = entry.children.len();
        let position = if index >= count {
            entry.children.push(child)
        } else {
            entry.children.list().insert(index, child);
            index as u32
        };
        // Sprites and graphics do not place their children.
        self.nests_views |= matches!(entry.kind, NodeKind::Custom(_));
        let (space, depth) = (entry.space, entry.depth + 1);
        let is_entered = entry.has(Flags::ENTERED);
        if let Some(child) = self.nodes.get_mut(child) {
            child.parent = Some(parent);
            child.index.set(position);
            child.flags.insert(Flags::NEW);
        }
        // A tree that was drawn as a mask without a parent has one now.
        self.drop_loose_space(child);
        if is_entered {
            self.enter(child, space, depth);
        }
        self.children_need_sort(parent);
        self.children_changed(parent);
        self.appearance_changed(child);
        index.min(count)
    }

    /// A child came or changed its index. As in PixiJS, children that left or exchanged their places are no reason to
    /// sort.
    fn children_need_sort(&mut self, parent: NodeId) {
        if self
            .nodes
            .get(parent)
            .is_some_and(|node| node.has(Flags::SORTABLE))
        {
            self.needs_sort(parent);
        }
    }

    /// Other children are there than before.
    fn children_changed(&mut self, parent: NodeId) {
        self.order_changed(parent);
        self.bounds_changed(Some(parent));
    }

    /// The same children are in another order.
    pub(super) fn order_changed(&mut self, parent: NodeId) {
        self.tree_revision += 1;
        self.view_changed(parent);
        self.restructure(parent);
    }

    /// The position among the entries of the parent.
    pub(super) fn child_position(&self, parent: NodeId, child: NodeId) -> Option<usize> {
        let node = self.nodes.get(child)?;
        if node.parent != Some(parent) {
            return None;
        }
        self.nodes.get(parent)?.children.find(child, &node.index)
    }

    /// Removes a node from its parent. It stays usable.
    pub fn detach(&mut self, node: NodeId) -> Result<(), SceneError> {
        if self.node(node)?.parent.is_some() {
            let old_place = self.unlink(node);
            self.leave(node);
            self.notify_unlinked(old_place, node);
        }
        Ok(())
    }

    fn notify_unlinked(&mut self, old_place: Option<(NodeId, usize)>, child: NodeId) {
        if self.has_listeners()
            && let Some((parent, index)) = old_place
        {
            self.notify(parent, &NodeEvent::ChildRemoved { child, index });
            self.notify(child, &NodeEvent::Removed { parent });
        }
    }

    /// Removes the children in a range of indices and returns them, last one first. The end can be larger than the
    /// number of children. An empty range is an error unless there are no children.
    pub fn remove_children(
        &mut self,
        parent: NodeId,
        range: Range<usize>,
    ) -> Result<Vec<NodeId>, ChildError> {
        let children = self.node(parent)?.children.as_slice();
        let count = children.len();
        let index = range.start;
        if range.is_empty() && (range.start != range.end || count > 0) {
            return Err(ChildError::Index { index, count });
        }
        let range = index.min(count)..range.end.min(count);
        let removed = children.get(range.clone()).unwrap_or_default();
        let removed: Vec<_> = removed.iter().rev().copied().collect();
        if removed.is_empty() {
            return Ok(removed);
        }
        for &child in &removed {
            self.reset_link(child);
        }
        if let Some(entry) = self.nodes.get_mut(parent) {
            entry.children.list().drain(range);
        }
        self.children_changed(parent);
        for &child in &removed {
            self.leave(child);
        }
        if self.has_listeners() {
            for (index, &child) in removed.iter().enumerate() {
                self.notify(parent, &NodeEvent::ChildRemoved { child, index });
                self.notify(child, &NodeEvent::Removed { parent });
            }
        }
        Ok(removed)
    }

    /// The child at an index, lowest first.
    pub fn child_at(&self, parent: NodeId, index: usize) -> Result<NodeId, ChildError> {
        let children = self.node(parent)?.children.as_slice();
        let count = children.len();
        let child = children.get(index).copied();
        child.ok_or(ChildError::Index { index, count })
    }

    /// Where a node is among the children of its parent.
    pub fn child_index(&self, parent: NodeId, child: NodeId) -> Result<usize, ChildError> {
        self.node(child)?;
        let entry = self.node(parent)?;
        let position = self.child_position(parent, child);
        let position = position.ok_or(ChildError::NotAChild(child))?;
        Ok(entry.children.dense_position(position))
    }

    /// Moves a child to another index.
    pub fn set_child_index(
        &mut self,
        parent: NodeId,
        child: NodeId,
        index: usize,
    ) -> Result<(), ChildError> {
        self.node(child)?;
        let count = self.node(parent)?.children.len();
        if index >= count {
            return Err(ChildError::Index { index, count });
        }
        if self.child_position(parent, child).is_none() {
            return Err(ChildError::NotAChild(child));
        }
        if self.move_child(parent, child, index) {
            self.children_need_sort(parent);
        }
        Ok(())
    }

    /// Exchanges the places of two children of the same parent.
    pub fn swap_children(
        &mut self,
        parent: NodeId,
        first: NodeId,
        second: NodeId,
    ) -> Result<(), ChildError> {
        let index = self.child_index(parent, first)?;
        let other = self.child_index(parent, second)?;
        if index == other {
            return Ok(());
        }
        if let Some(entry) = self.nodes.get_mut(parent) {
            entry.children.list().swap(index, other);
        }
        for (child, index) in [(first, other), (second, index)] {
            if let Some(child) = self.nodes.get(child) {
                child.index.set(index as u32);
            }
        }
        self.order_changed(parent);
        Ok(())
    }

    /// Like [`Scene::add_child`], and changes the transform of the child so that it stays where it is.
    pub fn reparent_child(&mut self, parent: NodeId, child: NodeId) -> Result<(), SceneError> {
        self.reparent(parent, child, usize::MAX)
    }

    /// Like [`Scene::reparent_child`], at an index of the children.
    pub fn reparent_child_at(
        &mut self,
        parent: NodeId,
        child: NodeId,
        index: usize,
    ) -> Result<(), ChildError> {
        if self.node(child)?.parent == Some(parent) {
            return self.set_child_index(parent, child, index);
        }
        let count = self.node(parent)?.children.len();
        if index > count {
            return Err(ChildError::Index { index, count });
        }
        Ok(self.reparent(parent, child, index)?)
    }

    fn reparent(&mut self, parent: NodeId, child: NodeId, index: usize) -> Result<(), SceneError> {
        if self.node(child)?.parent == Some(parent) {
            return self.insert_child(parent, child, index);
        }
        let mut transform = self.global_transform(child)?;
        self.insert_child(parent, child, index)?;
        let mut to_parent = self.global_transform(parent)?;
        to_parent.invert();
        transform.prepend(&to_parent);
        self.set_transform(child, transform)
    }

    /// Puts a node into the place of another one, with the same transform, and detaches that one.
    pub fn replace_child(&mut self, old: NodeId, new: NodeId) -> Result<(), ChildError> {
        let parent = self.node(old)?.parent.ok_or(ChildError::NotAChild(old))?;
        let transform = self.transform(old);
        let index = self.child_index(parent, old)?;
        if old == new {
            return Ok(());
        }
        self.insert_child(parent, new, index)?;
        self.set_transform(new, transform)?;
        Ok(self.detach(old)?)
    }

    /// Deletes a node with everything below it.
    pub fn destroy(&mut self, node: NodeId) -> Result<(), SceneError> {
        let parent = self.node(node)?.parent;
        if self.has_listeners() {
            self.leave(node);
            self.destroy_and_notify(node, true);
            return Ok(());
        }
        if parent.is_some() {
            self.unlink(node);
        } else {
            self.reset_link(node);
        }
        self.leave(node);
        let mut stack = vec![node];
        while let Some(id) = stack.pop() {
            if let Some(node) = self.delete(id) {
                stack.extend(node.children.as_slice().iter().rev());
            }
        }
        Ok(())
    }

    /// Deletes a node. Its children stay without a parent.
    pub fn destroy_keeping_children(&mut self, node: NodeId) -> Result<(), SceneError> {
        self.node(node)?;
        self.leave(node);
        self.destroy_and_notify(node, false);
        Ok(())
    }

    /// Follows the order of events in PixiJS.
    fn destroy_and_notify(&mut self, node: NodeId, with_children: bool) {
        let mut stack = vec![node];
        while let Some(id) = stack.pop() {
            let count = self.children(id).len();
            let children = self.remove_children(id, 0..count).unwrap_or_default();
            // It may be gone because of a listener.
            _ = self.detach(id);
            // Listeners may also have added something again.
            for child in self.children(id).to_vec() {
                self.reset_link(child);
                self.leave(child);
            }
            self.unlink(id);
            self.leave(id);
            if let Some(node) = self.delete(id)
                && let Some(extras) = node.extras
            {
                self.notify_destroyed(id, extras.listeners);
            }
            if with_children {
                stack.extend(children.into_iter().rev());
            }
        }
    }

    /// Removes a node that has left the scene already.
    fn delete(&mut self, id: NodeId) -> Option<Node> {
        const LISTED: Flags = Flags::LAYERED.union(Flags::READER).union(Flags::CALLED);
        let flags = self.nodes.get(id)?.flags;
        if flags.contains(Flags::MASKED) {
            self.release_mask(id);
        }
        if flags.contains(Flags::LAYERED) {
            // The node exists.
            _ = self.detach_from_layer(id);
        }
        self.lists_outdated |= flags.intersects(LISTED);
        let node = self.nodes.remove(id)?;
        if node.has(Flags::OWNER) {
            self.free_space(node.space);
        }
        if node.has(Flags::COPIED) {
            self.copies.remove(&id);
        }
        if node.has(Flags::LISTENERS) {
            self.listening_nodes -= 1;
        }
        // As in PixiJS, nodes in a layer that is gone are not drawn until they are detached from it.
        self.lists_outdated |= matches!(node.kind, NodeKind::RenderLayer(_));
        if node.has(Flags::IS_MASK)
            && let Some(extras) = &node.extras
        {
            for &user in &extras.masked {
                self.restructure(user);
                self.bounds_changed(Some(user));
            }
        }
        self.work = true;
        Some(node)
    }

    /// Takes a node away from its parent, without telling its view. Returns the parent, and the index if there are
    /// listeners who want to know it.
    fn unlink(&mut self, node: NodeId) -> Option<(NodeId, usize)> {
        let parent = self.nodes.get(node).and_then(|node| node.parent);
        let mut index = 0;
        if let Some(parent) = parent {
            let has_listeners = self.has_listeners();
            if let Some(position) = self.child_position(parent, node)
                && let Some(entry) = self.nodes.get_mut(parent)
            {
                if has_listeners {
                    index = entry.children.dense_position(position);
                }
                let had_gaps = entry.children.has_gaps();
                entry.children.remove(position);
                if entry.children.has_gaps() && !had_gaps {
                    self.with_gaps.push(parent);
                }
            }
            self.children_changed(parent);
        }
        self.reset_link(node);
        Some((parent?, index))
    }

    fn reset_link(&mut self, node: NodeId) {
        self.appearance_changed(node);
        self.heights_exact = false;
        let Some(entry) = self.nodes.get_mut(node) else {
            return;
        };
        entry.parent = None;
        if entry.has(Flags::PLACED) {
            entry.flags.remove(Flags::PLACED | Flags::PLACED_HIDDEN);
            entry.extras_mut().placement = Placement::default();
        }
        if entry.has(Flags::LAYERED) {
            // The node exists.
            _ = self.detach_from_layer(node);
        }
        self.create_loose_space(node);
    }

    /// Tells the views of a node and everything below it that they left the scene, parents first.
    pub(super) fn leave(&mut self, node: NodeId) {
        const FORGOTTEN: Flags = Flags::STATE
            .union(Flags::PREPARED)
            .union(Flags::VALIDATED)
            .union(Flags::WRITTEN)
            .union(Flags::IN_USE)
            .union(Flags::READER);
        let mut masks = HashSet::new();
        let mut stack = std::mem::take(&mut self.stack);
        let start = stack.len();
        stack.push(node);
        while stack.len() > start
            && let Some(id) = stack.pop()
        {
            let Some(node) = self.nodes.get_mut(id) else {
                continue;
            };
            stack.extend(node.children.entries().iter().rev());
            let was_in_use = node.has(Flags::IN_USE);
            self.lists_outdated |= node.has(Flags::READER);
            node.flags.remove(FORGOTTEN);
            node.flags.insert(Flags::NEW);
            let inputs = std::mem::take(&mut node.inputs);
            if was_in_use {
                if let Some(view) = node.kind.view_mut() {
                    view.removed(&mut RemoveContext::new(
                        id,
                        &mut self.textures,
                        &self.resources,
                        &self.queue,
                    ));
                }
            }
            let (is_owner, is_masked, space) =
                (node.has(Flags::OWNER), node.has(Flags::MASKED), node.space);
            self.dependencies.release(&inputs, &mut self.nodes);
            if is_owner && let Some(space) = self.spaces.get_mut(space) {
                space.fresh = true;
                space.outdated = true;
            }
            // Whoever asks for them again has to run the views.
            self.bounds_changed(Some(id));
            if is_masked
                && let Some(mask) = self.mask(id)
                && self.is_abandoned(mask.node)
                && masks.insert(mask.node)
            {
                // Its mask left with it.
                stack.push(mask.node);
            }
        }
        self.stack = stack;
        self.stack.truncate(start);
    }

    /// Whether a node is a mask without a parent and none of its users is in the scene.
    fn is_abandoned(&self, mask: NodeId) -> bool {
        let is_entered = |node: &NodeId| {
            self.nodes
                .get(*node)
                .is_some_and(|node| node.has(Flags::ENTERED))
        };
        self.nodes
            .get(mask)
            .is_some_and(|node| node.parent.is_none() && !node.masked().iter().any(is_entered))
    }

    /// Whether `whole` cannot be drawn without `part`, which is somewhere below it, in one of the masks or in
    /// a layer.
    pub(super) fn is_part_of(&self, part: NodeId, whole: NodeId) -> bool {
        if part == whole {
            return true;
        }
        if self
            .nodes
            .get(whole)
            .is_none_or(|node| node.height.levels == 0)
        {
            return false;
        }
        let mut seen = HashSet::new();
        let mut waiting = Vec::new();
        // Goes upwards, because a node has only one parent.
        let mut next = Some(part);
        while let Some(id) = next.or_else(|| waiting.pop()) {
            if id == whole {
                return true;
            }
            let Some(node) = self.nodes.get(id) else {
                next = None;
                continue;
            };
            if node.flags.intersects(Flags::IS_MASK | Flags::LAYERED) && seen.insert(id) {
                waiting.extend(node.masked());
                waiting.extend(node.layer());
            }
            next = node.parent;
        }
        false
    }

    /// Whether drawing a node needs the stack once more.
    fn is_nested(&self, node: &Node) -> bool {
        matches!(node.kind, NodeKind::Custom(_)) || self.group_id(node).is_some()
    }

    /// Makes sure that `lower` can become a child of `upper` or be drawn in that layer.
    pub(super) fn reserve_depth(&mut self, upper: NodeId, lower: NodeId) -> Result<(), SceneError> {
        self.reserve(&[upper], lower, false)
    }

    /// Makes sure that `mask` can become the mask of `user`.
    pub(super) fn reserve_mask_depth(
        &mut self,
        user: NodeId,
        mask: NodeId,
    ) -> Result<(), SceneError> {
        self.reserve(&[user], mask, true)
    }

    /// Makes sure that a node can have a render group.
    pub(super) fn reserve_group_depth(&mut self, node: NodeId) -> Result<(), SceneError> {
        let entry = self.node(node)?;
        if self.is_nested(entry) {
            return Ok(());
        }
        // Masks count in any case.
        let uppers: Vec<_> = entry.parent.into_iter().chain(entry.layer()).collect();
        self.reserve(&uppers, node, true)
    }

    fn reserve(
        &mut self,
        uppers: &[NodeId],
        lower: NodeId,
        is_nested: bool,
    ) -> Result<(), SceneError> {
        for &upper in uppers {
            if self.raise(upper, lower, is_nested) {
                continue;
            }
            if !self.heights_exact {
                self.measure_heights();
                if self.raise(upper, lower, is_nested) {
                    continue;
                }
            }
            // The others may be higher now than necessary.
            self.heights_exact = false;
            return Err(SceneError::TooDeep(lower));
        }
        Ok(())
    }

    /// Makes a node high enough for `lower` to become a part of it, and everything it is a part of as well. Changes
    /// nothing if that would be too much.
    fn raise(&mut self, node: NodeId, lower: NodeId, is_nested: bool) -> bool {
        let Some(part) = self.nodes.get(lower) else {
            return true;
        };
        let height = part.height.above(is_nested || self.is_nested(part));
        let mut raised = HashMap::new();
        for is_final in [false, true] {
            let mut waiting = Vec::new();
            let mut next = Some((node, height));
            while let Some((id, height)) = next.take().or_else(|| waiting.pop()) {
                let Some(node) = self.nodes.get(id) else {
                    continue;
                };
                if height.is_within(node.height) {
                    continue;
                }
                if !height.is_within(Height::MAX) {
                    return false;
                }
                let mut height = height.max(node.height);
                let is_nested = self.is_nested(node);
                if node.flags.intersects(Flags::IS_MASK | Flags::LAYERED) {
                    // The first pass changes nothing, so it has to remember where it was.
                    if !is_final {
                        let known = raised.entry(id).or_insert(node.height);
                        if height.is_within(*known) {
                            continue;
                        }
                        height = height.max(*known);
                        *known = height;
                    }
                    let users = node.masked().iter();
                    waiting.extend(users.map(|user| (*user, height.above(true))));
                    waiting.extend(node.layer().map(|layer| (layer, height.above(is_nested))));
                }
                next = node.parent.map(|parent| (parent, height.above(is_nested)));
                if is_final && let Some(node) = self.nodes.get_mut(id) {
                    node.height = height;
                }
            }
        }
        true
    }

    /// Heights only grow while the tree changes. This finds out what they really are.
    fn measure_heights(&mut self) {
        let mut parts = SecondaryMap::new();
        let mut ready = Vec::new();
        for (id, node) in &mut self.nodes {
            node.height = Height::default();
            let count = node.children.len()
                + usize::from(node.has(Flags::MASKED))
                + match &node.kind {
                    NodeKind::RenderLayer(layer) => layer.children().len(),
                    _ => 0,
                };
            if count == 0 {
                ready.push(id);
            } else {
                parts.insert(id, count);
            }
        }
        let mut uppers = Vec::new();
        while let Some(id) = ready.pop() {
            let Some(node) = self.nodes.get(id) else {
                continue;
            };
            let height = node.height.above(self.is_nested(node));
            uppers.extend(node.parent.map(|parent| (parent, height)));
            uppers.extend(node.layer().map(|layer| (layer, height)));
            let as_mask = node.height.above(true);
            uppers.extend(node.masked().iter().map(|user| (*user, as_mask)));
            for (upper, height) in uppers.drain(..) {
                if let Some(node) = self.nodes.get_mut(upper) {
                    node.height = node.height.max(height);
                }
                if let Some(count) = parts.get_mut(upper) {
                    *count -= 1;
                    if *count == 0 {
                        ready.push(upper);
                    }
                }
            }
        }
        self.heights_exact = true;
    }

    /// The transform from the coordinates of a node to those around `top`, or around its topmost parent.
    pub(super) fn chain_transform(&self, node: NodeId, top: Option<NodeId>) -> Matrix {
        Self::chain_of(&self.nodes, node, top)
    }

    pub(super) fn chain_of(
        nodes: &SlotMap<NodeId, Node>,
        node: NodeId,
        top: Option<NodeId>,
    ) -> Matrix {
        let mut transform = Matrix::IDENTITY;
        let mut next = Some(node);
        while let Some(id) = next
            && let Some(node) = nodes.get(id)
        {
            // The view around the top has no say.
            let is_top = Some(id) == top;
            transform.prepend(&if is_top {
                node.local
            } else {
                node.placed_transform()
            });
            next = node.parent.filter(|_| !is_top);
        }
        transform
    }

    pub(super) fn node(&self, node: NodeId) -> Result<&Node, SceneError> {
        self.nodes.get(node).ok_or(SceneError::UnknownNode(node))
    }

    pub(super) fn node_mut(&mut self, node: NodeId) -> Result<&mut Node, SceneError> {
        self.nodes
            .get_mut(node)
            .ok_or(SceneError::UnknownNode(node))
    }
}

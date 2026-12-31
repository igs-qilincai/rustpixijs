use std::cmp::Ordering;

use super::node::Flags;
use super::{ChildError, Scene};
use crate::interface::{NodeId, NodeKind, SceneError};

/// Runs shorter than this are extended.
const SHORT_RUN: usize = 16;

/// Stable, and fast for lists that are almost in order. In contrast to the standard library, it does not panic if the
/// answers of `compare` contradict each other.
pub(super) fn merge_sort<T: Copy>(list: &mut [T], mut compare: impl FnMut(&T, &T) -> Ordering) {
    let mut ends = Vec::new();
    let mut start = 0;
    while start < list.len() {
        let mut end = start + 1;
        while end < list.len() && compare(&list[end - 1], &list[end]) != Ordering::Greater {
            end += 1;
        }
        while end < list.len() && end < start + SHORT_RUN {
            let item = list[end];
            let mut position = end;
            while position > start && compare(&list[position - 1], &item) == Ordering::Greater {
                list[position] = list[position - 1];
                position -= 1;
            }
            list[position] = item;
            end += 1;
        }
        ends.push(end);
        start = end;
    }
    if ends.len() <= 1 {
        return;
    }

    let mut from = list.to_vec();
    let mut to = Vec::with_capacity(list.len());
    let mut merged = Vec::with_capacity(ends.len().div_ceil(2));
    while ends.len() > 1 {
        to.clear();
        merged.clear();
        let mut start = 0;
        for pair in ends.chunks(2) {
            let middle = pair[0];
            let end = pair.get(1).copied().unwrap_or(middle);
            let (mut left, mut right) = (&from[start..middle], &from[middle..end]);
            while let (Some(first), Some(second)) = (left.first(), right.first()) {
                if compare(first, second) == Ordering::Greater {
                    to.push(*second);
                    right = &right[1..];
                } else {
                    to.push(*first);
                    left = &left[1..];
                }
            }
            to.extend_from_slice(left);
            to.extend_from_slice(right);
            merged.push(end);
            start = end;
        }
        std::mem::swap(&mut from, &mut to);
        std::mem::swap(&mut ends, &mut merged);
    }
    list.copy_from_slice(&from);
}

/// The order of children.
impl Scene {
    /// Children with a higher z index are above those with a lower one. If it is not zero, this turns on
    /// [`Scene::set_sortable_children`] for the parent. The next frame sorts the children.
    pub fn set_z_index(&mut self, node: NodeId, z_index: f32) -> Result<(), SceneError> {
        if self.node(node)?.z_index() != z_index {
            self.node_mut(node)?.extras_mut().z_index = z_index;
            self.z_index_changed(node);
        }
        Ok(())
    }

    pub fn z_index(&self, node: NodeId) -> f32 {
        self.nodes.get(node).map_or(0.0, |node| node.z_index())
    }

    pub(super) fn z_index_changed(&mut self, node: NodeId) {
        let Some(entry) = self.nodes.get(node) else {
            return;
        };
        let (parent, layer) = (entry.parent, entry.layer());
        if let Some(layer) = layer {
            self.restructure(layer);
        }
        if let Some(parent) = parent {
            _ = self.set_sortable_children(parent, true);
            self.needs_sort(parent);
        }
    }

    pub(super) fn needs_sort(&mut self, parent: NodeId) {
        self.work = true;
        if let Some(entry) = self.nodes.get_mut(parent)
            && !entry.has(Flags::SORT_DIRTY)
        {
            entry.flags.insert(Flags::SORT_DIRTY);
            self.unsorted.push(parent);
        }
    }

    /// Whether the children are sorted by their z index in the frame after they changed. For a
    /// [`RenderLayer`](super::RenderLayer), this is about the nodes in the layer.
    pub fn set_sortable_children(
        &mut self,
        node: NodeId,
        sortable: bool,
    ) -> Result<(), SceneError> {
        let entry = self.node_mut(node)?;
        if let NodeKind::RenderLayer(layer) = &mut entry.kind {
            // As in PixiJS, this alone is no reason to write new instructions.
            layer.set_sortable(sortable);
            return Ok(());
        }
        let was_sortable = entry.has(Flags::SORTABLE);
        entry.flags.set(Flags::SORTABLE, sortable);
        // Frames forget about nodes that are not sortable.
        if sortable && !was_sortable && entry.has(Flags::SORT_DIRTY) {
            self.unsorted.push(node);
            self.work = true;
        }
        Ok(())
    }

    pub fn sortable_children(&self, node: NodeId) -> bool {
        self.nodes.get(node).is_some_and(|node| match &node.kind {
            NodeKind::RenderLayer(layer) => layer.is_sortable(),
            _ => node.has(Flags::SORTABLE),
        })
    }

    /// Whether [`Scene::sort_children`] has something to do.
    pub fn sort_dirty(&self, node: NodeId) -> bool {
        self.nodes
            .get(node)
            .is_some_and(|node| node.has(Flags::SORT_DIRTY))
    }

    /// Sorts the children by their z index now, if they or their z index changed. Those with the same one keep their
    /// order.
    pub fn sort_children(&mut self, node: NodeId) -> Result<(), SceneError> {
        let entry = self.node_mut(node)?;
        if !entry.has(Flags::SORT_DIRTY) {
            return Ok(());
        }
        entry.flags.remove(Flags::SORT_DIRTY);
        let mut sorted = self.children(node).to_vec();
        self.sort_by_z_index(&mut sorted);
        self.use_order(node, &sorted);
        Ok(())
    }

    /// Sorts the children in another way now, once. Those that are equal keep their order.
    ///
    /// For something that all children have, such as their position, [`Scene::sort_children_by_key`] is faster.
    pub fn sort_children_by(
        &mut self,
        node: NodeId,
        mut compare: impl FnMut(&Self, NodeId, NodeId) -> Ordering,
    ) -> Result<(), SceneError> {
        let mut sorted = self.node(node)?.children.as_slice().to_vec();
        merge_sort(&mut sorted, |a, b| compare(self, *a, *b));
        self.use_order(node, &sorted);
        Ok(())
    }

    /// Sorts the children by a key now, once, lowest first. Those that are equal or cannot be compared keep their
    /// order.
    pub fn sort_children_by_key<K: Copy + PartialOrd>(
        &mut self,
        node: NodeId,
        mut key: impl FnMut(&Self, NodeId) -> K,
    ) -> Result<(), SceneError> {
        let children = self.node(node)?.children.as_slice().iter();
        let mut keys: Vec<_> = children.map(|child| (key(self, *child), *child)).collect();
        merge_sort(&mut keys, |(a, _), (b, _)| {
            a.partial_cmp(b).unwrap_or(Ordering::Equal)
        });
        let sorted: Vec<_> = keys.into_iter().map(|(_, child)| child).collect();
        self.use_order(node, &sorted);
        Ok(())
    }

    /// Gives the children the order of a list that contains every one of them once.
    pub fn set_child_order(&mut self, node: NodeId, order: &[NodeId]) -> Result<(), ChildError> {
        let current = self.node(node)?.children.as_slice();
        let (index, count) = (order.len(), current.len());
        if index != count {
            return Err(ChildError::Index { index, count });
        }
        for (position, &child) in order.iter().enumerate() {
            let entry = self.node(child)?;
            if entry.parent != Some(node) {
                return Err(ChildError::NotAChild(child));
            }
            entry.index.set(position as u32);
        }
        for (position, &child) in order.iter().enumerate() {
            // Another place for the same child has replaced this one.
            if self.node(child)?.index.get() != position as u32 {
                return Err(ChildError::NotAChild(child));
            }
        }
        self.use_order(node, order);
        Ok(())
    }

    /// `order` has the same children as the node.
    fn use_order(&mut self, node: NodeId, order: &[NodeId]) {
        let Some(entry) = self.nodes.get_mut(node) else {
            return;
        };
        if entry.children.as_slice() == order {
            return;
        }
        let list = std::mem::take(entry.children.list());
        for (position, (&old, &new)) in list.iter().zip(order).enumerate() {
            if old != new
                && let Some(child) = self.nodes.get(new)
            {
                child.index.set(position as u32);
            }
        }
        if let Some(entry) = self.nodes.get_mut(node) {
            let children = entry.children.list();
            *children = list;
            children.copy_from_slice(order);
        }
        self.order_changed(node);
    }

    pub(super) fn sort_by_z_index(&self, list: &mut [NodeId]) {
        let mut keys: Vec<_> = list
            .iter()
            .map(|node| (self.z_index(*node), *node))
            .collect();
        merge_sort(&mut keys, |(a, _), (b, _)| {
            a.partial_cmp(b).unwrap_or(Ordering::Equal)
        });
        for (entry, (_, node)) in list.iter_mut().zip(keys) {
            *entry = node;
        }
    }

    /// Sorts the children of all nodes where that is necessary, and closes gaps between them.
    pub(super) fn sort_changed_children(&mut self) {
        while let Some(node) = self.unsorted.pop() {
            // Otherwise, it stays as it is until that changes. It may also be gone.
            if self.sortable_children(node) {
                _ = self.sort_children(node);
            }
        }
        while let Some(node) = self.with_gaps.pop() {
            if let Some(node) = self.nodes.get_mut(node) {
                node.children.close_gaps();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test as test;

    #[test]
    fn sorts_like_the_standard_library() {
        let mut random = 1_u32;
        for length in 0..300 {
            let mut list: Vec<(u32, usize)> = (0..length)
                .map(|index| {
                    random = random.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    (random >> 27, index)
                })
                .collect();
            let mut expected = list.clone();
            expected.sort_by_key(|(key, _)| *key);
            merge_sort(&mut list, |a, b| a.0.cmp(&b.0));
            assert_eq!(list, expected);
        }
    }

    #[test]
    fn contradictions_are_no_problem() {
        let mut list: Vec<u32> = (0..1000).collect();
        let mut calls = 0_u32;
        merge_sort(&mut list, |_, _| {
            calls = calls.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            [Ordering::Less, Ordering::Equal, Ordering::Greater][(calls >> 20) as usize % 3]
        });
        list.sort_unstable();
        assert!(list.into_iter().eq(0..1000));
    }
}

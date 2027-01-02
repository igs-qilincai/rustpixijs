use std::collections::HashSet;

use super::Scene;
use super::emit::{Copied, Relation};
use super::node::{Flags, Node, Paint, State};
use super::portals::Drawn;
use super::sections::MeasuredSection;
use crate::interface::{BlendMode, NodeId, RenderGroup, RenderGroupId, SceneError};
use crate::math::Matrix;

/// Nodes whose states are relative to the same node, their owner. That is a node with a render group, or the top of
/// a tree that is used as a mask without having a parent.
///
/// The states inside of a space depend on nothing around it. So nothing in it has to be computed again when the
/// whole space moves, or when frames with different roots take turns.
pub(super) struct Space {
    pub owner: NodeId,
    pub group: Option<RenderGroupId>,
    /// Nothing inside has been looked at yet.
    pub fresh: bool,
    /// Nodes whose state has to be computed again, by their depth.
    dirty: Vec<Vec<NodeId>>,
    is_dirty: bool,
    /// Nodes whose new state is not in the instructions yet.
    pub moved: Vec<NodeId>,
    /// Shown nodes whose views have to run.
    pub stale: Vec<NodeId>,
    /// Whether the instructions have to be written from scratch.
    pub outdated: bool,
    /// The run in which the present list of changes was started.
    pub changes_since: u64,

    /// The space that contains the owner.
    around: Option<u32>,
    /// The same, unless this is the space of the root.
    pub parent: Option<u32>,
    /// The spaces directly within it.
    inner: Vec<u32>,
    /// Takes part in the current frame.
    pub active: bool,
    /// The last run in which its instructions were brought up to date.
    pub last_run: u64,
    /// The state of the owner relative to the space around it.
    pub outer: State,
    /// Whether it is drawn from a texture.
    pub is_cached: bool,
    /// Tint and alpha since the closest cached group.
    pub paint: Paint,
    /// The closest space around it that is drawn into a target of its own, or itself.
    pub surface: u32,
    pub to_surface: Matrix,
    /// Its content is written into the instructions of others, because it is drawn in several places.
    pub inlined: bool,
    /// Where its content is drawn. Only known if there are masks or layers.
    pub content: Drawn,

    /// What it contains besides its own nodes at their own place.
    pub copies: Vec<Copied>,
    pub relations: Vec<Relation>,
    pub sections: Vec<MeasuredSection>,
    /// The bounds of the group depend on masks that are elsewhere.
    pub has_foreign_masks: bool,
}

impl Space {
    fn new(owner: NodeId, group: Option<RenderGroupId>) -> Self {
        Self {
            owner,
            group,
            fresh: true,
            dirty: Vec::new(),
            is_dirty: false,
            moved: Vec::new(),
            stale: Vec::new(),
            outdated: true,
            changes_since: 0,
            around: None,
            parent: None,
            inner: Vec::new(),
            active: false,
            last_run: 0,
            outer: State::default(),
            is_cached: false,
            paint: State::START.paint,
            surface: 0,
            to_surface: Matrix::IDENTITY,
            inlined: false,
            content: Drawn::Nowhere,
            copies: Vec::new(),
            relations: Vec::new(),
            sections: Vec::new(),
            has_foreign_masks: false,
        }
    }

    /// What its content starts from, relative to the surface.
    pub const fn content_state(&self) -> State {
        State {
            transform: self.to_surface,
            paint: self.paint,
        }
    }

    #[cfg(test)]
    pub fn notes(&self) -> usize {
        let dirty: usize = self.dirty.iter().map(Vec::len).sum();
        dirty + self.moved.len() + self.stale.len() + self.inner.len() + self.copies.len()
    }

    /// The list for nodes at a depth whose state has to be computed again.
    fn dirty_at(&mut self, depth: u32) -> &mut Vec<NodeId> {
        let depth = depth as usize;
        if self.dirty.len() <= depth {
            self.dirty.resize_with(depth + 1, Vec::new);
        }
        self.is_dirty = true;
        &mut self.dirty[depth]
    }
}

/// What the children of a node start from.
#[derive(Clone, Copy)]
struct Around {
    state: State,
    shown: bool,
    space: u32,
    depth: u32,
}

/// The spaces of a scene. Numbers are used again.
#[derive(Default)]
pub(super) struct Spaces {
    entries: Vec<Option<Space>>,
    free: Vec<u32>,
}

impl Spaces {
    /// New instructions will contain the state anyway.
    #[inline]
    fn note_move(&mut self, id: NodeId, node: &mut Node) -> Option<()> {
        if !node.has(Flags::MOVED) {
            let space = self.get_mut(node.space)?;
            if !space.outdated || node.has(Flags::COPIED) {
                node.flags.insert(Flags::MOVED);
                space.moved.push(id);
            }
        }
        Some(())
    }

    fn insert(&mut self, space: Space) -> u32 {
        if let Some(index) = self.free.pop() {
            self.entries[index as usize] = Some(space);
            return index;
        }
        self.entries.push(Some(space));
        self.entries.len() as u32 - 1
    }

    fn remove(&mut self, index: u32) -> Option<Space> {
        let space = self.entries.get_mut(index as usize)?.take();
        if space.is_some() {
            self.free.push(index);
        }
        space
    }

    pub fn get(&self, index: u32) -> Option<&Space> {
        self.entries.get(index as usize)?.as_ref()
    }

    pub fn get_mut(&mut self, index: u32) -> Option<&mut Space> {
        self.entries.get_mut(index as usize)?.as_mut()
    }

    /// All numbers that were ever used are below this one.
    pub const fn len(&self) -> u32 {
        self.entries.len() as u32
    }

    pub fn iter_mut(&mut self) -> impl Iterator<Item = &mut Space> {
        self.entries.iter_mut().flatten()
    }
}

/// Life of spaces.
impl Scene {
    /// Gives a node a space for its content.
    fn create_space(&mut self, owner: NodeId, group: Option<RenderGroupId>) {
        let space = self.spaces.insert(Space::new(owner, group));
        if let Some(node) = self.nodes.get_mut(owner) {
            node.flags.insert(Flags::OWNER);
            node.flags
                .remove(Flags::DIRTY | Flags::MOVED | Flags::QUEUED);
            node.space = space;
            node.depth = 0;
            node.state = State::START;
        }
        self.tree_revision += 1;
        self.work = true;
    }

    /// Forgets a space together with its render group.
    pub(super) fn free_space(&mut self, index: u32) {
        let Some(space) = self.spaces.remove(index) else {
            return;
        };
        self.forget_copies(index, &space.copies);
        for id in space.moved.iter().chain(&space.stale) {
            if let Some(node) = self.nodes.get_mut(*id).filter(|node| node.space == index) {
                node.flags.remove(Flags::MOVED | Flags::QUEUED);
            }
        }
        if let Some(group) = space.group {
            self.groups.remove(group);
        }
        self.tree_revision += 1;
        self.work = true;
    }

    /// Gives the top of a tree a space, so that the tree can be drawn as a mask.
    pub(super) fn create_loose_space(&mut self, node: NodeId) {
        let is_loose = |scene: &Self| {
            let node = scene.nodes.get(node)?;
            Some(node.parent.is_none() && node.has(Flags::IS_MASK) && !node.has(Flags::OWNER))
        };
        if is_loose(self) == Some(true) {
            self.create_space(node, None);
        }
    }

    /// Removes the space of a tree that is no mask any more, or is a part of another tree now.
    pub(super) fn drop_loose_space(&mut self, node: NodeId) {
        let Some(entry) = self.nodes.get_mut(node) else {
            return;
        };
        let space = entry.space;
        let is_loose = entry.has(Flags::OWNER)
            && self
                .spaces
                .get(space)
                .is_some_and(|space| space.group.is_none());
        if is_loose {
            entry.flags.remove(Flags::OWNER);
            self.free_space(space);
        }
    }

    /// Gives a node its own instructions, or merges them with those of the parent. As in PixiJS, a
    /// [`RenderLayer`](super::RenderLayer) is drawn as if it had none, so this does nothing for it.
    pub fn set_render_group(&mut self, node: NodeId, enabled: bool) -> Result<(), SceneError> {
        if self.node(node)?.is_layer() {
            return Ok(());
        }
        self.change_render_group(node, enabled)
    }

    pub(super) fn change_render_group(
        &mut self,
        node: NodeId,
        enabled: bool,
    ) -> Result<(), SceneError> {
        let current = self.node(node)?;
        if self.group_id(current).is_some() == enabled {
            return Ok(());
        }
        if enabled {
            self.reserve_nesting(node)?;
        } else {
            self.heights_exact = false;
        }
        let current = self.node(node)?;
        if current.has(Flags::OWNER) {
            let space = current.space;
            self.node_mut(node)?.flags.remove(Flags::OWNER);
            self.free_space(space);
        }
        if enabled {
            let group = self.groups.insert(RenderGroup::default());
            self.create_space(node, Some(group));
        } else {
            // What is below it belongs to another space now.
            self.node_mut(node)?.flags.insert(Flags::NEW);
            self.create_loose_space(node);
        }
        if let Some(parent) = self.node(node)?.parent {
            let around = self.node(parent)?;
            if around.has(Flags::ENTERED) {
                let (space, depth) = (around.space, around.depth + 1);
                self.enter(node, space, depth);
            }
        }
        self.appearance_changed(node);
        Ok(())
    }

    pub fn render_group(&self, node: NodeId) -> Option<RenderGroupId> {
        self.group_id(self.nodes.get(node)?)
    }

    pub(super) fn group_id(&self, node: &Node) -> Option<RenderGroupId> {
        if !node.has(Flags::OWNER) {
            return None;
        }
        self.spaces.get(node.space)?.group
    }
}

/// States of nodes.
impl Scene {
    /// Lets the next frame compute the state of a node that was put below another one. It is marked as new already.
    pub(super) fn enter(&mut self, node: NodeId, space: u32, depth: u32) {
        self.work = true;
        if let Some(entry) = self.nodes.get_mut(node)
            && !entry.has(Flags::OWNER)
        {
            entry.flags.insert(Flags::DIRTY);
            entry.change_space(space);
            entry.depth = depth;
            self.mark(node, space, depth);
        }
    }

    /// The node is dirty.
    fn mark(&mut self, node: NodeId, index: u32, depth: u32) {
        let Some(space) = self.spaces.get_mut(index) else {
            return;
        };
        let list = space.dirty_at(depth);
        if list.len() == list.capacity() {
            // A hidden space does not look at its list, however many nodes come and go. The flag is taken away in
            // the meantime to find those that are there twice.
            list.retain(|id| match self.nodes.get_mut(*id) {
                Some(node) if node.space == index && node.depth == depth => {
                    let was_dirty = node.has(Flags::DIRTY);
                    node.flags.remove(Flags::DIRTY);
                    was_dirty
                }
                _ => false,
            });
            for id in &*list {
                if let Some(node) = self.nodes.get_mut(*id) {
                    node.flags.insert(Flags::DIRTY);
                }
            }
            // Often enough for the memory, seldom enough for the time.
            list.reserve(list.len().max(16));
        }
        list.push(node);
    }

    /// Transform, alpha, tint, blend mode or visibility of the node changed.
    pub(super) fn state_changed(&mut self, node: NodeId) {
        self.work = true;
        let Some(entry) = self.nodes.get_mut(node) else {
            return;
        };
        if entry.has(Flags::ENTERED) && !entry.flags.intersects(Flags::DIRTY | Flags::OWNER) {
            entry.flags.insert(Flags::DIRTY);
            let (space, depth) = (entry.space, entry.depth);
            self.mark(node, space, depth);
        }
    }

    /// Computes the states of everything that changed in a space.
    fn settle(&mut self, index: u32) {
        let Some(space) = self.spaces.get_mut(index) else {
            return;
        };
        let owner = space.owner;
        if let Some(node) = self.nodes.get_mut(owner) {
            node.flags.remove(Flags::NEW);
        }
        if std::mem::take(&mut space.fresh) {
            let is_loose = space.group.is_none();
            if space.inlined {
                // Changes were not passed on in the meantime.
                self.appearance_of_portal_changed(owner);
            }
            if !is_loose && let Some(node) = self.nodes.get_mut(owner) {
                node.flags.insert(Flags::ENTERED | Flags::SHOWN);
                if node.has(Flags::VIEW) {
                    self.queue_view(owner);
                }
            }
            if is_loose {
                self.refresh_loose(index, owner, true);
            } else {
                self.refresh_below(owner, true);
            }
        } else if space.group.is_none() {
            self.refresh_loose(index, owner, false);
        }

        let Some(space) = self.spaces.get_mut(index) else {
            return;
        };
        if !std::mem::take(&mut space.is_dirty) {
            return;
        }
        let mut dirty = std::mem::take(&mut space.dirty);
        for (depth, nodes) in dirty.iter_mut().enumerate() {
            for id in nodes.drain(..) {
                self.refresh_dirty(id, index, depth as u32);
            }
        }
        if let Some(space) = self.spaces.get_mut(index) {
            space.dirty = dirty;
        }
    }

    /// A shown leaf whose only change is its scale is already waiting to write its quad.
    /// Its paint, place and visibility stay. If an ancestor changes too, `settle` will
    /// propagate that change through the whole subtree as usual.
    #[inline]
    pub(super) fn refresh_fitted_leaf(&mut self, id: NodeId, parent: NodeId) {
        let Some(parent) = self.nodes.get(parent) else {
            return;
        };
        let space = parent.space;
        let transform = parent.state.transform;
        let shown = parent.has(Flags::SHOWN);
        if parent.has(Flags::ENTERED)
            && let Some(node) = self.nodes.get_mut(id)
            && node.space == space
        {
            if shown {
                node.state.transform = super::node::product(&transform, &node.placed_transform());
                _ = self.spaces.note_move(id, node);
            } else {
                node.flags.remove(Flags::SHOWN);
                self.reach_changed = true;
            }
        }
    }

    pub(super) fn refresh_dirty(&mut self, id: NodeId, space: u32, depth: u32) {
        let Some(node) = self.nodes.get_mut(id) else {
            return;
        };
        if !node.has(Flags::DIRTY) || node.space != space || node.depth != depth {
            return;
        }
        node.flags.remove(Flags::DIRTY);
        let has_children = !node.children.is_empty();
        let Some(parent) = node.parent.and_then(|parent| self.nodes.get(parent)) else {
            return;
        };
        // Whatever is around it will come here itself.
        if !parent.has(Flags::ENTERED) || parent.space != space {
            return;
        }
        let around = Around {
            state: self.inner_state(parent, parent.state),
            shown: parent.has(Flags::SHOWN),
            space,
            depth,
        };
        if let Some(force) = self.refresh(id, &around, false)
            && has_children
        {
            self.refresh_below(id, force);
        }
    }

    /// The top of a tree without a parent has its own state inside of its space.
    fn refresh_loose(&mut self, space: u32, owner: NodeId, force: bool) {
        let around = Around {
            state: State::START,
            shown: true,
            space,
            depth: 0,
        };
        let Some(node) = self.nodes.get_mut(owner) else {
            return;
        };
        node.flags.remove(Flags::OWNER);
        let changed = self.refresh(owner, &around, force);
        if let Some(node) = self.nodes.get_mut(owner) {
            node.flags.insert(Flags::OWNER);
        }
        if let Some(force) = changed {
            self.refresh_below(owner, force);
        }
    }

    /// Computes the states of everything below a node within its space, parents first and in the order of the tree.
    fn refresh_below(&mut self, node: NodeId, force: bool) {
        struct Level {
            node: NodeId,
            children: Vec<NodeId>,
            next: usize,
            around: Around,
            force: bool,
        }
        let mut levels: Vec<Level> = Vec::new();
        let mut entering = Some((node, force));
        loop {
            if let Some((id, force)) = entering.take()
                && let Some(node) = self.nodes.get(id)
                && !node.children.is_empty()
                && let state = self.inner_state(node, node.state)
                && let Some(node) = self.nodes.get_mut(id)
            {
                node.children.close_gaps();
                levels.push(Level {
                    node: id,
                    // Nobody looks at them in the meantime.
                    children: std::mem::take(node.children.list()),
                    next: 0,
                    around: Around {
                        state,
                        shown: node.has(Flags::SHOWN),
                        space: node.space,
                        depth: node.depth + 1,
                    },
                    force,
                });
            }
            let Some(level) = levels.last_mut() else {
                return;
            };
            while let Some(&child) = level.children.get(level.next) {
                level.next += 1;
                if let Some(force) = self.refresh(child, &level.around, level.force) {
                    entering = Some((child, force));
                    break;
                }
            }
            if entering.is_none()
                && let Some(level) = levels.pop()
                && let Some(node) = self.nodes.get_mut(level.node)
            {
                *node.children.list() = level.children;
            }
        }
    }

    /// What the children of a node with a state start from. As in PixiJS, those of a render group do not inherit its
    /// blend mode.
    pub(super) fn inner_state(&self, node: &Node, mut state: State) -> State {
        if node.has(Flags::OWNER) && self.group_id(node).is_some() {
            state.paint.blend = BlendMode::Normal;
        }
        state
    }

    /// Computes the state of a node. Returns whether to go on below it, and if so, whether everything there has to be
    /// computed even if this state is the old one.
    fn refresh(&mut self, id: NodeId, around: &Around, force: bool) -> Option<bool> {
        let node = self.nodes.get_mut(id)?;
        if node.has(Flags::OWNER) {
            // Its own space looks at it in every frame.
            return None;
        }
        let force = force || node.has(Flags::NEW);
        // Changes were not passed on in the meantime.
        let is_back = !node.has(Flags::ENTERED);
        node.flags.remove(Flags::DIRTY | Flags::NEW);
        node.flags.insert(Flags::ENTERED);
        let is_elsewhere = (is_back || node.space != around.space)
            && node.flags.intersects(Flags::IS_MASK | Flags::LAYERED);
        node.change_space(around.space);
        node.depth = around.depth;
        if is_elsewhere {
            // Those who draw it need its state in relation to another space.
            self.appearance_of_portal_changed(id);
        }
        let node = self.nodes.get_mut(id)?;

        let was_shown = node.has(Flags::SHOWN);
        let shown = around.shown && node.shows_content();
        if !shown {
            if was_shown {
                node.flags.remove(Flags::SHOWN);
                self.reach_changed = true;
            }
            // What came from elsewhere may still believe that it is shown.
            return (was_shown || force).then_some(force);
        }
        let state = around.state.inherited(&node.placed_state());
        if was_shown && !force && state == node.state {
            return None;
        }
        node.state = state;
        if !was_shown {
            node.flags.insert(Flags::SHOWN);
            self.reach_changed = true;
        }
        self.spaces.note_move(id, node)?;
        // A question about a sprite prepares and validates it, but those who draw it elsewhere have not seen it yet.
        const UP_TO_DATE: Flags = Flags::PREPARED
            .union(Flags::VALIDATED)
            .union(Flags::WRITTEN);
        if node.has(Flags::VIEW) && !node.has(UP_TO_DATE) {
            self.queue_view(id);
        }
        Some(force)
    }

    /// Lets the view of a shown node run in the next frame that contains it.
    pub(super) fn queue_view(&mut self, id: NodeId) {
        let Some(node) = self.nodes.get_mut(id) else {
            return;
        };
        if node.has(Flags::SHOWN)
            && !node.has(Flags::QUEUED)
            && let Some(space) = self.spaces.get_mut(node.space)
        {
            node.flags.insert(Flags::QUEUED);
            space.stale.push(id);
        }
    }
}

/// Spaces in a frame.
impl Scene {
    /// Finds out how the spaces are nested below the root.
    fn find_spaces(&mut self, root: NodeId) {
        if self.spaces_of == Some((root, self.tree_revision)) {
            return;
        }
        self.spaces_of = Some((root, self.tree_revision));
        for space in self.spaces.iter_mut() {
            space.parent = None;
            space.inner.clear();
            space.active = false;
        }
        self.below_root.clear();
        let Some(first) = self.nodes.get(root).map(|node| node.space) else {
            return;
        };
        for index in 0..self.spaces.len() {
            let Some(owner) = self.spaces.get(index).map(|space| space.owner) else {
                continue;
            };
            let mut around = None;
            let mut next = self.nodes.get(owner).and_then(|node| node.parent);
            while let Some(node) = next.and_then(|id| self.nodes.get(id)) {
                if node.has(Flags::OWNER) {
                    around = Some(node.space);
                    break;
                }
                next = node.parent;
            }
            if let Some(space) = self.spaces.get_mut(index) {
                space.parent = around.filter(|_| index != first);
                if std::mem::replace(&mut space.around, around) != around {
                    // Those who draw it need its state in relation to another space.
                    self.appearance_of_portal_changed(owner);
                }
            }
            if let Some(parent) = around.filter(|_| index != first)
                && let Some(parent) = self.spaces.get_mut(parent)
            {
                parent.inner.push(index);
            }
        }
        self.below_root.push(first);
        self.add_inner(0);
    }

    /// Adds everything nested in the spaces from a position on, parents first.
    fn add_inner(&mut self, mut position: usize) {
        while let Some(&index) = self.below_root.get(position) {
            position += 1;
            if let Some(space) = self.spaces.get(index) {
                self.below_root.extend(&space.inner);
            }
        }
    }

    /// Computes the states and contexts of all spaces that are shown below the root.
    pub(super) fn settle_all(&mut self, root: NodeId) {
        self.find_spaces(root);
        self.settle_list(0, root);
        if !self.reach_changed {
            return;
        }

        // Masks without a parent are shown with those who use them. They can be used within each other.
        self.reach_changed = false;
        self.reach_revision += 1;
        let count = self.count_below_root();
        for position in count..self.below_root.len() {
            if let Some(space) = self.spaces.get_mut(self.below_root[position]) {
                space.active = false;
            }
        }
        self.below_root.truncate(count);
        let mut waiting = Vec::new();
        let mut known = HashSet::new();
        for &user in &self.masked_nodes {
            if let Some(mask) = self.mask(user)
                && let Some(node) = self.nodes.get(mask.node)
                && node.parent.is_none()
                && node.has(Flags::OWNER)
                && Some(&node.space) != self.below_root.first()
                && known.insert(node.space)
            {
                waiting.push(node.space);
            }
        }
        loop {
            let count = waiting.len();
            waiting.retain(|&index| {
                let users = self
                    .spaces
                    .get(index)
                    .and_then(|space| self.nodes.get(space.owner))
                    .map_or(&[][..], |node| node.masked());
                if !users.iter().any(|user| self.is_drawn(*user)) {
                    return true;
                }
                let start = self.below_root.len();
                self.below_root.push(index);
                self.add_inner(start);
                self.settle_list(start, root);
                false
            });
            if waiting.len() == count {
                break;
            }
        }
        // What was found on the way has been taken into account.
        self.reach_changed = false;
    }

    /// How many of the spaces are not there because of masks.
    fn count_below_root(&self) -> usize {
        let is_loose = |index: &u32| {
            let space = self.spaces.get(*index);
            space.is_none_or(|space| space.parent.is_none())
        };
        let others = self.below_root.iter().skip(1);
        1 + others.take_while(|index| !is_loose(index)).count()
    }

    fn settle_list(&mut self, start: usize, root: NodeId) {
        for position in start..self.below_root.len() {
            let index = self.below_root[position];
            let is_active = self.enter_context(index, root);
            if let Some(space) = self.spaces.get_mut(index)
                && std::mem::replace(&mut space.active, is_active) != is_active
            {
                self.reach_changed = true;
            }
            if is_active {
                self.settle(index);
            }
        }
    }

    /// Whether a node takes part in the current frame.
    pub(super) fn is_drawn(&self, node: NodeId) -> bool {
        let mut next = self.nodes.get(node);
        while let Some(node) = next {
            if node.has(Flags::OWNER)
                && self
                    .spaces
                    .get(node.space)
                    .is_some_and(|s| s.group.is_some())
            {
                return self
                    .spaces
                    .get(node.space)
                    .is_some_and(|space| space.active);
            }
            if !node.has(Flags::ENTERED | Flags::SHOWN) {
                return false;
            }
            if node.has(Flags::OWNER) {
                return self
                    .spaces
                    .get(node.space)
                    .is_some_and(|space| space.active);
            }
            next = node.parent.and_then(|parent| self.nodes.get(parent));
        }
        false
    }

    /// Computes what a space inherits. Returns whether it is shown.
    fn enter_context(&mut self, index: u32, root: NodeId) -> bool {
        let Some(space) = self.spaces.get(index) else {
            return false;
        };
        let Some(owner) = self.nodes.get(space.owner) else {
            return false;
        };
        let is_cached = space
            .group
            .and_then(|group| self.groups.get(group))
            .is_some_and(|group| group.cache.is_some());
        let around = space.parent.and_then(|parent| self.spaces.get(parent));
        let parent = owner.parent.and_then(|parent| self.nodes.get(parent));

        let shown;
        let mut outer;
        let mut content = State::START;
        let mut surface = index;
        let mut own_transform = owner.local;
        match around.zip(parent) {
            Some((around, parent)) if space.owner != root => {
                shown = around.active
                    && parent.has(Flags::ENTERED | Flags::SHOWN)
                    && owner.is_displayed();
                outer = self
                    .inner_state(parent, parent.state)
                    .inherited(&owner.placed_state());
                content = around.content_state().with(&outer);
                surface = around.surface;
                own_transform = content.transform;
            }
            _ => {
                shown = if space.owner == root {
                    // The view around it has no say.
                    owner.has(Flags::VISIBLE)
                } else {
                    owner.shows_content()
                };
                outer = State {
                    transform: owner.local,
                    paint: content.paint.inherited(&owner.paint),
                };
                if space.owner == root {
                    // As in PixiJS, there is nothing that it could be blended with.
                    outer.paint.blend = BlendMode::Normal;
                }
                if space.group.is_some() {
                    content.paint = content.paint.with(&outer.paint);
                }
            }
        }
        if !shown {
            if around.is_none()
                && let Some(space) = self.spaces.get_mut(index)
            {
                // It can still be a mask, see `Hidden`.
                space.outer = outer;
            }
            return false;
        }

        if let Some(group) = space.group.and_then(|group| self.groups.get_mut(group)) {
            group.transform = own_transform;
            group.tint = content.paint.tint;
            group.alpha = content.paint.alpha;
            group.blend = content.paint.blend;
        }
        if is_cached {
            // Its texture is drawn with transform, tint, alpha and blend mode as a whole.
            content = State::START;
            surface = index;
        }
        let mut is_outdated = false;
        let (has_group, owner) = (space.group.is_some(), space.owner);
        if let Some(owner) = self.nodes.get_mut(owner)
            && has_group
            && std::mem::replace(&mut owner.state.paint.blend, outer.paint.blend)
                != outer.paint.blend
            && owner.flags.intersects(Flags::VIEW | Flags::EFFECTS)
        {
            // Another blend mode needs new instructions.
            is_outdated = true;
        }
        if let Some(space) = self.spaces.get_mut(index) {
            space.outdated |= is_outdated;
            space.outer = outer;
            space.is_cached = is_cached;
            space.paint = content.paint;
            space.surface = surface;
            space.to_surface = content.transform;
        }
        true
    }
}

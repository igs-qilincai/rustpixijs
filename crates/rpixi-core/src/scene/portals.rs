//! What is drawn at another place than its own: masks and the nodes in layers.

use std::collections::HashMap;

use super::Scene;
use super::emit::{Relation, Step};
use super::masks::copied_state;
use super::node::{Flags, Paint, State, multiply, product};
use crate::interface::{BlendMode, NodeId};
use crate::math::Matrix;

/// Where a render group or its content is drawn. It has only one transform.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) enum Drawn {
    #[default]
    Nowhere,
    /// In the target of the space `surface`. If it is in a tree without a parent, that tree is there for a mask, and
    /// `around` is the space whose coordinates the tree is in.
    Once { surface: u32, around: Option<u32> },
    /// In different places, so its content has to be written into each of them.
    Often,
}

/// Where render groups are drawn in the current frame.
#[derive(Default)]
struct Places {
    /// Each group itself, and what is in it.
    known: HashMap<u32, (Drawn, Drawn)>,
    /// Masks and nodes in layers, together with everything below them.
    portals: HashMap<NodeId, Drawn>,
    /// Everything comes after those it is drawn in.
    order: Vec<u32>,
}

/// What decides where a node is drawn.
#[derive(Clone, Copy)]
enum Anchor {
    /// The space around it.
    Space(u32),
    /// The users of the mask or the layer of the node that it belongs to.
    Portal(NodeId),
}

impl Drawn {
    fn and(self, other: Self) -> Self {
        match (self, other) {
            (Self::Nowhere, other) => other,
            (this, Self::Nowhere) => this,
            (this, other) if this == other => this,
            _ => Self::Often,
        }
    }
}

impl Scene {
    /// Notices masks and nodes in layers that appeared or disappeared together with the nodes around them. Adds sprites
    /// that have to be written again to `views`.
    pub(super) fn find_portals(&mut self, views: &mut Vec<NodeId>) {
        let is_known = self.portals_seen == self.reach_revision;
        self.portals_seen = self.reach_revision;
        self.find_masks(!is_known, views);
        if is_known {
            return;
        }
        for position in 0..self.layered_nodes.len() {
            let id = self.layered_nodes[position];
            let shown = self.is_drawn(id);
            if let Some(node) = self.nodes.get_mut(id)
                && let Some(layered) = node
                    .extras
                    .as_mut()
                    .and_then(|extras| extras.layer.as_mut())
                && std::mem::replace(&mut layered.shown, shown) != shown
            {
                let layer = layered.layer;
                self.restructure(layer);
            }
        }
    }

    /// Finds the places of render groups that are drawn as a part of a mask or a layer.
    pub(super) fn place_groups(&mut self) {
        if self.masked_nodes.is_empty() && self.layered_nodes.is_empty() && !self.has_inlined {
            return;
        }
        // The root has its own instructions, however it was drawn in frames with other roots.
        if let Some(&index) = self.below_root.first()
            && let Some(space) = self.spaces.get_mut(index)
            && std::mem::take(&mut space.inlined)
        {
            // Those who have its content in their instructions do not notice it otherwise.
            let owner = space.owner;
            self.appearance_changed(owner);
        }
        let mut places = Places::default();
        for position in 0..self.below_root.len() {
            let index = self.below_root[position];
            if self.spaces.get(index).is_some_and(|space| space.active) && self.has_group(index) {
                self.find_place(index, &mut places);
            }
        }
        for index in places.order {
            let Some(&(drawn, content)) = places.known.get(&index) else {
                continue;
            };
            if let Some(space) = self.spaces.get_mut(index) {
                space.content = content;
            }
            if self.below_root.first() == Some(&index) {
                continue;
            }
            let Some(space) = self.spaces.get(index).filter(|space| space.active) else {
                continue;
            };
            let Some(group) = space.group else {
                continue;
            };
            let owner = space.owner;
            let inlined = drawn == Drawn::Often;
            let State { transform, paint } = self.group_state(index, drawn);
            if let Some(group) = self.groups.get_mut(group) {
                group.transform = transform;
                (group.tint, group.alpha) = (paint.tint, paint.alpha);
            }
            if let Some(space) = self.spaces.get_mut(index) {
                if !space.is_cached {
                    space.to_surface = transform;
                    (space.paint.tint, space.paint.alpha) = (paint.tint, paint.alpha);
                }
                space.outdated |= inlined;
                if std::mem::replace(&mut space.inlined, inlined) != inlined {
                    self.appearance_changed(owner);
                }
            }
        }
        // Those that take no part in this frame count, too.
        self.has_inlined = self.spaces.iter_mut().any(|space| space.inlined);
    }

    /// Finds out where a space and its content are drawn.
    fn find_place(&self, index: u32, places: &mut Places) -> (Drawn, Drawn) {
        if let Some(place) = places.known.get(&index) {
            return *place;
        }
        let itself = |around| Drawn::Once {
            surface: index,
            around,
        };
        let place = if self.below_root.first() == Some(&index) {
            (Drawn::Nowhere, itself(None))
        } else {
            // A group is often drawn together with the one around it.
            if let Some(parent) = self.spaces.get(index).and_then(|space| space.parent) {
                self.find_place(parent, places);
            }
            let drawn = self.drawn(index, places);
            let is_cached = self.spaces.get(index).is_some_and(|space| space.is_cached);
            match drawn {
                Drawn::Once { around, .. } if is_cached => (drawn, itself(around)),
                _ => (drawn, drawn),
            }
        };
        places.known.insert(index, place);
        places.order.push(index);
        place
    }

    fn drawn(&self, index: u32, places: &mut Places) -> Drawn {
        let owner = self.spaces.get(index).map(|space| space.owner);
        match owner.and_then(|owner| self.anchor(owner, true)) {
            Some(Anchor::Space(space)) => self.find_place(space, places).1,
            Some(Anchor::Portal(portal)) => self.portal_place(portal, places),
            None => Drawn::Nowhere,
        }
    }

    /// Looks for the closest node around a node that decides where it is drawn. That can be the node itself, but its own
    /// space only counts for what is in it, not for the owner.
    fn anchor(&self, node: NodeId, is_owner: bool) -> Option<Anchor> {
        let mut next = Some(node);
        let mut is_inside = !is_owner;
        while let Some(id) = next
            && let Some(node) = self.nodes.get(id)
        {
            if is_inside && node.has(Flags::OWNER) {
                return Some(Anchor::Space(node.space));
            }
            if node.flags.intersects(Flags::IS_MASK | Flags::LAYERED) {
                return Some(Anchor::Portal(id));
            }
            is_inside = true;
            next = node.parent;
        }
        None
    }

    /// Where a mask or a node in a layer is drawn.
    fn portal_place(&self, portal: NodeId, places: &mut Places) -> Drawn {
        if let Some(place) = places.portals.get(&portal) {
            return *place;
        }
        // Without recursion, because layers can be nested very deeply.
        let mut waiting = vec![portal];
        while let Some(&id) = waiting.last() {
            if places.portals.contains_key(&id) {
                waiting.pop();
                continue;
            }
            let count = waiting.len();
            let mut drawn = Drawn::Nowhere;
            if let Some(node) = self.nodes.get(id) {
                let top = self.chain(node.space).1;
                for user in node.masked().iter().copied().chain(node.layer()) {
                    let Some(entry) = self.nodes.get(user).filter(|_| self.is_drawn(user)) else {
                        continue;
                    };
                    let around = match self.anchor(user, false) {
                        Some(Anchor::Space(space)) => self.find_place(space, places).1,
                        Some(Anchor::Portal(other)) => match places.portals.get(&other) {
                            Some(place) => *place,
                            None => {
                                waiting.push(other);
                                continue;
                            }
                        },
                        None => Drawn::Nowhere,
                    };
                    drawn = drawn.and(self.drawn_for(entry.space, around, top, places));
                }
            }
            if waiting.len() == count {
                places.portals.insert(id, drawn);
            }
        }
        places.portals.get(&portal).copied().unwrap_or_default()
    }

    /// Where something in the tree of the space `top` is drawn if a node in the space `user` uses it, which is drawn at
    /// `content` itself.
    fn drawn_for(&self, user: u32, content: Drawn, top: u32, places: &mut Places) -> Drawn {
        let Drawn::Once { surface, around } = content else {
            return content;
        };
        // It is at its own place if its tree is around the user. Otherwise, the tree is where the user is.
        let (mut inner, mut next) = (user, around);
        while self.chain(inner).1 != top {
            let Some(outer) = next else {
                if !self.has_group(user) {
                    return content;
                }
                // Only a part of the tree of the user may be drawn here, and the rest somewhere else.
                return match self.find_place(user, places).1 {
                    Drawn::Once { around: other, .. } if other == around => Drawn::Once {
                        surface,
                        around: Some(user),
                    },
                    _ => Drawn::Often,
                };
            };
            inner = outer;
            next = match self.find_place(outer, places).1 {
                Drawn::Once { around, .. } => around,
                _ => None,
            };
        }
        Drawn::Once {
            surface,
            around: next,
        }
    }

    fn has_group(&self, index: u32) -> bool {
        let space = self.spaces.get(index);
        space.is_some_and(|space| space.group.is_some())
    }

    /// See [`RenderGroup::transform`](crate::interface::RenderGroup::transform). Everything it is drawn in is known.
    fn group_state(&self, index: u32, drawn: Drawn) -> State {
        let Some(space) = self.spaces.get(index) else {
            return State::default();
        };
        let parent = space.parent.and_then(|parent| self.spaces.get(parent));
        let Drawn::Once { surface, around } = drawn else {
            return parent.map_or(space.outer, |parent| {
                parent.content_state().with(&space.outer)
            });
        };
        if let Some(parent) =
            parent.filter(|parent| parent.group.is_some() && parent.content == drawn)
        {
            return parent.content_state().with(&space.outer);
        }
        let (transform, top) = self.chain(index);
        if let Some(around) = around.and_then(|around| self.spaces.get(around))
            && matches!(around.content, Drawn::Once { surface: other, .. } if other == surface)
        {
            let paint = self.paint_within(index, top, true);
            return around.content_state().with(&State { transform, paint });
        }
        let mut transform = transform;
        let mut next = around;
        while let Some(index) = next {
            transform.prepend(&self.chain(index).0);
            next = self.around(index);
        }
        let mut inverse = self.inverse_chain(surface);
        let mut next = self.around(surface);
        while let Some(index) = next {
            inverse.append(&self.inverse_chain(index));
            next = self.around(index);
        }
        State {
            transform: product(&inverse, &transform),
            paint: self.paint_within(index, surface, true),
        }
    }

    /// The space whose coordinates the tree of another space is in.
    fn around(&self, index: u32) -> Option<u32> {
        match self.spaces.get(index)?.content {
            Drawn::Once { around, .. } => around,
            _ => None,
        }
    }

    /// Tint and alpha of a space, including everything up to the closest cached space that also contains the space
    /// `other`. `as_a_whole` includes the space itself if it is cached.
    fn paint_within(&self, index: u32, other: u32, as_a_whole: bool) -> Paint {
        let mut paint = Paint::default();
        let mut next = Some(index);
        let mut start = as_a_whole;
        while let Some(index) = next
            && let Some(space) = self.spaces.get(index)
        {
            if space.is_cached && !start && self.is_around(index, other) {
                break;
            }
            start = false;
            // Without a group, the owner has its paint as its state.
            if space.group.is_some() {
                paint = space.outer.paint.with(&paint);
            }
            next = space.parent;
        }
        paint
    }

    /// Whether `outer` is `inner` or contains it.
    fn is_around(&self, outer: u32, inner: u32) -> bool {
        let parent = |index: &u32| self.spaces.get(*index)?.parent;
        std::iter::successors(Some(inner), parent).any(|index| index == outer)
    }

    /// The transform from a space to the outermost space around it, and that space.
    pub(super) fn chain(&self, index: u32) -> (Matrix, u32) {
        let mut transform = Matrix::IDENTITY;
        let mut top = index;
        let mut next = Some(index);
        while let Some(index) = next
            && let Some(space) = self.spaces.get(index)
        {
            // Without a group, the owner has its transform as its state.
            if space.group.is_some() {
                transform.prepend(&space.outer.transform);
            }
            top = index;
            next = space.parent;
        }
        (transform, top)
    }

    /// The state of a space relative to the outermost space around it.
    pub(super) fn space_state(&self, index: u32) -> State {
        let mut state = State::default();
        let mut next = Some(index);
        while let Some(index) = next
            && let Some(space) = self.spaces.get(index)
        {
            if space.group.is_some() {
                state = space.outer.with(&state);
            }
            next = space.parent;
        }
        state
    }

    pub(super) fn inverse_chain(&self, index: u32) -> Matrix {
        let (mut inverse, _) = self.chain(index);
        inverse.invert();
        let Matrix { a, b, c, d, tx, ty } = inverse;
        if [a, b, c, d, tx, ty].into_iter().all(f32::is_finite) {
            inverse
        } else {
            // Nothing in there can be seen.
            Matrix::new(0.0, 0.0, 0.0, 0.0, 0.0, 0.0)
        }
    }

    pub(super) fn relation_value(&self, relations: &[Relation], relation: &Relation) -> State {
        let base = relations.get(relation.base as usize);
        let mut value = base.map(|base| base.value).unwrap_or_default();
        let Some(to) = self.spaces.get(relation.to) else {
            return value;
        };
        match relation.step {
            Step::Start => {}
            Step::Inwards => value = value.with(&to.outer),
            Step::Across => value = self.across(relations, relation, value),
        }
        value
    }

    /// `value` is that of the user.
    fn across(&self, relations: &[Relation], relation: &Relation, value: State) -> State {
        let (transform, top) = self.chain(relation.to);
        // It is at its own place if its tree is around the user, first in the same instructions.
        let mut next = relations.get(relation.base as usize);
        let mut start = relation.from;
        while let Some(outer) = next {
            if self.chain(outer.to).1 == top {
                let transform = product(&self.inverse_chain(outer.to), &transform);
                let paint = self.paint_between(outer.to, relation.to);
                return outer.value.with(&State { transform, paint });
            }
            start = outer.to;
            next = match outer.step {
                Step::Start => None,
                _ => relations.get(outer.base as usize),
            };
        }
        // Then where the instructions are drawn.
        let mut inverse = self.inverse_chain(start);
        let mut next = self.around(start);
        while let Some(index) = next {
            inverse.append(&self.inverse_chain(index));
            if self.chain(index).1 == top {
                let paint = self.paint_within(relation.to, top, true);
                let around = self.spaces.get(index).zip(self.spaces.get(start));
                let paint = around.map_or(paint, |(around, start)| {
                    ratio(&around.paint.with(&paint), &start.paint)
                });
                let transform = product(&inverse, &transform);
                return State { transform, paint };
            }
            next = self.around(index);
        }
        // Otherwise, the tree is where its user is.
        let paint = self.paint_within(relation.to, top, true);
        value.with(&State { transform, paint })
    }

    /// What makes the paint of one space out of that of another one.
    fn paint_between(&self, from: u32, to: u32) -> Paint {
        let wanted = self.paint_within(to, from, false);
        let present = self.paint_within(from, from, false);
        ratio(&wanted, &present)
    }

    /// Brings everything up to date that is in the instructions of a space without being at its own place.
    pub(super) fn update_copies(&mut self, index: u32) {
        let Some(space) = self.spaces.get_mut(index) else {
            return;
        };
        let missed = space.last_run + 1 != self.run;
        if space.outdated || space.relations.len() <= 1 && space.copies.is_empty() {
            return;
        }
        let mut relations = std::mem::take(&mut space.relations);
        let mut changed = vec![missed];
        for position in 1..relations.len() {
            let value = self.relation_value(&relations, &relations[position]);
            changed.push(missed || value != relations[position].value);
            relations[position].value = value;
        }
        let is_changed = |relation: u32| changed.get(relation as usize).copied().unwrap_or(true);
        if changed.contains(&true)
            && let Some(space) = self.spaces.get_mut(index)
        {
            let copies = std::mem::take(&mut space.copies);
            let mut group = space.group.and_then(|group| self.groups.get_mut(group));
            for copied in copies.iter().filter(|copied| is_changed(copied.relation)) {
                if let Some(node) = self.nodes.get(copied.node)
                    && let Some(relation) = relations.get(copied.relation as usize)
                    && let Some(group) = &mut group
                {
                    let (state, round) = copied_state(
                        &self.hidden_masks,
                        (&relation.value, copied.relation),
                        (copied.node, node),
                        copied.is_texture_mask,
                    );
                    let set = &mut group.instructions;
                    if set
                        .nodes()
                        .get(copied.slot.index())
                        .map(|state| state.blend)
                        != Some(state.paint.blend)
                    {
                        space.outdated = true;
                        break;
                    }
                    if std::mem::replace(&mut space.changes_since, self.run) != self.run {
                        set.begin_frame();
                    }
                    let State { transform, paint } = state;
                    set.set_node(copied.slot, transform, paint.tint, paint.alpha, round);
                }
            }
            space.copies = copies;
        }
        if let Some(space) = self.spaces.get_mut(index) {
            space.relations = relations;
        }
    }

    /// Finds the spaces that have to be written again because of a new structure.
    pub(super) fn find_outdated(&mut self) {
        let mut seen = std::collections::HashSet::new();
        while let Some(id) = self.restructured.pop() {
            let Some(node) = self.nodes.get_mut(id) else {
                continue;
            };
            node.flags.remove(Flags::RESTRUCTURED);
            if !node.has(Flags::ENTERED) {
                continue;
            }
            if let Some(space) = self.spaces.get_mut(node.space) {
                space.outdated = true;
            }
            let mut next = Some(id);
            while let Some(id) = next
                && let Some(node) = self.nodes.get(id)
            {
                next = node.parent;
                if node.has(Flags::OWNER) {
                    // What changes inside of a render group does not concern those around it, unless its content is
                    // also there.
                    let space = self.spaces.get(node.space);
                    if space.is_some_and(|space| space.group.is_some() && !space.inlined) {
                        break;
                    }
                }
                if node.flags.intersects(Flags::IS_MASK | Flags::LAYERED) && seen.insert(id) {
                    self.appearance_of_portal_changed(id);
                }
            }
        }
    }

    /// The node is another one for those around it.
    pub(super) fn appearance_changed(&mut self, node: NodeId) {
        let Some(entry) = self.nodes.get(node) else {
            return;
        };
        let is_portal = entry.flags.intersects(Flags::IS_MASK | Flags::LAYERED);
        if let Some(parent) = entry.parent {
            self.restructure(parent);
        }
        if is_portal {
            self.appearance_of_portal_changed(node);
        }
    }

    pub(super) fn appearance_of_portal_changed(&mut self, node: NodeId) {
        let Some(entry) = self.nodes.get(node) else {
            return;
        };
        let users: Vec<_> = entry
            .masked()
            .iter()
            .copied()
            .chain(entry.layer())
            .collect();
        for user in users {
            self.restructure(user);
        }
    }

    /// The node draws other things, or its children in another order.
    pub(super) fn restructure(&mut self, node: NodeId) {
        self.work = true;
        if let Some(entry) = self.nodes.get_mut(node)
            && entry.has(Flags::ENTERED)
            && !entry.has(Flags::RESTRUCTURED)
        {
            entry.flags.insert(Flags::RESTRUCTURED);
            self.restructured.push(node);
        }
    }
}

/// What makes the paint `present` the paint `wanted`.
fn ratio(wanted: &Paint, present: &Paint) -> Paint {
    Paint {
        alpha: if present.alpha == 0.0 {
            wanted.alpha
        } else {
            wanted.alpha / present.alpha
        },
        tint: divide(wanted.tint, present.tint),
        blend: BlendMode::Normal,
    }
}

/// The tint that turns `present` into `wanted`.
fn divide(wanted: [u8; 3], present: [u8; 3]) -> [u8; 3] {
    if present == [255; 3] {
        return multiply(wanted, present);
    }
    std::array::from_fn(|i| match present[i] {
        0 => wanted[i],
        present => {
            let present = u16::from(present);
            ((u16::from(wanted[i]) * 255 + present / 2) / present).min(255) as u8
        }
    })
}

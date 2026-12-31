//! What is drawn at another place than its own: masks and the nodes in layers.

use std::collections::HashMap;

use super::Scene;
use super::emit::{Relation, Step, apply};
use super::node::{Flags, Paint, State, multiply, product};
use crate::interface::{BlendMode, NodeId};
use crate::math::Matrix;

/// Where a render group is drawn. It has only one transform.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Drawn {
    Nowhere,
    /// In the target of the space `surface`. Below a mask without a parent, `around` is the space whose
    /// coordinates that mask is in.
    Once {
        surface: u32,
        around: Option<u32>,
    },
    /// In different places, so its content has to be written into each of them.
    Often,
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
    /// Notices masks and nodes in layers that appeared or disappeared together with the nodes around them.
    pub(super) fn find_portals(&mut self) {
        if self.portals_seen == self.reach_revision {
            return;
        }
        self.portals_seen = self.reach_revision;
        for position in 0..self.masked_nodes.len() {
            let id = self.masked_nodes[position];
            let mask = self.mask(id);
            let shown = mask.is_some_and(|mask| self.is_drawn(mask.node));
            if let Some(extras) = self.nodes.get_mut(id).and_then(|node| node.extras.as_mut())
                && std::mem::replace(&mut extras.mask_shown, shown) != shown
            {
                self.restructure(id);
                self.bounds_changed(Some(id));
            }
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
            let owner = space.owner;
            self.appearance_changed(owner);
        }
        let mut known = HashMap::new();
        for position in 1..self.below_root.len() {
            let index = self.below_root[position];
            let Some(space) = self.spaces.get(index).filter(|space| space.active) else {
                continue;
            };
            let Some(group) = space.group else {
                continue;
            };
            let drawn = self.drawn(index, &mut known);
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

    fn drawn(&self, index: u32, known: &mut HashMap<u32, Drawn>) -> Drawn {
        let Some(space) = self.spaces.get(index) else {
            return Drawn::Nowhere;
        };
        let mut next = Some(space.owner);
        let mut is_owner = true;
        while let Some(id) = next
            && let Some(node) = self.nodes.get(id)
        {
            if node.flags.intersects(Flags::IS_MASK | Flags::LAYERED) {
                let users = node.masked().iter().copied().chain(node.layer());
                let is_loose = node.parent.is_none();
                return users.fold(Drawn::Nowhere, |drawn, user| {
                    if !self.is_drawn(user) {
                        return drawn;
                    }
                    let around = self.nodes.get(user).map_or(0, |user| user.space);
                    let content = self.content_drawn(around, known);
                    drawn.and(match content {
                        Drawn::Once { surface, .. } if is_loose && self.has_group(around) => {
                            Drawn::Once {
                                surface,
                                around: Some(around),
                            }
                        }
                        content => content,
                    })
                });
            }
            if node.has(Flags::OWNER) && !is_owner {
                return self.content_drawn(node.space, known);
            }
            is_owner = false;
            next = node.parent;
        }
        Drawn::Nowhere
    }

    /// Where the content of a space is drawn.
    fn content_drawn(&self, index: u32, known: &mut HashMap<u32, Drawn>) -> Drawn {
        if let Some(drawn) = known.get(&index) {
            return *drawn;
        }
        let itself = Drawn::Once {
            surface: index,
            around: None,
        };
        let drawn = if self.below_root.first() == Some(&index) {
            itself
        } else {
            match self.drawn(index, known) {
                Drawn::Once { .. }
                    if self.spaces.get(index).is_some_and(|space| space.is_cached) =>
                {
                    itself
                }
                drawn => drawn,
            }
        };
        known.insert(index, drawn);
        drawn
    }

    fn has_group(&self, index: u32) -> bool {
        let space = self.spaces.get(index);
        space.is_some_and(|space| space.group.is_some())
    }

    /// See [`RenderGroup::transform`](crate::interface::RenderGroup::transform).
    fn group_state(&self, index: u32, drawn: Drawn) -> State {
        let Some(space) = self.spaces.get(index) else {
            return State::default();
        };
        let around = space.parent.and_then(|parent| self.spaces.get(parent));
        match drawn {
            Drawn::Once {
                surface,
                around: None,
            } if around.is_some_and(|around| around.surface != surface) => State {
                transform: product(&self.inverse_chain(surface), &self.chain(index).0),
                paint: self.paint_within(index, surface, true),
            },
            Drawn::Once {
                around: Some(around),
                ..
            } => {
                let (transform, top) = self.chain(index);
                let inner = State {
                    transform,
                    paint: self.paint_within(index, top, true),
                };
                let around = self.spaces.get(around);
                around.map_or(inner, |around| around.content_state().with(&inner))
            }
            _ => around.map_or(space.outer, |around| {
                around.content_state().with(&space.outer)
            }),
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

    fn inverse_chain(&self, index: u32) -> Matrix {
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
            Step::Across => {
                let (transform, top) = self.chain(relation.to);
                let start = relations.first().map_or(relation.from, |start| start.to);
                if top == self.chain(relation.from).1 {
                    let between = product(&self.inverse_chain(relation.from), &transform);
                    value.transform.append(&between);
                    value.paint = value
                        .paint
                        .with(&self.paint_between(relation.from, relation.to));
                } else if top == self.chain(start).1 {
                    value.transform = product(&self.inverse_chain(start), &transform);
                    value.paint = self.paint_between(start, relation.to);
                } else {
                    // The tree has no parent, so it is where its user is.
                    value.transform.append(&transform);
                    let paint = self.paint_within(relation.to, top, true);
                    value.paint = value.paint.with(&paint);
                }
            }
        }
        value.paint.blend = to.paint.blend;
        value
    }

    /// What makes the paint of one space out of that of another one.
    fn paint_between(&self, from: u32, to: u32) -> Paint {
        let wanted = self.paint_within(to, from, false);
        let present = self.paint_within(from, from, false);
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
        let blend = space.paint.blend;
        let mut changed = Vec::new();
        for position in 0..relations.len() {
            let mut value = self.relation_value(&relations, &relations[position]);
            if position == 0 {
                value = relations[0].value;
                value.paint.blend = blend;
            }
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
                    let state = apply(&relation.value, copied.relation, &node.state);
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
                    let round = node.has(Flags::ROUND_PIXELS);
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

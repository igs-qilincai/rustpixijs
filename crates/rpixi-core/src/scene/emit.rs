use std::collections::{HashMap, HashSet};

use super::Scene;
use super::masks::{MaskUse, copied_state};
use super::node::{Flags, Node, State};
use crate::interface::{
    ChildEmitter, ContractError, EmitContext, FrameError, FrameReport, InstructionSet,
    InstructionWriter, Mask, MaskMethod, NodeId, NodeKind, NodeSlot, NodeState, SceneError,
    SectionKind,
};

/// How many nodes masks within masks may add to a space. Every level can multiply them, so that a scene
/// with few nodes could take forever.
const MAX_NESTED_COPIES: usize = 1 << 18;

/// A node in the instructions of a space at another place than its own: in a mask, in a layer of another space, or
/// in a render group that is drawn in several places.
#[derive(Clone, Copy)]
pub(super) struct Copied {
    pub node: NodeId,
    pub slot: NodeSlot,
    /// Position in [`Space::relations`](super::space::Space::relations).
    pub relation: u32,
    /// See [`Scene::is_texture_mask`].
    pub is_texture_mask: bool,
}

/// Where a copy of a node is.
pub(super) struct Place {
    pub space: u32,
    pub slot: NodeSlot,
    pub relation: u32,
    pub is_texture_mask: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Step {
    /// The space whose instructions these are.
    Start,
    /// From a space to one directly within it.
    Inwards,
    /// To any other space, for something that is drawn away from its own place.
    Across,
}

/// The positions of relations by step, base, from and to.
pub(super) type Relations = HashMap<(Step, u32, u32, u32), u32>;

/// How the states of a space have to be changed to be relative to another one.
#[derive(Clone, Copy)]
pub(super) struct Relation {
    pub step: Step,
    /// The relation from which the step starts.
    pub base: u32,
    pub from: u32,
    pub to: u32,
    pub value: State,
}

impl Scene {
    /// Writes the instructions of a space from scratch.
    pub(super) fn emit_space(&mut self, index: u32, report: &mut FrameReport) {
        let Some(space) = self.spaces.get_mut(index) else {
            return;
        };
        let owner = space.owner;
        let copies = std::mem::take(&mut space.copies);
        let Some(group_id) = space.group else {
            return;
        };
        self.forget_copies(index, &copies);
        let Some(group) = self.groups.get_mut(group_id) else {
            return;
        };
        let old = std::mem::take(&mut group.instructions);

        let mut emitter = Emitter::new(self, index);
        emitter.copies = copies;
        emitter.copies.clear();
        let instructions = emitter.write(old, owner, report);
        let Emitter {
            copies,
            relations,
            known,
            ..
        } = emitter;
        for copied in &copies {
            if let Some(node) = self.nodes.get_mut(copied.node) {
                node.flags.insert(Flags::COPIED);
            }
            self.copies.entry(copied.node).or_default().push(Place {
                space: index,
                slot: copied.slot,
                relation: copied.relation,
                is_texture_mask: copied.is_texture_mask,
            });
        }
        if let Some(group) = self.groups.get_mut(group_id) {
            group.instructions = instructions;
        }
        if let Some(space) = self.spaces.get_mut(index) {
            space.outdated = false;
            space.changes_since = self.run;
            space.copies = copies;
            space.relations = relations;
        }
        if let Some(group) = self.groups.get(group_id) {
            let sections = self.find_sections(index, &group.instructions, &known);
            if let Some(space) = self.spaces.get_mut(index) {
                space.sections = sections;
            }
        }
        report.rebuilt_groups.push(group_id);
    }

    pub(super) fn forget_copies(&mut self, space: u32, copies: &[Copied]) {
        for copied in copies {
            let Some(places) = self.copies.get_mut(&copied.node) else {
                continue;
            };
            places.retain(|place| place.space != space);
            if places.is_empty() {
                self.copies.remove(&copied.node);
                if let Some(node) = self.nodes.get_mut(copied.node) {
                    node.flags.remove(Flags::COPIED);
                }
            }
        }
    }

    /// The mask section of a node, if it has a mask that exists.
    pub(super) fn mask_method(&self, mask: &Mask) -> MaskMethod {
        let is_sprite = self
            .nodes
            .get(mask.node)
            .is_some_and(|node| matches!(node.kind, NodeKind::Sprite(_)));
        mask.method.unwrap_or(if is_sprite {
            MaskMethod::Alpha
        } else {
            MaskMethod::Stencil
        })
    }
}

/// Where the walk through the tree is.
#[derive(Clone, Copy)]
struct Position {
    relation: u32,
    /// The space of the nodes.
    space: u32,
    /// The layer that is being drawn.
    layer: Option<NodeId>,
    /// How many masks are around it.
    masks: u32,
    /// Whether the nodes can also be somewhere else in the same instructions.
    is_copy: bool,
}

enum Stage {
    /// The mask was written, the content follows.
    Content,
    Children,
    Layer,
}

/// A node that is being written.
struct Open {
    node: NodeId,
    position: Position,
    stage: Stage,
    /// The next child.
    next: usize,
    /// `None` for nodes that write nothing themselves.
    slot: Option<NodeSlot>,
    sections: u32,
    /// Children that the view has inserted.
    inserted: HashSet<NodeId>,
}

pub(super) struct Emitter<'a> {
    scene: &'a Scene,
    /// The states of nodes that are written although they are not shown, together with everything around them.
    /// Render groups are merged.
    pub states: Option<&'a HashMap<NodeId, State>>,
    copies: Vec<Copied>,
    relations: Vec<Relation>,
    known: Relations,
    /// Nodes that are being written, from the outside to the inside.
    open: Vec<Open>,
    /// The views that are being asked, with the children they have inserted.
    views: Vec<(Position, HashSet<NodeId>)>,
    nested_copies: usize,
    /// The first mask that was left out.
    refused: Option<NodeId>,
}

impl<'a> Emitter<'a> {
    pub fn new(scene: &'a Scene, space: u32) -> Self {
        let start = Relation {
            step: Step::Start,
            base: 0,
            from: space,
            to: space,
            value: State::START,
        };
        Self {
            scene,
            states: None,
            copies: Vec::new(),
            relations: vec![start],
            known: HashMap::new(),
            open: Vec::new(),
            views: Vec::new(),
            nested_copies: 0,
            refused: None,
        }
    }

    /// Reuses the memory of `old`.
    pub fn write(
        &mut self,
        old: InstructionSet,
        root: NodeId,
        report: &mut FrameReport,
    ) -> InstructionSet {
        let mut writer = InstructionWriter::new(old);
        if let Some(node) = self.scene.nodes.get(root) {
            let position = Position {
                relation: 0,
                space: node.space,
                layer: None,
                masks: 0,
                is_copy: false,
            };
            self.begin(&mut writer, root, node, position);
            self.finish(&mut writer, 0);
        }
        let (instructions, errors) = writer.finish();
        let errors = errors.into_iter().map(|(node, error)| FrameError {
            node: Some(node),
            kind: error.into(),
        });
        report.errors.extend(errors);
        report.errors.extend(self.refused.map(|mask| FrameError {
            node: Some(mask),
            kind: SceneError::TooDeep(mask).into(),
        }));
        instructions
    }

    /// Writes until only `count` nodes are open.
    fn finish(&mut self, writer: &mut InstructionWriter, count: usize) {
        while self.open.len() > count
            && let Some(open) = self.open.last_mut()
        {
            let scene = self.scene;
            let (id, position) = (open.node, open.position);
            let Some(node) = scene.nodes.get(id) else {
                self.open.pop();
                continue;
            };
            let children = match open.stage {
                Stage::Content => {
                    _ = writer.mask_ready();
                    open.stage = Stage::Children;
                    self.write_content(writer, id, node, position);
                    continue;
                }
                Stage::Children => node.children.entries(),
                Stage::Layer => match &node.kind {
                    NodeKind::RenderLayer(layer) => layer.children(),
                    _ => &[],
                },
            };
            let is_layer = matches!(open.stage, Stage::Layer);
            let first = open.next;
            // Goes on until one of them has something below it.
            let depth = self.open.len();
            let mut next = first;
            while let Some(&child) = children.get(next) {
                next += 1;
                if is_layer {
                    self.write_layered(writer, id, child, position);
                } else if let Some(node) = scene.nodes.get(child) {
                    node.index.set(next as u32 - 1);
                    let is_inserted = self.open.last().is_some_and(|open| {
                        !open.inserted.is_empty() && open.inserted.contains(&child)
                    });
                    if !is_inserted {
                        self.write_child(writer, child, node, position);
                    }
                }
                if self.open.len() > depth {
                    break;
                }
            }
            if self.open.len() > depth {
                self.open[depth - 1].next = next;
            } else if let Some(open) = self.open.pop()
                && open.slot.is_some()
            {
                for _ in 0..open.sections {
                    _ = writer.end_section();
                }
                writer.end_node();
            }
        }
    }

    /// Writes a node at its own place, or nothing if it is drawn elsewhere or not at all.
    fn write_child(
        &mut self,
        writer: &mut InstructionWriter,
        id: NodeId,
        node: &Node,
        mut position: Position,
    ) {
        if node
            .flags
            .intersects(Flags::IS_MASK | Flags::LAYERED | Flags::OWNER)
        {
            // Masks are only drawn for the nodes that use them.
            if node.has(Flags::IS_MASK) {
                return;
            }
            if node.has(Flags::LAYERED) {
                if node.layer() != position.layer {
                    return;
                }
                // As in PixiJS, it is drawn again if something above it is in the same layer.
                position.is_copy = true;
            }
            if node.has(Flags::OWNER) {
                self.write_group(writer, id, node, position);
                return;
            }
        }
        if node.has(Flags::ENTERED | Flags::SHOWN) || self.states.is_some() {
            self.begin(writer, id, node, position);
        }
    }

    /// Writes a node with a render group.
    fn write_group(
        &mut self,
        writer: &mut InstructionWriter,
        id: NodeId,
        node: &Node,
        position: Position,
    ) {
        if self.states.is_some() {
            self.begin(writer, id, node, position);
            return;
        }
        let Some(space) = self
            .scene
            .spaces
            .get(node.space)
            .filter(|space| space.active)
        else {
            return;
        };
        if !space.inlined {
            if let Some(group) = space.group {
                writer.group(group);
            }
            return;
        }
        let relation = self.relate(Step::Inwards, position, node.space);
        let position = Position {
            relation,
            space: node.space,
            // The instructions of a render group know nothing about the layers around it.
            layer: None,
            is_copy: true,
            ..position
        };
        self.begin(writer, id, node, position);
    }

    /// Writes a node that is attached to a layer.
    fn write_layered(
        &mut self,
        writer: &mut InstructionWriter,
        layer: NodeId,
        id: NodeId,
        position: Position,
    ) {
        let Some(node) = self.scene.nodes.get(id) else {
            return;
        };
        if node.has(Flags::IS_MASK) {
            return;
        }
        let position = Position {
            layer: Some(layer),
            ..position
        };
        self.write_elsewhere(writer, id, node, position);
    }

    fn write_mask(
        &mut self,
        writer: &mut InstructionWriter,
        user: &Node,
        mask: &Mask,
        position: Position,
    ) {
        let id = mask.node;
        let Some(node) = self.scene.nodes.get(id) else {
            return;
        };
        let is_texture = self.states.is_none() && self.scene.is_texture_mask(mask);
        // As in PixiJS, a mask that is attached to a layer is not drawn.
        if node.has(Flags::LAYERED) && !is_texture {
            return;
        }
        if position.masks > 0 && self.nested_copies > MAX_NESTED_COPIES {
            self.refused.get_or_insert(id);
            return;
        }
        let position = Position {
            layer: None,
            masks: position.masks + 1,
            is_copy: true,
            ..position
        };
        if is_texture {
            if self.scene.mask_use(user) != MaskUse::Nothing {
                self.write_texture_mask(writer, id, node, position);
            }
        } else {
            self.write_elsewhere(writer, id, node, position);
        }
    }

    fn write_texture_mask(
        &mut self,
        writer: &mut InstructionWriter,
        id: NodeId,
        node: &Node,
        position: Position,
    ) {
        let hidden = &self.scene.hidden_masks;
        let space = self.scene.texture_mask_space(id).unwrap_or(node.space);
        let mut relation = position.relation;
        if space != position.space {
            relation = self.relate(Step::Across, position, space);
        }
        let value = self.relations.get(relation as usize);
        let value = value.map(|relation| relation.value).unwrap_or_default();
        let (state, round) = copied_state(hidden, (&value, relation), (id, node), true);
        let slot = writer.begin_node(NodeState {
            node: id,
            transform: state.transform,
            tint: state.paint.tint,
            alpha: state.paint.alpha,
            blend: state.paint.blend,
            round_pixels: round,
        });
        self.copies.push(Copied {
            node: id,
            slot,
            relation,
            is_texture_mask: true,
        });
        self.nested_copies += usize::from(position.masks > 1);
        if let Some(view) = node.kind.view() {
            view.emit(&mut EmitContext::new(id, slot, writer, self));
        }
        writer.end_node();
    }

    /// Writes a node with the state it has at its own place, which may be in another space.
    fn write_elsewhere(
        &mut self,
        writer: &mut InstructionWriter,
        id: NodeId,
        node: &Node,
        mut position: Position,
    ) {
        if let Some(states) = self.states {
            if states.contains_key(&id) {
                self.begin(writer, id, node, position);
            }
            return;
        }
        if !self.scene.is_drawn(id) {
            return;
        }
        let parent = node.parent.and_then(|parent| self.scene.nodes.get(parent));
        let space = self.scene.portal_space(id).unwrap_or(node.space);
        if space != position.space {
            position.relation = self.relate(Step::Across, position, space);
            position.space = space;
            position.is_copy = true;
        }
        let has_group = |space: u32| {
            let space = self.scene.spaces.get(space);
            space.is_some_and(|space| space.group.is_some())
        };
        if !node.has(Flags::OWNER) || !has_group(node.space) {
            self.begin(writer, id, node, position);
        } else if parent.is_some() {
            self.write_group(writer, id, node, position);
        } else if let Some(space) = self.scene.spaces.get(space) {
            match space.group {
                Some(group) if !space.inlined => writer.group(group),
                _ => self.begin(writer, id, node, position),
            }
        }
    }

    /// Begins to write a node. If something has to follow, it stays open.
    fn begin(
        &mut self,
        writer: &mut InstructionWriter,
        id: NodeId,
        node: &Node,
        position: Position,
    ) {
        let open = Open {
            node: id,
            position,
            stage: Stage::Children,
            next: 0,
            slot: None,
            sections: 0,
            inserted: HashSet::new(),
        };
        if matches!(node.kind, NodeKind::RenderLayer(_)) {
            // As in PixiJS, its masks and filters do nothing.
            self.open.push(Open {
                stage: Stage::Layer,
                ..open
            });
            return;
        }
        if !node.flags.intersects(Flags::VIEW | Flags::EFFECTS) {
            if !node.children.is_empty() {
                self.open.push(open);
            }
            return;
        }

        let state = self.state(id, node, position);
        let slot = writer.begin_node(NodeState {
            node: id,
            transform: state.transform,
            tint: state.paint.tint,
            alpha: state.paint.alpha,
            blend: state.paint.blend,
            round_pixels: node.has(Flags::ROUND_PIXELS),
        });
        if self.states.is_some() {
            // These instructions do not belong to the scene.
        } else if position.is_copy {
            self.copies.push(Copied {
                node: id,
                slot,
                relation: position.relation,
                is_texture_mask: false,
            });
            self.nested_copies += usize::from(position.masks > 1);
        } else {
            node.slot.set(Some(slot));
        }

        // None of these sections can fail, because a node is open and they have no key.
        let mut sections = 0;
        let effects = node.effects().filter(|_| node.has(Flags::EFFECTS));
        if let Some(effects) = effects {
            if let Some(channels) = effects.color_mask {
                _ = writer.begin_section(SectionKind::ColorMask { channels });
                sections += 1;
            }
            let mask = effects.mask.as_ref();
            let is_used = |mask: &&Mask| {
                let is_ignored = self.scene.mask_use(node) == MaskUse::Ignored;
                self.scene.contains(mask.node) && (!is_ignored || self.states.is_some())
            };
            if let Some(mask) = mask.filter(is_used) {
                _ = writer.begin_section(SectionKind::Mask {
                    method: self.scene.mask_method(mask),
                    inverse: mask.inverse,
                    channel: mask.channel,
                });
                self.open.push(Open {
                    stage: Stage::Content,
                    slot: Some(slot),
                    sections: sections + 1,
                    ..open
                });
                self.write_mask(writer, node, mask, position);
                return;
            }
        } else if node.children.is_empty() {
            // The most frequent case by far.
            if let Some(view) = node.kind.view() {
                view.emit(&mut EmitContext::new(id, slot, writer, self));
            }
            writer.end_node();
            return;
        }
        self.open.push(Open {
            slot: Some(slot),
            sections,
            ..open
        });
        self.write_content(writer, id, node, position);
    }

    /// Writes the filters and the view of the node that was opened last. Its children follow.
    fn write_content(
        &mut self,
        writer: &mut InstructionWriter,
        id: NodeId,
        node: &Node,
        position: Position,
    ) {
        let mut sections = 0;
        if let Some(effects) = node.effects()
            && let Some(filters) = &effects.filters
            && effects.has_filters()
        {
            let filters = std::rc::Rc::clone(filters);
            _ = writer.begin_section(SectionKind::Filter { filters });
            sections = 1;
        }
        let slot = self.open.last().and_then(|open| open.slot);
        let mut inserted = HashSet::new();
        if let Some(view) = node.kind.view()
            && let Some(slot) = slot
        {
            self.views.push((position, inserted));
            // Whatever the view leaves open must not contain the children.
            writer.begin_scope(slot);
            view.emit(&mut EmitContext::new(id, slot, writer, self));
            writer.end_node();
            inserted = self.views.pop().unwrap_or((position, HashSet::new())).1;
        }
        if let Some(open) = self.open.last_mut() {
            open.sections += sections;
            open.inserted = inserted;
        }
    }

    fn state(&self, id: NodeId, node: &Node, position: Position) -> State {
        if let Some(states) = self.states {
            return states.get(&id).copied().unwrap_or_default();
        }
        let relation = self.relations.get(position.relation as usize);
        let value = relation.map(|relation| relation.value).unwrap_or_default();
        apply(&value, position.relation, &node.state)
    }

    /// The relation after another step.
    fn relate(&mut self, step: Step, position: Position, to: u32) -> u32 {
        let key = (step, position.relation, position.space, to);
        if let Some(&relation) = self.known.get(&key) {
            return relation;
        }
        let mut relation = Relation {
            step,
            base: position.relation,
            from: position.space,
            to,
            value: State::default(),
        };
        relation.value = self.scene.relation_value(&self.relations, &relation);
        self.relations.push(relation);
        let index = self.relations.len() as u32 - 1;
        self.known.insert(key, index);
        index
    }
}

/// The state of a node in the instructions of another space. The first relation is that of a space to itself.
pub(super) fn apply(relation: &State, index: u32, state: &State) -> State {
    if index == 0 {
        *state
    } else {
        relation.with(state)
    }
}

impl ChildEmitter for Emitter<'_> {
    fn emit_child(
        &mut self,
        writer: &mut InstructionWriter,
        parent: NodeId,
        child: NodeId,
    ) -> Result<(), ContractError> {
        let node = self.scene.nodes.get(child);
        let Some(node) = node.filter(|node| node.parent == Some(parent)) else {
            return Err(ContractError::NotAChild(child));
        };
        let Some((position, inserted)) = self.views.last_mut() else {
            return Err(ContractError::NotAChild(child));
        };
        if !inserted.insert(child) {
            return Err(ContractError::ChildTwice(child));
        }
        let position = *position;
        let count = self.open.len();
        self.write_child(writer, child, node, position);
        self.finish(writer, count);
        Ok(())
    }
}

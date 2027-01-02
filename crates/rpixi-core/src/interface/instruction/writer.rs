use std::collections::HashSet;

use super::set::{Element, Item, Keyed, NodeItems, Quad, Shape, StoredColor};
use super::{
    BlendMode, Custom, ElementColor, ElementDesc, ElementKey, GeometryRef, Instruction,
    InstructionSet, NodeId, NodeSlot, NodeState, Payload, PipeId, RenderGroupId, Section,
    SectionIndex, SectionKind,
};
use crate::bounds::Bounds;
use crate::interface::ContractError;
use crate::interface::geometry::Topology;

/// Up to this many keys of a node are compared one by one.
const LISTED_KEYS: usize = 16;

/// Part of the emission of a node. Children that are emitted in the middle get scopes of their own.
struct Scope {
    slot: NodeSlot,
    /// Sections that were open before cannot be ended in this scope.
    first_section: usize,
    key_count: usize,
    /// Only used for more than [`LISTED_KEYS`] keys.
    keys: HashSet<ElementKey>,
}

/// Writes an [`InstructionSet`] from start to end.
///
/// The scene uses it to rebuild a render group, and tests use it to build sets by hand. Views do not see it,
/// they get an [`EmitContext`](crate::interface::EmitContext).
pub struct InstructionWriter {
    set: InstructionSet,
    scopes: Vec<Scope>,
    open_sections: Vec<SectionIndex>,
    errors: Vec<(NodeId, ContractError)>,
}

impl InstructionWriter {
    /// Discards the content of `set` and reuses its memory.
    pub fn new(mut set: InstructionSet) -> Self {
        set.clear();
        Self {
            set,
            scopes: Vec::new(),
            open_sections: Vec::new(),
            errors: Vec::new(),
        }
    }

    /// Closes what is still open and returns the set, with everything that was reported.
    pub fn finish(mut self) -> (InstructionSet, Vec<(NodeId, ContractError)>) {
        while !self.scopes.is_empty() {
            self.end_node();
        }
        self.set.finish_structure();
        (self.set, self.errors)
    }

    /// Adds a node. Everything up to the matching [`InstructionWriter::end_node`] belongs to it, except
    /// for nodes that begin in between.
    pub fn begin_node(&mut self, state: NodeState) -> NodeSlot {
        let slot = NodeSlot(self.set.nodes.len() as u32);
        self.set.nodes.push(state);
        self.set.items.push(NodeItems::new(self.set.revision()));
        self.begin_scope(slot);
        slot
    }

    /// Ends the node that began last. Sections it left open are ended and reported.
    pub fn end_node(&mut self) {
        let Some(scope) = self.scopes.last() else {
            return;
        };
        let (first_section, slot) = (scope.first_section, scope.slot);
        while self.open_sections.len() > first_section {
            self.report(slot, ContractError::SectionLeftOpen);
            _ = self.end_section();
        }
        self.scopes.pop();
    }

    /// Protects the open sections from what is emitted until the next [`InstructionWriter::end_node`].
    pub(crate) fn begin_scope(&mut self, slot: NodeSlot) {
        self.scopes.push(Scope {
            slot,
            first_section: self.open_sections.len(),
            key_count: 0,
            keys: HashSet::new(),
        });
    }

    /// The node that is being emitted.
    pub fn current_slot(&self) -> Option<NodeSlot> {
        self.scopes.last().map(|scope| scope.slot)
    }

    /// Whether the current node has begun an isolated section and not ended it.
    pub fn is_isolated(&self) -> bool {
        let first = self.scopes.last().map_or(0, |scope| scope.first_section);
        self.open_sections[first..].iter().any(|section| {
            matches!(
                self.set.sections[section.index()].kind,
                SectionKind::Isolated { .. }
            )
        })
    }

    pub(crate) fn report(&mut self, slot: NodeSlot, error: ContractError) {
        if let Some(state) = self.set.nodes.get(slot.index()) {
            self.errors.push((state.node, error));
        }
    }

    pub fn element(&mut self, desc: &ElementDesc<'_>) -> Result<(), ContractError> {
        let slot = self.current_slot().ok_or(ContractError::NoOpenNode)?;
        self.check_key(desc.key)?;
        check_element(desc)?;
        let set = &mut self.set;
        let too_large = ContractError::TooLarge(desc.key);
        let index = position(&set.elements, 1).ok_or(too_large.clone())?;
        let first_extra = position(&set.extras, desc.extras.len()).ok_or(too_large.clone())?;
        let vertex_count = desc.geometry.vertex_count();
        let first_vertex = position(&set.positions, vertex_count).ok_or(too_large.clone())?;
        let index_count = desc.geometry.index_count();
        let first_index = position(&set.indices, index_count).ok_or(too_large.clone())?;
        let first_color = position(&set.colors, vertex_count).ok_or(too_large)?;

        let shape = match desc.geometry {
            GeometryRef::Quad { rect, uvs } => {
                set.quads.push(Quad { rect, uvs });
                Shape::Quad(set.quads.len() as u32 - 1)
            }
            GeometryRef::Mesh {
                positions,
                uvs,
                indices,
            } => {
                set.positions.extend_from_slice(positions);
                set.uvs.extend_from_slice(uvs);
                set.indices.extend_from_slice(indices);
                Shape::Mesh {
                    first_vertex,
                    vertex_count: vertex_count as u32,
                    first_index,
                    index_count: index_count as u32,
                }
            }
        };
        let color = match desc.color {
            ElementColor::Uniform(color) => StoredColor::Uniform(color),
            ElementColor::PerVertex(colors) => {
                set.colors.extend_from_slice(colors);
                StoredColor::PerVertex(first_color)
            }
        };
        set.extras.extend_from_slice(desc.extras);
        let blend = self.resolve_blend(slot, desc.blend);
        let set = &mut self.set;
        set.elements.push(Element {
            slot,
            key: desc.key,
            shape,
            texture: desc.texture,
            color,
            blend,
            blend_inherited: desc.blend == BlendMode::Inherit,
            material: desc.material,
            topology: desc.topology,
            first_extra,
            extra_length: desc.extras.len() as u32,
            listed: set.revision(),
        });
        set.items[slot.index()].element = index;
        match set.instructions.last_mut() {
            Some(Instruction::Elements(range)) => range.end += 1,
            _ => set
                .instructions
                .push(Instruction::Elements(index..index + 1)),
        }
        self.add_key(desc.key, Item::Element(index));
        Ok(())
    }

    pub fn custom(
        &mut self,
        key: ElementKey,
        pipe: PipeId,
        blend: BlendMode,
        payload: Payload,
    ) -> Result<(), ContractError> {
        let slot = self.current_slot().ok_or(ContractError::NoOpenNode)?;
        self.check_key(key)?;
        let index = position(&self.set.customs, 1).ok_or(ContractError::TooLarge(key))?;
        let blend = self.resolve_blend(slot, blend);
        self.set.customs.push(Custom {
            slot,
            key,
            pipe,
            blend,
            payload,
        });
        self.set.instructions.push(Instruction::Custom(index));
        self.add_key(key, Item::Custom(index));
        Ok(())
    }

    /// Draws another render group at this place.
    pub fn group(&mut self, id: RenderGroupId) {
        self.set.instructions.push(Instruction::Group(id));
    }

    pub fn begin_section(&mut self, kind: SectionKind) -> Result<SectionIndex, ContractError> {
        let slot = self.current_slot().ok_or(ContractError::NoOpenNode)?;
        let key = match &kind {
            SectionKind::PolygonMask { key, .. } => Some(*key),
            _ => None,
        };
        if let Some(key) = key {
            self.check_key(key)?;
        }
        let kind = match kind {
            SectionKind::Isolated { blend } => SectionKind::Isolated {
                blend: self.resolve_blend(slot, blend),
            },
            kind => kind,
        };
        let index = SectionIndex(self.set.sections.len() as u32);
        self.set.sections.push(Section {
            slot,
            kind,
            bounds: Bounds::default(),
            mask_bounds: Bounds::default(),
            followed: Vec::new(),
        });
        self.set.instructions.push(Instruction::Begin(index));
        self.open_sections.push(index);
        if let Some(key) = key {
            self.add_key(key, Item::Polygon(index));
        }
        Ok(index)
    }

    /// Ends the drawing of the mask in the innermost [`SectionKind::Mask`]. The content follows.
    pub fn mask_ready(&mut self) -> Result<(), ContractError> {
        let index = self.innermost_section()?;
        if !matches!(
            self.set.sections[index.index()].kind,
            SectionKind::Mask { .. }
        ) {
            return Err(ContractError::NoOpenSection);
        }
        self.set.instructions.push(Instruction::MaskReady(index));
        Ok(())
    }

    pub fn end_section(&mut self) -> Result<(), ContractError> {
        let index = self.innermost_section()?;
        self.open_sections.pop();
        self.set.instructions.push(Instruction::End(index));
        Ok(())
    }

    fn innermost_section(&self) -> Result<SectionIndex, ContractError> {
        let first = self.scopes.last().map_or(0, |scope| scope.first_section);
        self.open_sections[first..]
            .last()
            .copied()
            .ok_or(ContractError::NoOpenSection)
    }

    fn resolve_blend(&self, slot: NodeSlot, blend: BlendMode) -> BlendMode {
        let inherited = match self.set.nodes[slot.index()].blend {
            _ if self.is_isolated() => BlendMode::Normal,
            blend => blend.or(BlendMode::Normal),
        };
        blend.or(inherited)
    }

    fn check_key(&self, key: ElementKey) -> Result<(), ContractError> {
        let known = self.scopes.last().is_some_and(|scope| {
            if scope.key_count > LISTED_KEYS {
                scope.keys.contains(&key)
            } else {
                self.set.items_of(scope.slot).any(|keyed| keyed.key == key)
            }
        });
        if known {
            return Err(ContractError::DuplicateKey(key));
        }
        Ok(())
    }

    fn add_key(&mut self, key: ElementKey, item: Item) {
        let Some(scope) = self.scopes.last_mut() else {
            return;
        };
        let index = self.set.keyed.len() as u32;
        self.set.keyed.push(Keyed {
            key,
            item,
            next: None,
        });
        let items = &mut self.set.items[scope.slot.index()];
        match items.last.replace(index) {
            Some(last) => self.set.keyed[last as usize].next = Some(index),
            None => items.first = Some(index),
        }
        scope.key_count += 1;
        if scope.key_count == LISTED_KEYS + 1 {
            scope.keys = self
                .set
                .items_of(scope.slot)
                .map(|keyed| keyed.key)
                .collect();
        } else if scope.key_count > LISTED_KEYS {
            scope.keys.insert(key);
        }
    }
}

/// The position of the next `count` entries, if all of them can be addressed with 32 bits.
fn position<T>(list: &[T], count: usize) -> Option<u32> {
    let end = list.len().checked_add(count)?;
    u32::try_from(end).ok()?;
    Some(list.len() as u32)
}

fn check_element(desc: &ElementDesc<'_>) -> Result<(), ContractError> {
    let key = desc.key;
    let count = desc.geometry.vertex_count();
    let check = |part, expected, actual| {
        if expected == actual {
            return Ok(());
        }
        Err(ContractError::Length {
            key,
            part,
            expected,
            actual,
        })
    };
    if let GeometryRef::Mesh { uvs, indices, .. } = desc.geometry {
        check("texture coordinates", count, uvs.len())?;
        if let Some(&index) = indices.iter().find(|index| **index as usize >= count) {
            return Err(ContractError::IndexOutOfRange { key, index, count });
        }
        let whole = match desc.topology {
            Topology::TriangleList => indices.len().next_multiple_of(3),
            Topology::LineList => indices.len().next_multiple_of(2),
            _ => indices.len(),
        };
        check("indices", whole, indices.len())?;
    }
    if let ElementColor::PerVertex(colors) = desc.color {
        check("colors", count, colors.len())?;
    }
    let extras = desc.extras.len();
    let whole = if count == 0 {
        0
    } else {
        extras.next_multiple_of(count)
    };
    check("bytes of extra data", whole, extras)
}

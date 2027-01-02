use std::collections::HashMap;

use super::{
    BlendMode, Custom, ElementColor, ElementDesc, ElementKey, ElementRef, GeometryRef, Instruction,
    MaterialId, NodeSlot, NodeState, Payload, Section, SectionIndex, SectionKind, TextureId,
    Topology,
};
use crate::bounds::Bounds;
use crate::interface::{ContractError, Filter, Revision};
use crate::math::{Matrix, Point};
use crate::shapes::Rectangle;

#[derive(Clone, Copy, Debug)]
pub(super) enum Shape {
    Quad(u32),
    Mesh {
        first_vertex: u32,
        vertex_count: u32,
        first_index: u32,
        index_count: u32,
    },
}

#[derive(Clone, Copy, Debug)]
pub(super) enum StoredColor {
    Uniform([f32; 4]),
    /// Position of the first color.
    PerVertex(u32),
}

#[derive(Clone, Debug)]
pub(super) struct Element {
    pub slot: NodeSlot,
    pub key: ElementKey,
    pub shape: Shape,
    pub texture: Option<TextureId>,
    pub color: StoredColor,
    pub blend: BlendMode,
    /// Whether `blend` was inherited from the node.
    pub blend_inherited: bool,
    pub material: MaterialId,
    pub topology: Topology,
    pub first_extra: u32,
    pub extra_length: u32,
    /// When it was last put on the list of changes, initially before `finish_structure`.
    pub listed: Revision,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Quad {
    pub rect: Rectangle,
    pub uvs: [[f32; 2]; 4],
}

#[derive(Clone, Copy, Debug)]
pub(super) enum Item {
    Element(u32),
    Custom(u32),
    Polygon(SectionIndex),
}

/// Something with a key. The items of a node are linked, because items of its children lie in between.
#[derive(Clone, Copy, Debug)]
pub(super) struct Keyed {
    pub key: ElementKey,
    pub item: Item,
    pub next: Option<u32>,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct NodeItems {
    pub first: Option<u32>,
    pub last: Option<u32>,
    /// Where the next search starts. Views update their items in the order in which they emitted them.
    pub cursor: Option<u32>,
    /// Whether the items are in [`InstructionSet::index`].
    pub indexed: bool,
    /// The last element emitted by this node. Only a hint, checked by slot and key.
    pub element: u32,
    pub listed: Revision,
}

impl NodeItems {
    pub const fn new(before: Revision) -> Self {
        Self {
            first: None,
            last: None,
            cursor: None,
            indexed: false,
            element: u32::MAX,
            listed: before,
        }
    }
}

/// How many items a search looks at before it uses the index.
const SEARCHED_ITEMS: usize = 16;

/// Remembers when each entry of another list was last put on the list of changes.
#[derive(Clone, Debug, Default)]
struct Marks(Vec<Option<Revision>>);

impl Marks {
    fn reset(&mut self, length: usize) {
        self.0.clear();
        self.0.resize(length, None);
    }

    /// Whether this is the first time in `revision`.
    fn mark(&mut self, index: usize, revision: Revision) -> bool {
        let mark = self.0.get_mut(index);
        mark.is_some_and(|mark| mark.replace(revision) != Some(revision))
    }
}

/// What changed in the last frame that changed anything, without a new structure. Nothing is listed twice.
#[derive(Clone, Debug)]
pub struct Changes {
    since: Revision,
    /// Elements with new vertices, colors, extra data or texture.
    pub elements: Vec<u32>,
    /// Nodes with a new transform, tint or alpha. It concerns everything they emitted.
    pub nodes: Vec<NodeSlot>,
    /// Sections with new bounds, filters, transforms or polygons.
    pub sections: Vec<SectionIndex>,
    /// Custom instructions with a new payload.
    pub customs: Vec<u32>,
}

/// What a renderer has to do to catch up with an instruction set.
#[derive(Clone, Copy, Debug)]
pub enum PendingChanges<'a> {
    Nothing,
    /// The structure is the one the renderer knows, only this is new.
    Changes(&'a Changes),
    /// The structure is new, or the renderer missed a frame.
    Everything,
}

/// The instructions of a render group with the data they refer to.
///
/// It is written by an [`InstructionWriter`](super::InstructionWriter) and then changed in place until the
/// structure changes. Renderers only read it. They remember [`InstructionSet::revision`] and ask with it for
/// [`InstructionSet::pending`] changes, so any number of them can draw the same set.
#[derive(Clone, Debug)]
pub struct InstructionSet {
    pub(super) instructions: Vec<Instruction>,
    pub(super) elements: Vec<Element>,
    pub(super) quads: Vec<Quad>,
    pub(super) positions: Vec<[f32; 2]>,
    pub(super) uvs: Vec<[f32; 2]>,
    pub(super) indices: Vec<u32>,
    pub(super) colors: Vec<[f32; 4]>,
    pub(super) extras: Vec<u8>,
    pub(super) nodes: Vec<NodeState>,
    pub(super) items: Vec<NodeItems>,
    pub(super) keyed: Vec<Keyed>,
    /// Positions in `keyed`, only for nodes with many items that are not updated in order.
    index: HashMap<(NodeSlot, ElementKey), u32>,
    pub(super) customs: Vec<Custom>,
    listed_customs: Marks,
    pub(super) sections: Vec<Section>,
    listed_sections: Marks,
    structure: Revision,
    revision: Revision,
    changes: Changes,
}

impl Default for InstructionSet {
    fn default() -> Self {
        let revision = Revision::next();
        Self {
            instructions: Vec::new(),
            elements: Vec::new(),
            quads: Vec::new(),
            positions: Vec::new(),
            uvs: Vec::new(),
            indices: Vec::new(),
            colors: Vec::new(),
            extras: Vec::new(),
            nodes: Vec::new(),
            items: Vec::new(),
            keyed: Vec::new(),
            index: HashMap::new(),
            customs: Vec::new(),
            listed_customs: Marks::default(),
            sections: Vec::new(),
            listed_sections: Marks::default(),
            structure: revision,
            revision,
            changes: Changes {
                since: revision,
                elements: Vec::new(),
                nodes: Vec::new(),
                sections: Vec::new(),
                customs: Vec::new(),
            },
        }
    }
}

/// For renderers.
impl InstructionSet {
    pub fn instructions(&self) -> &[Instruction] {
        &self.instructions
    }

    pub const fn element_count(&self) -> usize {
        self.elements.len()
    }

    // Renderers read many of these. Passing them on through memory takes longer than using them.
    #[inline(always)]
    pub fn element(&self, index: u32) -> Option<ElementRef<'_>> {
        let element = self.elements.get(index as usize)?;
        let geometry = self.geometry(element.shape)?;
        let extras = element.first_extra as usize..;
        Some(ElementRef {
            slot: element.slot,
            node: self.nodes.get(element.slot.index())?,
            key: element.key,
            geometry,
            texture: element.texture,
            color: match element.color {
                StoredColor::Uniform(color) => ElementColor::Uniform(color),
                StoredColor::PerVertex(first) => ElementColor::PerVertex(
                    self.colors
                        .get(first as usize..)?
                        .get(..geometry.vertex_count())?,
                ),
            },
            blend: element.blend,
            material: element.material,
            extras: self
                .extras
                .get(extras)?
                .get(..element.extra_length as usize)?,
            topology: element.topology,
        })
    }

    #[inline(always)]
    fn geometry(&self, shape: Shape) -> Option<GeometryRef<'_>> {
        Some(match shape {
            Shape::Quad(index) => {
                let Quad { rect, uvs } = *self.quads.get(index as usize)?;
                GeometryRef::Quad { rect, uvs }
            }
            Shape::Mesh {
                first_vertex,
                vertex_count,
                first_index,
                index_count,
            } => {
                let vertices = first_vertex as usize..(first_vertex + vertex_count) as usize;
                let indices = first_index as usize..(first_index + index_count) as usize;
                GeometryRef::Mesh {
                    positions: self.positions.get(vertices.clone())?,
                    uvs: self.uvs.get(vertices)?,
                    indices: self.indices.get(indices)?,
                }
            }
        })
    }

    pub fn nodes(&self) -> &[NodeState] {
        &self.nodes
    }

    /// The elements a node emitted itself, in order.
    pub fn elements_of(&self, slot: NodeSlot) -> impl Iterator<Item = u32> {
        self.items_of(slot).filter_map(|keyed| match keyed.item {
            Item::Element(index) => Some(index),
            _ => None,
        })
    }

    pub fn customs(&self) -> &[Custom] {
        &self.customs
    }

    pub fn sections(&self) -> &[Section] {
        &self.sections
    }

    pub fn sections_with_index(&self) -> impl Iterator<Item = (SectionIndex, &Section)> {
        (0..).map(SectionIndex).zip(&self.sections)
    }

    pub fn section(&self, index: SectionIndex) -> Option<&Section> {
        self.sections.get(index.index())
    }

    pub const fn revision(&self) -> Revision {
        self.revision
    }

    /// When the set was last written from scratch.
    pub const fn structure_revision(&self) -> Revision {
        self.structure
    }

    /// What is new for a renderer that last saw the revision `seen`, or nothing yet.
    pub fn pending(&self, seen: Option<Revision>) -> PendingChanges<'_> {
        match seen {
            Some(seen) if seen == self.revision => PendingChanges::Nothing,
            Some(seen) if seen == self.changes.since => PendingChanges::Changes(&self.changes),
            _ => PendingChanges::Everything,
        }
    }

    pub(super) fn items_of(&self, slot: NodeSlot) -> impl Iterator<Item = &Keyed> {
        let first = self.items.get(slot.index()).and_then(|items| items.first);
        let get = |index: Option<u32>| self.keyed.get(index? as usize);
        std::iter::successors(get(first), move |keyed| get(keyed.next))
    }
}

/// For the scene.
impl InstructionSet {
    /// Starts a new list of changes. The scene calls it once per frame for every set it keeps, before the
    /// first change.
    pub fn begin_frame(&mut self) {
        self.changes.since = self.revision;
        self.changes.elements.clear();
        self.changes.nodes.clear();
        self.changes.sections.clear();
        self.changes.customs.clear();
    }

    /// Moves, tints or fades everything a node emitted.
    pub fn set_node(
        &mut self,
        slot: NodeSlot,
        transform: Matrix,
        tint: [u8; 3],
        alpha: f32,
        round_pixels: bool,
    ) {
        let Some(&current) = self.nodes.get(slot.index()) else {
            return;
        };
        let state = NodeState {
            transform,
            tint,
            alpha,
            round_pixels,
            ..current
        };
        if state != current {
            self.nodes[slot.index()] = state;
            let revision = self.touch();
            if std::mem::replace(&mut self.items[slot.index()].listed, revision) != revision {
                self.changes.nodes.push(slot);
            }
        }
    }

    /// Replaces the vertices, colors, extra data and texture of an element. Everything else in `desc` has to
    /// be as it was emitted.
    pub fn update_element(
        &mut self,
        slot: NodeSlot,
        desc: &ElementDesc<'_>,
    ) -> Result<(), ContractError> {
        let index = self.find_element(slot, desc.key)?;
        self.check_unchanged(index, desc)?;
        let element = &mut self.elements[index as usize];
        element.texture = desc.texture;
        match (element.shape, desc.geometry) {
            (Shape::Quad(quad), GeometryRef::Quad { rect, uvs }) => {
                self.quads[quad as usize] = Quad { rect, uvs };
            }
            (Shape::Mesh { first_vertex, .. }, GeometryRef::Mesh { positions, uvs, .. }) => {
                overwrite(&mut self.positions, first_vertex, positions);
                overwrite(&mut self.uvs, first_vertex, uvs);
            }
            _ => {}
        }
        match (&mut element.color, desc.color) {
            (StoredColor::Uniform(color), ElementColor::Uniform(new)) => *color = new,
            (StoredColor::PerVertex(first), ElementColor::PerVertex(colors)) => {
                overwrite(&mut self.colors, *first, colors);
            }
            _ => {}
        }
        overwrite(&mut self.extras, element.first_extra, desc.extras);
        self.element_changed(index);
        Ok(())
    }

    /// Does the same as [`InstructionSet::update_element`] for a quad with a new texture or place, without comparing
    /// everything that has to stay.
    #[inline]
    pub(crate) fn update_quad(
        &mut self,
        slot: NodeSlot,
        key: ElementKey,
        texture: Option<TextureId>,
        rect: Rectangle,
        uvs: [[f32; 2]; 4],
    ) -> Result<(), ContractError> {
        // A sprite has one element. Avoid chasing a link and writing a search cursor for it.
        let index = if let Some(items) = self.items.get(slot.index())
            && let Some(element) = self.elements.get(items.element as usize)
            && element.slot == slot
            && element.key == key
        {
            items.element
        } else {
            self.find_element(slot, key)?
        };
        let element = &mut self.elements[index as usize];
        let Shape::Quad(quad) = element.shape else {
            return Err(ContractError::StructureChanged {
                key,
                part: "kind of geometry",
            });
        };
        element.texture = texture;
        self.quads[quad as usize] = Quad { rect, uvs };
        self.element_changed(index);
        Ok(())
    }

    fn find_element(&mut self, slot: NodeSlot, key: ElementKey) -> Result<u32, ContractError> {
        match self.find(slot, key) {
            Some(Item::Element(index)) => Ok(index),
            _ => Err(ContractError::UnknownKey(key)),
        }
    }

    fn element_changed(&mut self, index: u32) {
        let revision = self.touch();
        if std::mem::replace(&mut self.elements[index as usize].listed, revision) != revision {
            self.changes.elements.push(index);
        }
    }

    fn check_unchanged(&self, index: u32, desc: &ElementDesc<'_>) -> Result<(), ContractError> {
        let element = &self.elements[index as usize];
        let changed = |part| {
            Err(ContractError::StructureChanged {
                key: desc.key,
                part,
            })
        };
        match (self.geometry(element.shape), desc.geometry) {
            (Some(GeometryRef::Quad { .. }), GeometryRef::Quad { .. }) => {}
            (
                Some(GeometryRef::Mesh {
                    positions, indices, ..
                }),
                GeometryRef::Mesh {
                    positions: new_positions,
                    uvs: new_uvs,
                    indices: new_indices,
                },
            ) => {
                if positions.len() != new_positions.len() || positions.len() != new_uvs.len() {
                    return changed("number of vertices");
                }
                if indices != new_indices {
                    return changed("indices");
                }
            }
            _ => return changed("kind of geometry"),
        }
        let same_colors = match (element.color, desc.color) {
            (StoredColor::Uniform(_), ElementColor::Uniform(_)) => true,
            (StoredColor::PerVertex(_), ElementColor::PerVertex(colors)) => {
                colors.len() == desc.geometry.vertex_count()
            }
            _ => false,
        };
        if !same_colors {
            return changed("number of colors");
        }
        if element.extra_length as usize != desc.extras.len() {
            return changed("amount of extra data");
        }
        if element.blend_inherited != (desc.blend == BlendMode::Inherit)
            || element.blend != desc.blend.or(element.blend)
        {
            return changed("blend mode");
        }
        if element.material != desc.material {
            return changed("material");
        }
        if element.topology != desc.topology {
            return changed("topology");
        }
        Ok(())
    }

    /// Replaces the payload of a custom instruction.
    pub fn update_custom(
        &mut self,
        slot: NodeSlot,
        key: ElementKey,
        payload: Payload,
    ) -> Result<(), ContractError> {
        let Some(Item::Custom(index)) = self.find(slot, key) else {
            return Err(ContractError::UnknownKey(key));
        };
        self.customs[index as usize].payload = payload;
        let revision = self.touch();
        if self.listed_customs.mark(index as usize, revision) {
            self.changes.customs.push(index);
        }
        Ok(())
    }

    /// Replaces the points of a polygon mask. Their number may change.
    pub fn update_polygon(
        &mut self,
        slot: NodeSlot,
        key: ElementKey,
        points: &[Point],
    ) -> Result<(), ContractError> {
        let Some(Item::Polygon(index)) = self.find(slot, key) else {
            return Err(ContractError::UnknownKey(key));
        };
        if let SectionKind::PolygonMask {
            points: current, ..
        } = &mut self.sections[index.index()].kind
        {
            current.clear();
            current.extend_from_slice(points);
        }
        self.section_changed(index);
        Ok(())
    }

    /// Replaces the filters of a filter section by other ones. Adding the first or removing the last filter of
    /// a node changes the structure instead.
    pub fn set_filters(&mut self, index: SectionIndex, new: std::rc::Rc<[Filter]>) {
        if let Some(Section {
            kind: SectionKind::Filter { filters },
            ..
        }) = self.sections.get_mut(index.index())
        {
            *filters = new;
            self.section_changed(index);
        }
    }

    pub fn set_section_bounds(&mut self, index: SectionIndex, bounds: Bounds, mask_bounds: Bounds) {
        let Some(section) = self.sections.get_mut(index.index()) else {
            return;
        };
        if section.bounds != bounds || section.mask_bounds != mask_bounds {
            section.bounds = bounds;
            section.mask_bounds = mask_bounds;
            self.section_changed(index);
        }
    }

    /// Moves what the filters of a section follow, see [`Section::followed`].
    pub fn set_followed(&mut self, index: SectionIndex, followed: Vec<Option<Matrix>>) {
        if let Some(section) = self.sections.get_mut(index.index())
            && section.followed != followed
        {
            section.followed = followed;
            self.section_changed(index);
        }
    }

    fn section_changed(&mut self, index: SectionIndex) {
        let revision = self.touch();
        if self.listed_sections.mark(index.index(), revision) {
            self.changes.sections.push(index);
        }
    }

    fn touch(&mut self) -> Revision {
        if self.revision == self.changes.since {
            self.revision = Revision::next();
        }
        self.revision
    }

    fn find(&mut self, slot: NodeSlot, key: ElementKey) -> Option<Item> {
        let items = self.items.get(slot.index())?;
        let start = items.cursor.or(items.first)?;
        let mut index = start;
        for _ in 0..SEARCHED_ITEMS {
            let keyed = self.keyed.get(index as usize)?;
            if keyed.key == key {
                return self.found(slot, index);
            }
            index = keyed.next.or(items.first)?;
            if index == start {
                return None;
            }
        }
        if !items.indexed {
            let mut next = items.first;
            while let Some(index) = next {
                let keyed = self.keyed.get(index as usize)?;
                self.index.insert((slot, keyed.key), index);
                next = keyed.next;
            }
            self.items[slot.index()].indexed = true;
        }
        let index = *self.index.get(&(slot, key))?;
        self.found(slot, index)
    }

    fn found(&mut self, slot: NodeSlot, index: u32) -> Option<Item> {
        let keyed = self.keyed.get(index as usize)?;
        self.items.get_mut(slot.index())?.cursor = keyed.next;
        Some(keyed.item)
    }

    pub(super) fn clear(&mut self) {
        self.instructions.clear();
        self.elements.clear();
        self.quads.clear();
        self.positions.clear();
        self.uvs.clear();
        self.indices.clear();
        self.colors.clear();
        self.extras.clear();
        self.nodes.clear();
        self.items.clear();
        self.keyed.clear();
        self.index.clear();
        self.customs.clear();
        self.sections.clear();
    }

    pub(super) fn finish_structure(&mut self) {
        self.structure = Revision::next();
        self.revision = self.structure;
        self.listed_customs.reset(self.customs.len());
        self.listed_sections.reset(self.sections.len());
        self.begin_frame();
    }
}

fn overwrite<T: Copy>(target: &mut [T], first: u32, data: &[T]) {
    let first = first as usize;
    if let Some(target) = target.get_mut(first..first + data.len()) {
        target.copy_from_slice(data);
    }
}

//! What a render group draws, as plain data without any GPU type.

mod set;
#[cfg(test)]
mod tests;
mod writer;

use std::any::Any;
use std::fmt;
use std::ops::Range;
use std::rc::Rc;

pub use set::{Changes, InstructionSet, PendingChanges};
pub use writer::InstructionWriter;

use super::geometry::Topology;
use super::{
    BlendMode, Filter, MaskChannel, MaskMethod, MaterialId, NodeId, RenderGroupId, TextureId,
};
use crate::bounds::Bounds;
use crate::math::{Matrix, Point};
use crate::shapes::Rectangle;

/// Names something that a view emits, so that it can update it later. The view chooses the keys. Each may
/// be used once per node, for whatever kind of thing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ElementKey(pub u64);

/// Position of a node in the node list of an instruction set.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct NodeSlot(pub(super) u32);

impl NodeSlot {
    pub const fn index(self) -> usize {
        self.0 as usize
    }
}

/// What the renderer applies to everything a node emits. The core changes it without asking the view.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NodeState {
    pub node: NodeId,
    /// Relative to the render group.
    pub transform: Matrix,
    /// Red, green and blue, including the tints inherited within the render group.
    pub tint: [u8; 3],
    /// Including the alpha inherited within the render group.
    pub alpha: f32,
    /// Including what is inherited. A change of it is a change of the structure.
    pub blend: BlendMode,
    pub round_pixels: bool,
}

impl NodeState {
    /// Untinted, opaque, untransformed and with the normal blend mode.
    pub const fn new(node: NodeId) -> Self {
        Self {
            node,
            transform: Matrix::IDENTITY,
            tint: [255; 3],
            alpha: 1.0,
            blend: BlendMode::Normal,
            round_pixels: false,
        }
    }
}

/// The vertices of an element, in local coordinates of its node.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum GeometryRef<'a> {
    /// Texture coordinates start at the top left corner and go clockwise. The triangles are 0, 1, 2 and
    /// 0, 2, 3.
    Quad { rect: Rectangle, uvs: [[f32; 2]; 4] },
    Mesh {
        positions: &'a [[f32; 2]],
        /// One per position.
        uvs: &'a [[f32; 2]],
        indices: &'a [u32],
    },
}

impl GeometryRef<'_> {
    pub const fn vertex_count(&self) -> usize {
        match self {
            Self::Quad { .. } => 4,
            Self::Mesh { positions, .. } => positions.len(),
        }
    }

    pub const fn index_count(&self) -> usize {
        match self {
            Self::Quad { .. } => 6,
            Self::Mesh { indices, .. } => indices.len(),
        }
    }

    /// Position and texture coordinates of a vertex.
    pub fn vertex(&self, index: usize) -> Option<([f32; 2], [f32; 2])> {
        match self {
            Self::Quad { rect, uvs } => {
                let (x, y) = match index {
                    0 => (rect.left(), rect.top()),
                    1 => (rect.right(), rect.top()),
                    2 => (rect.right(), rect.bottom()),
                    3 => (rect.left(), rect.bottom()),
                    _ => return None,
                };
                Some(([x, y], uvs[index]))
            }
            Self::Mesh { positions, uvs, .. } => Some((*positions.get(index)?, *uvs.get(index)?)),
        }
    }

    pub const fn indices(&self) -> &[u32] {
        match self {
            Self::Quad { .. } => &[0, 1, 2, 0, 2, 3],
            Self::Mesh { indices, .. } => indices,
        }
    }
}

/// Red, green, blue and alpha from 0 to 1, not premultiplied.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ElementColor<'a> {
    Uniform([f32; 4]),
    /// One per vertex.
    PerVertex(&'a [[f32; 4]]),
}

impl ElementColor<'_> {
    pub const WHITE: Self = Self::Uniform([1.0; 4]);

    /// The color of a vertex, white if there is none.
    pub fn at(&self, vertex: usize) -> [f32; 4] {
        match self {
            Self::Uniform(color) => *color,
            Self::PerVertex(colors) => colors.get(vertex).copied().unwrap_or([1.0; 4]),
        }
    }
}

/// Triangles or lines with one texture, blend mode and material.
///
/// Views pass the same description to [`EmitContext`](super::EmitContext) and
/// [`UpdateContext`](super::UpdateContext). An update may change positions, texture coordinates, colors,
/// extra data and the texture. Everything else is part of the structure.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ElementDesc<'a> {
    pub key: ElementKey,
    pub geometry: GeometryRef<'a>,
    /// `None` fills with the plain color.
    pub texture: Option<TextureId>,
    pub color: ElementColor<'a>,
    /// [`BlendMode::Inherit`] takes the one of the node, or the normal one inside of a section that is
    /// composited on its own.
    pub blend: BlendMode,
    pub material: MaterialId,
    /// Data for the material, the same number of bytes for every vertex.
    pub extras: &'a [u8],
    pub topology: Topology,
}

impl<'a> ElementDesc<'a> {
    /// White, without a texture, with the inherited blend mode and the default material.
    pub const fn new(key: ElementKey, geometry: GeometryRef<'a>) -> Self {
        Self {
            key,
            geometry,
            texture: None,
            color: ElementColor::WHITE,
            blend: BlendMode::Inherit,
            material: MaterialId::DEFAULT,
            extras: &[],
            topology: Topology::TriangleList,
        }
    }
}

/// An element as it is stored in an instruction set.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ElementRef<'a> {
    pub slot: NodeSlot,
    pub node: &'a NodeState,
    pub key: ElementKey,
    pub geometry: GeometryRef<'a>,
    pub texture: Option<TextureId>,
    pub color: ElementColor<'a>,
    /// Never [`BlendMode::Inherit`].
    pub blend: BlendMode,
    pub material: MaterialId,
    pub extras: &'a [u8],
    pub topology: Topology,
}

/// Selects the code in the renderer that executes a [`Custom`] instruction.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PipeId(pub &'static str);

/// Data of any type that the core only passes on, for the pipe or the filter that knows the type.
#[derive(Clone)]
pub struct Payload(Rc<dyn Any>);

impl Payload {
    pub fn new<T: 'static>(data: T) -> Self {
        Self(Rc::new(data))
    }

    pub fn get<T: 'static>(&self) -> Option<&T> {
        self.0.downcast_ref()
    }

    pub fn same_as(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

impl<T: 'static> From<Rc<T>> for Payload {
    fn from(data: Rc<T>) -> Self {
        Self(data)
    }
}

impl fmt::Debug for Payload {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Payload")
            .field(&Rc::as_ptr(&self.0))
            .finish()
    }
}

/// Something that a pipe in the renderer draws by itself, such as a mesh with its own shader.
#[derive(Clone, Debug)]
pub struct Custom {
    pub slot: NodeSlot,
    pub key: ElementKey,
    pub pipe: PipeId,
    /// Never [`BlendMode::Inherit`].
    pub blend: BlendMode,
    pub payload: Payload,
}

/// Position of a section in the section list of an instruction set.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SectionIndex(pub(super) u32);

impl SectionIndex {
    pub const fn index(self) -> usize {
        self.0 as usize
    }
}

/// What happens to the instructions between the begin and the end of a section.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub enum SectionKind {
    /// Shows the content only where a mask is. The instructions up to [`Instruction::MaskReady`] draw the
    /// mask, those after it the content.
    Mask {
        method: MaskMethod,
        inverse: bool,
        channel: MaskChannel,
    },
    /// Shows the content only inside of a simple polygon, given in local coordinates of the node.
    PolygonMask { key: ElementKey, points: Vec<Point> },
    /// Writes only some of the color channels: red, green, blue and alpha.
    ColorMask { channels: [bool; 4] },
    /// Draws the content into a texture and passes it through the filters.
    Filter { filters: Rc<[Filter]> },
    /// Composites the content on its own, so that overlapping parts do not show through each other. The
    /// elements are drawn as if the alpha of the node was 1. The result is then drawn with the alpha of
    /// the node and this blend mode.
    Isolated { blend: BlendMode },
}

#[derive(Clone, Debug)]
pub struct Section {
    /// The node that has the mask or filter, or that emitted the section.
    pub slot: NodeSlot,
    pub kind: SectionKind,
    /// Box around the content in the coordinates of the render group, or the filter area if there is
    /// one. Kept up to date for filters, alpha masks and isolated sections, empty otherwise.
    pub bounds: Bounds,
    /// Box around the mask in the coordinates of the render group, for alpha masks and scissors.
    pub mask_bounds: Bounds,
    /// For each filter the transform from the local coordinates of the node in [`Filter::follow`] to the
    /// coordinates of the render group. `None` if there is no such node. Empty if no filter follows one.
    pub followed: Vec<Option<Matrix>>,
}

/// One step of drawing a render group. Steps are executed in order.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Instruction {
    /// Draw consecutive elements. How they are divided into batches is up to the renderer.
    Elements(Range<u32>),
    /// Let a pipe draw. The number is the position in [`InstructionSet::customs`].
    Custom(u32),
    /// Draw another render group.
    Group(RenderGroupId),
    /// Sections are always properly nested.
    Begin(SectionIndex),
    MaskReady(SectionIndex),
    End(SectionIndex),
}

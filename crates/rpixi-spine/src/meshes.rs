use std::ops::Range;

use rpixi_core::interface::{
    BlendMode, ElementColor, ElementDesc, ElementKey, GeometryRef, MaterialId, TextureId,
};
use spine2d::{Atlas, AttachmentData, Skeleton, SkeletonRenderer};

/// The visible geometry of one slot, already clipped.
#[derive(Clone, Copy, Debug)]
pub struct SlotMesh<'a> {
    /// Index into [`SpineData::slots`](crate::SpineData::slots).
    pub slot: usize,
    /// Index into [`SpineAtlas::pages`](crate::SpineAtlas::pages).
    pub page: usize,
    /// One of the first four modes that blend: normal, add, multiply or screen.
    pub blend: BlendMode,
    /// Product of the skeleton, slot and attachment colors, not premultiplied.
    pub color: [f32; 4],
    /// Color that dark texels are tinted to, for slots with two-color tinting.
    pub dark_color: Option<[f32; 3]>,
    /// In skeleton space, y down.
    pub positions: &'a [[f32; 2]],
    pub uvs: &'a [[f32; 2]],
    /// Triangle list. Clipping can change its length and content from frame to frame.
    pub indices: &'a [u32],
}

#[derive(Clone, Debug)]
struct Part {
    slot: usize,
    page: usize,
    blend: BlendMode,
    color: [f32; 4],
    dark_color: Option<[f32; 3]>,
    vertices: Range<usize>,
    indices: Range<usize>,
}

/// The geometry of a pose, back to front. Its buffers are reused from frame to frame.
#[derive(Default)]
pub(crate) struct Meshes {
    renderer: SkeletonRenderer,
    parts: Vec<Part>,
    positions: Vec<[f32; 2]>,
    uvs: Vec<[f32; 2]>,
    indices: Vec<u32>,
    /// One per vertex if all slots are drawn with two colors, otherwise empty.
    dark_colors: Vec<[u8; 4]>,
}

impl Meshes {
    pub fn compute(&mut self, skeleton: &Skeleton, atlas: &Atlas, two_color: bool) {
        let Self {
            renderer,
            parts,
            positions,
            uvs,
            indices,
            dark_colors,
        } = self;
        parts.clear();
        positions.clear();
        uvs.clear();
        indices.clear();
        dark_colors.clear();
        renderer.emit(skeleton, Some(atlas), |part| {
            // The colors of the part follow the premultiplication of the page, so they are put together again here.
            let (Some(page), Some(slot)) = (part.page_index, skeleton.slots().get(part.slot_index))
            else {
                return;
            };
            let attachment = match part.attachment {
                AttachmentData::Region(region) => region.color(),
                AttachmentData::Mesh(mesh) => mesh.color(),
                _ => return,
            };
            let (whole, own) = (skeleton.color(), slot.applied_color());
            let color: [f32; 4] =
                std::array::from_fn(|i| (whole[i] * own[i] * attachment[i]).clamp(0.0, 1.0));
            if color[3] <= 0.0 {
                return;
            }
            let dark_color = slot
                .applied_has_dark_color()
                .then(|| slot.applied_dark_color());
            let (first_vertex, first_index) = (positions.len(), indices.len());
            positions.extend_from_slice(part.positions);
            uvs.extend_from_slice(part.uvs);
            indices.extend_from_slice(part.indices);
            if two_color {
                // Cuts off the fraction, as upstream.
                let [red, green, blue] = dark_color
                    .unwrap_or_default()
                    .map(|channel| (channel * 255.0) as u8);
                dark_colors.resize(positions.len(), [red, green, blue, 255]);
            }
            parts.push(Part {
                slot: part.slot_index,
                page,
                blend: match part.blend {
                    spine2d::BlendMode::Normal => BlendMode::Normal,
                    spine2d::BlendMode::Additive => BlendMode::Add,
                    spine2d::BlendMode::Multiply => BlendMode::Multiply,
                    spine2d::BlendMode::Screen => BlendMode::Screen,
                },
                color,
                dark_color,
                vertices: first_vertex..positions.len(),
                indices: first_index..indices.len(),
            });
        });
    }

    pub fn slots(&self) -> impl Iterator<Item = SlotMesh<'_>> {
        self.parts.iter().map(|part| SlotMesh {
            slot: part.slot,
            page: part.page,
            blend: part.blend,
            color: part.color,
            dark_color: part.dark_color,
            positions: &self.positions[part.vertices.clone()],
            uvs: &self.uvs[part.vertices.clone()],
            indices: &self.indices[part.indices.clone()],
        })
    }

    /// The indices of all slots, one after the other.
    pub fn indices(&self) -> &[u32] {
        &self.indices
    }

    /// What `slots` returns, ready to be drawn with the textures of the pages. The key is the slot.
    pub fn elements<'a>(
        &'a self,
        textures: &'a [TextureId],
    ) -> impl Iterator<Item = ElementDesc<'a>> {
        let extras = self.dark_colors.as_slice();
        self.slots()
            .zip(&self.parts)
            .map(move |(mesh, part)| ElementDesc {
                texture: textures.get(mesh.page).copied(),
                color: ElementColor::Uniform(mesh.color),
                blend: mesh.blend,
                material: if extras.is_empty() {
                    MaterialId::DEFAULT
                } else {
                    MaterialId::TWO_COLOR
                },
                extras: extras
                    .get(part.vertices.clone())
                    .unwrap_or_default()
                    .as_flattened(),
                ..ElementDesc::new(
                    ElementKey(mesh.slot as u64),
                    GeometryRef::Mesh {
                        positions: mesh.positions,
                        uvs: mesh.uvs,
                        indices: mesh.indices,
                    },
                )
            })
    }
}

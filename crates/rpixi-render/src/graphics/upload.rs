//! Copies of drawings on the GPU.

use std::ops::Range;

use rpixi_core::graphics::{GraphicsDrawing, WeakGraphicsContext};
use rpixi_core::interface::{
    BatchPlacement, ElementDesc, ElementRef, NodeState, RenderError, Topology,
};

use super::pipeline::Format;
use super::{color_bytes, smooth};
use crate::batch::MAX_TEXTURES;
use crate::buffer::GrowingBuffer;
use crate::registry::{CustomItem, GpuResources, PipeContext};

/// Buffers for data on its way are kept up to this many words.
const MOST_KEPT: usize = 1 << 18;

/// Kept to not allocate them every time.
#[derive(Default)]
pub(super) struct Scratch {
    /// As words, so that the vertices are aligned.
    vertices: Vec<u32>,
    indices: Vec<u32>,
}

/// One element of a drawing.
pub(super) struct Part {
    pub indices: Range<u32>,
    /// Number of the texture in the draw call.
    pub slot: u16,
}

/// Elements that one draw call can draw.
pub(super) struct Call {
    pub topology: Topology,
    /// Of [`Drawing::parts`].
    pub parts: Range<usize>,
    /// The part of [`Drawing::users`] with one entry for each slot.
    pub users: Range<usize>,
}

/// What the GPU has of a drawing.
pub(super) struct Drawing {
    /// Also keeps its id from being used again.
    pub context: WeakGraphicsContext,
    /// `None` if nothing was uploaded yet.
    revision: Option<u64>,
    pub format: Format,
    pub vertices: GrowingBuffer,
    pub indices: GrowingBuffer,
    /// One for each element.
    pub parts: Vec<Part>,
    pub calls: Vec<Call>,
    /// For each slot of each draw call an element that has its texture.
    pub users: Vec<u32>,
    pub last_call: Option<u64>,
    pub last_used_ms: f64,
}

/// The same 24 bytes as in default batches.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Vertex {
    position: [f32; 2],
    uv: [f32; 2],
    color: [u8; 4],
    round_pixels: u16,
    slot: u16,
}

fn pack(element: &ElementRef<'_>, slot: u16, out: &mut [u8]) {
    let Ok(out) = bytemuck::try_cast_slice_mut::<_, Vertex>(out) else {
        return;
    };
    let (mut known, mut bytes) = ([1.0; 4], [255; 4]);
    for (index, out) in out.iter_mut().enumerate() {
        let Some((position, uv)) = element.geometry.vertex(index) else {
            return;
        };
        let color = element.color.at(index);
        if color != known {
            known = color;
            bytes = color_bytes(color, [255; 3], 1.0);
        }
        *out = Vertex {
            position,
            uv,
            color: bytes,
            round_pixels: 0,
            slot,
        };
    }
}

impl Drawing {
    pub fn new(context: WeakGraphicsContext) -> Self {
        let buffer = |usage| GrowingBuffer::new("graphics", usage);
        Self {
            context,
            revision: None,
            format: Format::default(),
            vertices: buffer(wgpu::BufferUsages::VERTEX),
            indices: buffer(wgpu::BufferUsages::INDEX),
            parts: Vec::new(),
            calls: Vec::new(),
            users: Vec::new(),
            last_call: None,
            last_used_ms: 0.0,
        }
    }

    /// Whether this is the copy of what `shown` has now.
    pub fn is_current(&self, shown: &GraphicsDrawing) -> bool {
        // In another scene, gradients have other textures. That only matters if two of them no longer share one.
        self.revision == Some(shown.revision())
            && self.calls.iter().all(|call| {
                let users = &self.users[call.users.clone()];
                let parts = &self.parts[call.parts.clone()];
                let mut elements = (call.parts.start..).zip(parts);
                let texture = |element: usize| shown.textures().get(element);
                elements.all(|(element, part)| {
                    texture(element) == texture(users[usize::from(part.slot)] as usize)
                })
            })
    }

    /// Divides the elements into draw calls.
    fn plan(&mut self, shown: &GraphicsDrawing) {
        self.parts.clear();
        self.calls.clear();
        self.users.clear();
        let textures = shown.textures();
        let mut first_index = 0;
        shown.elements(|element: &ElementDesc<'_>| {
            let index = self.parts.len();
            let slot = self.calls.last().and_then(|call| {
                let users = &self.users[call.users.clone()];
                let has_texture = |user: &u32| textures.get(*user as usize) == textures.get(index);
                let known = users.iter().position(has_texture);
                let free = Some(users.len()).filter(|slot| *slot < MAX_TEXTURES);
                known.or(free).filter(|_| call.topology == element.topology)
            });
            let slot = slot.unwrap_or_else(|| {
                let user = self.users.len();
                self.calls.push(Call {
                    topology: element.topology,
                    parts: index..index,
                    users: user..user,
                });
                0
            });
            if let Some(call) = self.calls.last_mut() {
                call.parts.end = index + 1;
                if slot == call.users.len() {
                    self.users.push(index as u32);
                    call.users.end += 1;
                }
            }
            let end = first_index + element.geometry.index_count() as u32;
            self.parts.push(Part {
                indices: first_index..end,
                slot: slot as u16,
            });
            first_index = end;
        });
    }

    pub fn upload(
        &mut self,
        ctx: &mut PipeContext<'_>,
        item: &CustomItem<'_>,
        shown: &GraphicsDrawing,
        scratch: &mut Scratch,
    ) -> Result<(), RenderError> {
        // Until everything is done.
        self.revision = None;
        self.plan(shown);
        let has_textures = shown.textures().iter().any(Option::is_some);
        self.format = match (shown.is_smooth(), has_textures) {
            (false, _) => Format::Plain,
            (true, false) => Format::Smooth,
            (true, true) => Format::SmoothTextured,
        };
        let stride = self.format.stride();

        let Scratch { vertices, indices } = scratch;
        vertices.clear();
        vertices.resize(shown.vertex_count() * stride / size_of::<u32>(), 0);
        indices.clear();
        indices.reserve(shown.index_count());
        let node = NodeState::new(item.node.node);
        let mut parts = self.parts.iter();
        let mut first = 0;
        shown.elements(|element| {
            let count = element.geometry.vertex_count();
            let bytes: &mut [u8] = bytemuck::cast_slice_mut(vertices);
            let out = bytes.get_mut(first * stride..(first + count) * stride);
            let slot = parts.next().map_or(0, |part| part.slot);
            let element = ElementRef {
                slot: item.custom.slot,
                node: &node,
                key: element.key,
                geometry: element.geometry,
                texture: element.texture,
                color: element.color,
                blend: node.blend,
                material: element.material,
                extras: element.extras,
                topology: element.topology,
            };
            let out = out.unwrap_or_default();
            if self.format == Format::Plain {
                pack(&element, slot, out);
            } else {
                let placement = BatchPlacement {
                    texture_slot: slot,
                    alpha: 1.0,
                    round_pixels: false,
                };
                smooth::pack(&element, &placement, has_textures, out);
            }
            let own = element.geometry.indices().iter();
            indices.extend(own.map(|index| first as u32 + index));
            first += count;
        });

        let mut write = |buffer: &mut GrowingBuffer, words: &[u32]| {
            let bytes: &[u8] = bytemuck::cast_slice(words);
            buffer.reserve(ctx.gpu, ctx.resources, bytes.len())?;
            buffer.write(ctx.gpu, ctx.stats, 0, bytes);
            Ok(())
        };
        write(&mut self.vertices, vertices)?;
        write(&mut self.indices, indices)?;
        if vertices.capacity() > MOST_KEPT {
            *scratch = Scratch::default();
        }
        self.revision = Some(shown.revision());
        Ok(())
    }

    pub fn release(&mut self, resources: &mut GpuResources) {
        self.vertices.release(resources);
        self.indices.release(resources);
    }
}

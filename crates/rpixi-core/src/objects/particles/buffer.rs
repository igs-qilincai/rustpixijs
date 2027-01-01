// Ported from PixiJS v8.24.0 src/scene/particle-container/shared/{ParticleBuffer,particleData}.ts
// (MIT, see THIRD_PARTY_NOTICES.md).

use slotmap::SlotMap;

use crate::interface::{
    Attribute, Buffer, BufferError, BufferUsage, Geometry, Payload, StepMode, TextureId,
    TextureLayout, TextureLibrary, Topology, VertexFormat,
};
use crate::math::Point;

use super::{DynamicProperties, Entry, Key, Particle, ParticleContainer, ParticleId};

/// Payload of the [`super::PIPE`] instruction. Each instance is one particle.
#[derive(Debug)]
pub struct ParticleDraw {
    pub geometry: Geometry,
    pub texture: TextureId,
}

#[derive(Debug, thiserror::Error)]
pub(super) enum ParticleError {
    #[error("particles in a container must share one texture source")]
    Source,
    #[error("too many particles for one instance buffer")]
    Size,
    #[error(transparent)]
    Buffer(#[from] BufferError),
}

pub(super) struct Buffers {
    properties: DynamicProperties,
    corners: Buffer,
    fixed: Stream,
    changing: Stream,
    size: Point,
    source: TextureId,
    count: usize,
}

struct Stream {
    properties: DynamicProperties,
    buffer: Buffer,
    stride: u32,
    bytes: Vec<u8>,
}

impl Stream {
    fn new(properties: DynamicProperties) -> Self {
        let mut stream = Self {
            properties,
            buffer: Buffer::new(BufferUsage::Vertex, Vec::new()),
            stride: 0,
            bytes: Vec::new(),
        };
        let mut stride = 0;
        stream.attributes(|_, format| stride += format.size());
        stream.stride = stride;
        stream
    }

    fn attributes(&self, mut add: impl FnMut(&'static str, VertexFormat)) {
        let p = self.properties;
        if p.vertex {
            add("aFrame", VertexFormat::Float32x4);
        }
        if p.position {
            add("aPosition", VertexFormat::Float32x2);
        }
        if p.rotation {
            add("aRotation", VertexFormat::Float32);
        }
        if p.uvs {
            add("aTop", VertexFormat::Float32x4);
            add("aBottom", VertexFormat::Float32x4);
        }
        if p.color {
            add("aColor", VertexFormat::Unorm8x4);
        }
    }

    fn fill(
        &mut self,
        textures: &TextureLibrary,
        source: TextureId,
        order: &[ParticleId],
        entries: &SlotMap<Key, Entry>,
    ) -> Result<(), ParticleError> {
        if self.stride == 0 {
            return Ok(());
        }
        let props = self.properties;
        let size = order
            .len()
            .checked_mul(self.stride as usize)
            .ok_or(ParticleError::Size)?;
        let bytes = &mut self.bytes;
        bytes.clear();
        bytes.try_reserve(size).map_err(|_| ParticleError::Size)?;
        let particles = order.iter().map(|id| &entries[id.key].particle);
        if props == DynamicProperties::default() {
            // The common case needs only the centers. Do not even read the textures here.
            for p in particles {
                bytes.extend_from_slice(bytemuck::bytes_of(&[p.position.x, p.position.y]));
            }
        } else {
            for p in particles {
                let layout = if props.vertex || props.uvs {
                    if p.texture.source() != source {
                        return Err(ParticleError::Source);
                    }
                    Some(textures.layout(&p.texture).ok_or(ParticleError::Source)?)
                } else {
                    None
                };
                if props.vertex
                    && let Some(layout) = &layout
                {
                    bytes.extend_from_slice(bytemuck::bytes_of(&corners(p, layout)));
                }
                if props.position {
                    bytes.extend_from_slice(bytemuck::bytes_of(&[p.position.x, p.position.y]));
                }
                if props.rotation {
                    bytes.extend_from_slice(&p.rotation.to_ne_bytes());
                }
                if props.uvs
                    && let Some(layout) = &layout
                {
                    bytes.extend_from_slice(bytemuck::bytes_of(&layout.uvs));
                }
                if props.color {
                    bytes.extend_from_slice(&p.color().to_le_bytes());
                }
            }
        }
        debug_assert_eq!(bytes.len(), size);
        if self.buffer.read(<[u8]>::len) == size {
            self.buffer.write(0, bytes)?;
        } else {
            self.buffer.replace(std::mem::take(bytes))?;
        }
        Ok(())
    }

    fn describe(&self, attributes: &mut Vec<Attribute>) {
        let mut offset = 0;
        self.attributes(|name, format| {
            attributes.push(Attribute {
                name: name.to_owned(),
                buffer: self.buffer.clone(),
                format,
                offset,
                stride: self.stride,
                step: StepMode::Instance,
            });
            offset += format.size();
        });
    }
}

/// Only opposite corners are needed. The shader chooses the other two on the unit quad.
pub(super) fn corners(p: &Particle, layout: &TextureLayout) -> [f32; 4] {
    let orig = layout.orig;
    let trim = layout.trim.unwrap_or(orig);
    let x = layout.trim.map_or(0.0, |r| r.x) - p.anchor.x * orig.width;
    let y = layout.trim.map_or(0.0, |r| r.y) - p.anchor.y * orig.height;
    [
        x * p.scale.x,
        y * p.scale.y,
        (x + trim.width) * p.scale.x,
        (y + trim.height) * p.scale.y,
    ]
}

impl Buffers {
    fn new(properties: DynamicProperties, size: Point, source: TextureId) -> Self {
        let fixed = DynamicProperties {
            vertex: !properties.vertex,
            position: !properties.position,
            rotation: !properties.rotation,
            uvs: !properties.uvs,
            color: !properties.color,
        };
        let corners = [[1.0_f32, 0.0], [1.0, 1.0], [0.0, 0.0], [0.0, 1.0]];
        Self {
            properties,
            corners: Buffer::new(BufferUsage::Vertex, bytemuck::bytes_of(&corners).to_vec()),
            fixed: Stream::new(fixed),
            changing: Stream::new(properties),
            size,
            source,
            count: 0,
        }
    }

    fn draw(&self) -> Result<Payload, ParticleError> {
        let mut attributes = vec![Attribute {
            name: "aCorner".to_owned(),
            buffer: self.corners.clone(),
            format: VertexFormat::Float32x2,
            offset: 0,
            stride: 8,
            step: StepMode::Vertex,
        }];
        self.fixed.describe(&mut attributes);
        self.changing.describe(&mut attributes);
        let count = u32::try_from(self.count).map_err(|_| ParticleError::Size)?;
        let geometry = Geometry {
            label: "particles".to_owned(),
            attributes,
            topology: Topology::TriangleStrip,
            instance_count: Some(count),
            ..Geometry::default()
        };
        Ok(Payload::new(ParticleDraw {
            geometry,
            texture: self.source,
        }))
    }
}

impl ParticleContainer {
    pub(super) fn refresh(
        &mut self,
        textures: &TextureLibrary,
    ) -> Result<Option<Payload>, ParticleError> {
        let Some(first) = self.order.first() else {
            self.buffers = None;
            return Ok(None);
        };
        let source = self
            .texture
            .get_or_insert_with(|| self.entries[first.key].particle.texture.clone())
            .source();
        let Some(size) = textures.size(source) else {
            self.buffers = None;
            return Ok(None);
        };
        let props = self.dynamic_properties;
        if self
            .buffers
            .as_ref()
            .is_some_and(|b| b.properties != props || b.source != source)
        {
            self.buffers = None;
        }
        let buffers = self
            .buffers
            .get_or_insert_with(|| Buffers::new(props, size, source));
        let changed = buffers.count != self.order.len() || self.payload.is_none();
        if changed || self.dirty || buffers.size != size {
            buffers
                .fixed
                .fill(textures, source, &self.order, &self.entries)?;
            buffers.size = size;
        }
        buffers
            .changing
            .fill(textures, source, &self.order, &self.entries)?;
        buffers.count = self.order.len();
        if changed {
            Ok(Some(buffers.draw()?))
        } else {
            Ok(self.payload.clone())
        }
    }
}

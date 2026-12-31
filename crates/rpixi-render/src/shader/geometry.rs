//! Matches the attributes of a geometry with the inputs of a vertex shader.

use rpixi_core::bounds::Bounds;
use rpixi_core::interface::{Attribute, Geometry, StepMode, VertexFormat};

use super::wgsl::Member;
use crate::batch::vertex_format;

/// WebGL2 allows no more.
pub(super) const MAX_SLOTS: usize = 8;

/// The part of a pipeline that depends on the layout of the vertices.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub(super) struct VertexSlots(Vec<Slot>);

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct Slot {
    stride: u64,
    step: wgpu::VertexStepMode,
    attributes: Vec<wgpu::VertexAttribute>,
}

/// Which buffer belongs to a slot, and where it starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct SlotSource {
    /// Index of an attribute with this buffer.
    pub attribute: usize,
    pub offset: u64,
}

fn stride(attribute: &Attribute) -> u32 {
    match attribute.stride {
        // The smallest one that all backends accept.
        0 => attribute.format.size().next_multiple_of(4),
        stride => stride,
    }
}

impl VertexSlots {
    /// Finds the attribute for every input of the shader. Attributes that share a buffer share a slot if they are parts
    /// of the same vertices.
    pub fn update(
        &mut self,
        geometry: &Geometry,
        inputs: &[Member],
        sources: &mut Vec<SlotSource>,
    ) -> Result<(), String> {
        self.0.clear();
        sources.clear();
        for input in inputs {
            let mut attributes = (0..).zip(&geometry.attributes);
            let found = attributes.find(|(_, attribute)| attribute.name == input.name);
            let (Some((index, attribute)), Some(location)) = (found, input.location) else {
                return Err(format!("the geometry has no attribute `{}`", input.name));
            };
            let format = vertex_format(attribute.format)
                .ok_or_else(|| format!("unknown format {:?}", attribute.format))?;
            let stride = stride(attribute);
            // An offset can also lead to another part of the buffer that starts after all vertices.
            let mut within = attribute.offset % stride;
            if within + attribute.format.size() > stride {
                within = 0;
            }
            let source = SlotSource {
                attribute: index,
                offset: (attribute.offset - within).into(),
            };
            let step = match attribute.step {
                StepMode::Vertex => wgpu::VertexStepMode::Vertex,
                StepMode::Instance => wgpu::VertexStepMode::Instance,
            };
            let stride = u64::from(stride);
            let shared = self.0.iter().zip(&*sources).position(|(slot, other)| {
                let buffer = &geometry.attributes[other.attribute].buffer;
                (slot.stride, slot.step) == (stride, step)
                    && other.offset == source.offset
                    && buffer.id() == attribute.buffer.id()
            });
            let attribute = wgpu::VertexAttribute {
                format,
                offset: within.into(),
                shader_location: location,
            };
            if let Some(slot) = shared {
                self.0[slot].attributes.push(attribute);
            } else if self.0.len() < MAX_SLOTS {
                self.0.push(Slot {
                    stride,
                    step,
                    attributes: vec![attribute],
                });
                sources.push(source);
            } else {
                return Err(format!("more than {MAX_SLOTS} vertex buffers"));
            }
        }
        Ok(())
    }

    pub fn layouts(&self) -> Vec<Option<wgpu::VertexBufferLayout<'_>>> {
        let slots = self.0.iter().map(|slot| {
            Some(wgpu::VertexBufferLayout {
                array_stride: slot.stride,
                step_mode: slot.step,
                attributes: &slot.attributes,
            })
        });
        slots.collect()
    }
}

/// How many whole vertices or instances a buffer has for an attribute.
fn available(attribute: &Attribute) -> u32 {
    let length = attribute.buffer.read(<[u8]>::len) as u64;
    let (size, stride) = (u64::from(attribute.format.size()), stride(attribute));
    let first_end = u64::from(attribute.offset) + size;
    match length.checked_sub(first_end) {
        Some(rest) => (rest / u64::from(stride) + 1)
            .try_into()
            .unwrap_or(u32::MAX),
        None => 0,
    }
}

/// The number of vertices, given by the shortest attribute that is not for instances. 0 without attributes.
pub fn vertex_count(geometry: &Geometry) -> u32 {
    let attributes = geometry.attributes.iter();
    let vertices = attributes.filter(|attribute| attribute.step == StepMode::Vertex);
    vertices.map(available).min().unwrap_or(0)
}

/// What to draw: the range of indices, or vertices if there are none, and the number of instances. Parts that the
/// buffers do not have are cut off, because the GPU would reject the whole frame.
pub(super) fn draw_range(
    geometry: &Geometry,
    start: u32,
    count: Option<u32>,
) -> (std::ops::Range<u32>, u32) {
    let end = match &geometry.indices {
        Some(indices) => indices.read(|bytes| bytes.len() / 4) as u32,
        None if geometry.attributes.is_empty() => u32::MAX,
        None => vertex_count(geometry),
    };
    let wanted = count.or(geometry.count);
    let end = match wanted {
        Some(count) => end.min(start.saturating_add(count)),
        // Without attributes, only the shader knows how many there are.
        None if end == u32::MAX => start,
        None => end,
    };
    let attributes = geometry.attributes.iter();
    let instances = attributes
        .filter(|attribute| attribute.step == StepMode::Instance)
        .map(available)
        .min()
        .unwrap_or(u32::MAX);
    let instances = instances.min(geometry.instance_count.unwrap_or(1));
    (start.min(end)..end, instances)
}

/// The bounds of the points in an attribute with two or more `f32`. All zero if there is no such attribute.
///
/// Ported from PixiJS v8.24.0 src/rendering/renderers/shared/geometry/utils/getGeometryBounds.ts (MIT, see
/// THIRD_PARTY_NOTICES.md).
pub fn geometry_bounds(geometry: &Geometry, name: &str) -> Bounds {
    let mut attributes = geometry.attributes.iter();
    let is_point = |format| {
        matches!(
            format,
            VertexFormat::Float32x2 | VertexFormat::Float32x3 | VertexFormat::Float32x4
        )
    };
    let attribute = attributes.find(|attribute| attribute.name == name);
    let Some(attribute) = attribute.filter(|attribute| is_point(attribute.format)) else {
        return Bounds::new(0.0, 0.0, 0.0, 0.0);
    };
    let mut bounds = Bounds::default();
    attribute.buffer.read(|bytes| {
        let points = bytes.get(attribute.offset as usize..).unwrap_or_default();
        for point in points.chunks(stride(attribute) as usize) {
            if let Some((point, _)) = point.split_first_chunk::<8>() {
                let [x, y]: [f32; 2] = bytemuck::pod_read_unaligned(point);
                bounds.min_x = bounds.min_x.min(x);
                bounds.min_y = bounds.min_y.min(y);
                bounds.max_x = bounds.max_x.max(x);
                bounds.max_y = bounds.max_y.max(y);
            }
        }
    });
    bounds
}

/// Ported from PixiJS v8.24.0 src/rendering/renderers/__tests__/{Geometry,GeometryIndexCount}.test.ts and
/// src/rendering/renderers/shared/geometry/utils/__tests__/getGeometryBounds.test.ts.
#[cfg(test)]
mod tests {
    use rpixi_core::interface::{Buffer, BufferUsage};

    use super::*;

    fn bytes(values: &[f32]) -> Vec<u8> {
        bytemuck::cast_slice(values).to_vec()
    }

    fn points(name: &str, values: &[f32]) -> Attribute {
        Attribute {
            name: name.to_owned(),
            buffer: Buffer::new(BufferUsage::Vertex, bytes(values)),
            format: VertexFormat::Float32x2,
            stride: 8,
            offset: 0,
            step: StepMode::Vertex,
        }
    }

    fn per_instance(attribute: Attribute) -> Attribute {
        Attribute {
            step: StepMode::Instance,
            ..attribute
        }
    }

    fn geometry(attributes: impl Into<Vec<Attribute>>) -> Geometry {
        Geometry {
            attributes: attributes.into(),
            ..Geometry::default()
        }
    }

    const SQUARE: [f32; 8] = [0.0, 0.0, 1.0, 0.0, 1.0, 1.0, 0.0, 1.0];

    #[test]
    fn vertices_are_counted() {
        let positions = points("aPosition", &SQUARE[..6]);
        let buffer = positions.buffer.clone();
        let mut shape = geometry([positions]);
        assert_eq!(vertex_count(&shape), 3);
        buffer.replace(bytes(&SQUARE)).unwrap();
        assert_eq!(vertex_count(&shape), 4);
        // All attributes need enough data.
        shape.attributes.push(points("aUV", &SQUARE[..4]));
        assert_eq!(vertex_count(&shape), 2);
    }

    #[test]
    fn instances_are_no_vertices() {
        let offsets = || per_instance(points("aOffset", &[10.0, 20.0, 30.0, 40.0, 50.0, 60.0]));
        assert_eq!(vertex_count(&geometry([offsets()])), 0);
        let both = geometry([offsets(), points("aPosition", &SQUARE)]);
        assert_eq!(vertex_count(&both), 4);
        assert_eq!(vertex_count(&Geometry::default()), 0);
    }

    #[test]
    fn broken_layouts_have_no_vertices() {
        for (stride, offset, expected) in [
            (0, 0, 4),
            (16, 0, 2),
            (16, 8, 2),
            (16, 24, 1),
            (8, 25, 0),
            (1, 0, 25),
            (u32::MAX, 0, 1),
            (u32::MAX, u32::MAX, 0),
        ] {
            let attribute = Attribute {
                stride,
                offset,
                ..points("aPosition", &SQUARE)
            };
            let shape = geometry([attribute]);
            assert_eq!(vertex_count(&shape), expected, "{stride} {offset}");
            geometry_bounds(&shape, "aPosition");
        }
    }

    #[test]
    fn bounds_follow_the_buffer() {
        let corners = |size: f32| {
            let corners = [-size, -size, size, -size, size, size, -size, size];
            bytes(&corners)
        };
        let positions = points("aPosition", &[]);
        let buffer = positions.buffer.clone();
        let shape = geometry([positions]);
        for size in [5.0, 10.0] {
            buffer.replace(corners(size)).unwrap();
            let expected = Bounds::new(-size, -size, size, size);
            assert_eq!(geometry_bounds(&shape, "aPosition"), expected);
        }
    }

    #[test]
    fn bounds_of_one_attribute() {
        let shape = geometry([points("aPosition", &[1.0, 2.0, 3.0, 2.0])]);
        let expected = Bounds::new(1.0, 2.0, 3.0, 2.0);
        assert_eq!(geometry_bounds(&shape, "aPosition"), expected);
        let nothing = Bounds::new(0.0, 0.0, 0.0, 0.0);
        assert_eq!(geometry_bounds(&shape, "aPositionMissing"), nothing);
    }

    #[test]
    fn the_call_decides_before_the_geometry() {
        let order: Vec<u8> = [0_u32, 1, 2, 0, 2, 3, 0, 1, 2, 0, 2, 3]
            .iter()
            .flat_map(|index| index.to_ne_bytes())
            .collect();
        let mut shape = geometry([points("aPosition", &SQUARE)]);
        shape.indices = Some(Buffer::new(BufferUsage::Index, order));
        assert_eq!(draw_range(&shape, 0, None), (0..12, 1));
        shape.count = Some(6);
        assert_eq!(draw_range(&shape, 0, None), (0..6, 1));
        assert_eq!(draw_range(&shape, 3, None), (3..9, 1));
        assert_eq!(draw_range(&shape, 0, Some(3)), (0..3, 1));
        // The buffers have no more than this.
        assert_eq!(draw_range(&shape, 6, Some(u32::MAX)), (6..12, 1));
        assert_eq!(draw_range(&shape, 20, None), (12..12, 1));
        shape.indices = None;
        shape.count = None;
        assert_eq!(draw_range(&shape, 0, None), (0..4, 1));
        let offsets = per_instance(points("aOffset", &SQUARE[..4]));
        shape.attributes.push(offsets);
        shape.instance_count = Some(5);
        assert_eq!(draw_range(&shape, 0, None), (0..4, 2));
    }
}

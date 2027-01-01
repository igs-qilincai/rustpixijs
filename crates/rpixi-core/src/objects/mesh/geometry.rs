//! Geometry shared between the mesh view and the shader pipeline.

use crate::bounds::Bounds;
use crate::interface::{Attribute, BufferUsage, Geometry, StepMode, VertexFormat};

/// Byte stride with the same alignment as the vertex buffer layout.
pub fn attribute_stride(attribute: &Attribute) -> u32 {
    match attribute.stride {
        // The smallest one that all backends accept.
        0 => attribute.format.size().next_multiple_of(4),
        stride => stride,
    }
}

/// How many whole vertices or instances a buffer has for an attribute.
fn available(attribute: &Attribute) -> u32 {
    let length = attribute.buffer.read(<[u8]>::len) as u64;
    let (size, stride) = (
        u64::from(attribute.format.size()),
        attribute_stride(attribute),
    );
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

/// The device uses the WebGL2 limits on all three backends. Array strides are in
/// whole words. Two-byte attributes may start on half-word boundaries.
pub(super) fn valid_layout(geometry: &Geometry) -> bool {
    geometry
        .indices
        .as_ref()
        .is_none_or(|buffer| buffer.usage() == BufferUsage::Index)
        && geometry.attributes.iter().all(|attribute| {
            let size = attribute.format.size();
            let stride = attribute_stride(attribute);
            attribute.buffer.usage() == BufferUsage::Vertex
                && (size..=255).contains(&stride)
                && stride.is_multiple_of(4)
                && attribute.offset.is_multiple_of(size.min(4))
        })
}

/// What to draw: the range of indices, or vertices if there are none, and the number of instances. Parts that the
/// buffers do not have are cut off. A buffer with the wrong usage or an invalid layout skips the draw,
/// because the GPU would reject the whole frame.
pub fn draw_range(
    geometry: &Geometry,
    start: u32,
    count: Option<u32>,
) -> (std::ops::Range<u32>, u32) {
    if !valid_layout(geometry) {
        return (0..0, 0);
    }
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
        for point in points.chunks(attribute_stride(attribute) as usize) {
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

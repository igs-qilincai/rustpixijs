//! Traversal of the triangles the GPU draws, including strips and primitive restart.

use std::ops::Range;

use super::{attribute_stride, draw_range, vertex_count};
use crate::interface::{Attribute, Geometry, StepMode, Topology, VertexFormat};
use crate::math::Point;

/// Indices or vertex numbers in the order of the draw.
fn with_indices<T>(
    geometry: &Geometry,
    range: Range<u32>,
    read: impl FnOnce(&mut dyn Iterator<Item = u32>) -> T,
) -> T {
    if let Some(indices) = &geometry.indices {
        indices.read(|bytes| {
            let (words, _) = bytes.as_chunks::<4>();
            let indices = &words[range.start as usize..range.end as usize];
            read(&mut indices.iter().copied().map(u32::from_ne_bytes))
        })
    } else {
        read(&mut range.into_iter())
    }
}

/// Reject a bad draw as a whole, even if some of its triangles would have been usable.
pub(super) fn range(geometry: &Geometry, start: u32, count: Option<u32>) -> Option<Range<u32>> {
    let (range, instances) = draw_range(geometry, start, count);
    if instances == 0 || range.is_empty() {
        return None;
    }
    if geometry.indices.is_some()
        && geometry
            .attributes
            .iter()
            .any(|a| a.step == StepMode::Vertex)
    {
        let vertices = vertex_count(geometry);
        let strip = matches!(
            geometry.topology,
            Topology::TriangleStrip | Topology::LineStrip
        );
        let valid = with_indices(geometry, range.clone(), |order| {
            for index in order {
                if index >= vertices && !(strip && index == u32::MAX) {
                    return false;
                }
            }
            true
        });
        if !valid {
            return None;
        }
    }
    Some(range)
}

/// Stops as soon as the visitor finds a hit.
pub(super) fn triangles(
    geometry: &Geometry,
    range: Range<u32>,
    mut visit: impl FnMut([u32; 3]) -> bool,
) -> bool {
    let strip = match geometry.topology {
        Topology::TriangleList => false,
        Topology::TriangleStrip => true,
        _ => return false,
    };
    with_indices(geometry, range, |order| {
        let (mut a, mut b) = (0, 0);
        let mut length = 0;
        for c in order {
            if strip && c == u32::MAX {
                length = 0;
                continue;
            }
            if length >= 2 {
                let face = if length % 2 == 0 {
                    [a, b, c]
                } else {
                    [b, a, c]
                };
                if visit(face) {
                    return true;
                }
            }
            (a, b) = (b, c);
            length = if strip && length == 3 {
                2
            } else if !strip && length == 2 {
                0
            } else {
                length + 1
            };
        }
        false
    })
}

pub(super) fn attribute<'a>(geometry: &'a Geometry, name: &str) -> Option<&'a Attribute> {
    geometry
        .attributes
        .iter()
        .find(|a| a.name == name && a.step == StepMode::Vertex)
}

/// The range was checked against the shortest attribute by `range`.
pub(super) fn point(attribute: &Attribute, bytes: &[u8], index: u32) -> [f32; 2] {
    let start = attribute.offset as usize + index as usize * attribute_stride(attribute) as usize;
    bytemuck::pod_read_unaligned(&bytes[start..start + 8])
}

/// Works in either winding. Collapsed triangles have no area and cannot be hit.
fn inside([a, b, c]: [[f32; 2]; 3], p: Point) -> bool {
    let cross = |[ax, ay]: [f32; 2], [bx, by]: [f32; 2], [x, y]: [f32; 2]| {
        (f64::from(bx) - f64::from(ax)) * (f64::from(y) - f64::from(ay))
            - (f64::from(by) - f64::from(ay)) * (f64::from(x) - f64::from(ax))
    };
    let area = cross(a, b, c);
    if !area.is_finite() || area == 0.0 {
        return false;
    }
    let p = [p.x, p.y];
    let edges = [cross(a, b, p), cross(b, c, p), cross(c, a, p)];
    edges.iter().all(|edge| *edge >= 0.0) || edges.iter().all(|edge| *edge <= 0.0)
}

/// Tests the local triangle surface before a vertex shader deforms it.
pub(super) fn contains(geometry: &Geometry, start: u32, count: Option<u32>, p: Point) -> bool {
    let Some(position) = attribute(geometry, "aPosition") else {
        return false;
    };
    if !matches!(
        position.format,
        VertexFormat::Float32x2 | VertexFormat::Float32x3 | VertexFormat::Float32x4
    ) {
        return false;
    }
    let Some(range) = range(geometry, start, count) else {
        return false;
    };
    position.buffer.read(|bytes| {
        triangles(geometry, range, |face| {
            inside(face.map(|i| point(position, bytes, i)), p)
        })
    })
}

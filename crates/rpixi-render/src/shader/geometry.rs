//! Matches the attributes of a geometry with the inputs of a vertex shader.

use rpixi_core::interface::{Geometry, StepMode};
use rpixi_core::objects::mesh::attribute_stride;
pub(super) use rpixi_core::objects::mesh::draw_range;
pub use rpixi_core::objects::mesh::{geometry_bounds, vertex_count};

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
            let Some(location) = input.location else {
                return Err(format!(
                    "cannot resolve vertex input `{}`, use literal locations and shorter aliases",
                    input.name
                ));
            };
            let Some((index, attribute)) = found else {
                return Err(format!("the geometry has no attribute `{}`", input.name));
            };
            let format = vertex_format(attribute.format)
                .ok_or_else(|| format!("unknown format {:?}", attribute.format))?;
            let stride = attribute_stride(attribute);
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

/// Ported from PixiJS v8.24.0 src/rendering/renderers/__tests__/{Geometry,GeometryIndexCount}.test.ts and
/// src/rendering/renderers/shared/geometry/utils/__tests__/getGeometryBounds.test.ts.
#[cfg(test)]
mod tests {
    use rpixi_core::bounds::Bounds;
    use rpixi_core::interface::{Attribute, Buffer, BufferUsage, VertexFormat};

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

    // Ported from PixiJS v8.24.0 src/rendering/renderers/gl/shader/program/__tests__/glEnsureAttributes.test.ts.
    #[test]
    fn vertex_layouts_use_only_the_named_inputs_and_their_explicit_formats() {
        let source = "
            @vertex fn both(@location(0) a:vec4f, @location(1) b:vec2f) -> @builtin(position) vec4f { return a; }
            @vertex fn one(@location(0) a:vec4f) -> @builtin(position) vec4f { return a; }
            @vertex fn missing(@location(0) c:vec4f) -> @builtin(position) vec4f { return c; }
        ";
        let declared = crate::shader::wgsl::Declarations::parse(source);
        let inputs = |entry| {
            declared
                .inputs(entry)
                .into_iter()
                .cloned()
                .collect::<Vec<_>>()
        };
        let mut slots = VertexSlots::default();
        let mut sources = Vec::new();
        let a = Attribute {
            format: VertexFormat::Float32x4,
            stride: 0,
            ..points("a", &SQUARE)
        };
        let b = Attribute {
            stride: 0,
            ..points("b", &SQUARE)
        };
        let separate = geometry([a.clone(), b.clone()]);
        slots
            .update(&separate, &inputs("both"), &mut sources)
            .unwrap();
        assert_eq!(slots.0.len(), 2);
        for (slot, (stride, format)) in slots.0.iter().zip([
            (16, wgpu::VertexFormat::Float32x4),
            (8, wgpu::VertexFormat::Float32x2),
        ]) {
            assert_eq!(slot.stride, stride);
            assert_eq!(slot.attributes[0].format, format);
            assert_eq!(slot.attributes[0].offset, 0);
        }
        let shared = geometry([
            Attribute {
                stride: 24,
                ..a.clone()
            },
            Attribute {
                buffer: a.buffer,
                stride: 24,
                offset: 16,
                ..b
            },
        ]);
        slots
            .update(&shared, &inputs("both"), &mut sources)
            .unwrap();
        assert_eq!(slots.0.len(), 1);
        assert_eq!(slots.0[0].stride, 24);
        assert_eq!(slots.0[0].attributes[1].offset, 16);
        slots.update(&shared, &inputs("one"), &mut sources).unwrap();
        assert_eq!(slots.0[0].attributes.len(), 1);
        let error = slots
            .update(&shared, &inputs("missing"), &mut sources)
            .unwrap_err();
        assert!(error.contains("attribute `c`"), "{error}");
    }

    #[test]
    fn a_zero_stride_aligns_small_vertex_formats_to_four_bytes() {
        use VertexFormat::{Sint8x2, Snorm8x2, Uint8x2, Unorm8x2};
        for format in [Uint8x2, Sint8x2, Unorm8x2, Snorm8x2] {
            let mut attribute = Attribute {
                format,
                stride: 0,
                ..points("a", &SQUARE)
            };
            assert_eq!(format.size(), 2);
            assert_eq!(attribute_stride(&attribute), 4);
            attribute.stride = 12;
            assert_eq!(attribute_stride(&attribute), 12);
        }
    }

    #[test]
    fn computed_vertex_locations_do_not_drop_an_input() {
        let source = "
            const CHANNEL = 1;
            struct Data { @location(1u << 1u) a:vec2f }
            alias Input = Data;
            @vertex fn indirect(data:Input) -> @builtin(position) vec4f { return vec4f(data.a,0.,1.); }
            @vertex fn direct(@location(CHANNEL) a:vec2f) -> @builtin(position) vec4f { return vec4f(a,0.,1.); }
        ";
        naga::front::wgsl::parse_str(source).unwrap();
        let declared = crate::shader::wgsl::Declarations::parse(source);
        let shape = geometry([points("a", &SQUARE)]);
        for entry in ["direct", "indirect"] {
            let inputs = declared
                .inputs(entry)
                .into_iter()
                .cloned()
                .collect::<Vec<_>>();
            let error = VertexSlots::default()
                .update(&shape, &inputs, &mut Vec::new())
                .unwrap_err();
            assert!(error.contains("literal locations"), "{error}");
        }
    }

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

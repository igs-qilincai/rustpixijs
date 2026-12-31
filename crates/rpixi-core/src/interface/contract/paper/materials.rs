//! Vertex formats besides the default one.

use bytemuck::{Pod, Zeroable, cast, cast_slice, pod_read_unaligned};

use crate::interface::testing::FrameBuilder;
use crate::interface::{
    BatchMaterial, BatchPlacement, ElementColor, ElementDesc, ElementKey, ElementRef, GeometryRef,
    MaterialId, NodeState, VertexFormat, VertexLayout,
};
use crate::math::{Matrix, Point};
use crate::shapes::Rectangle;

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

/// Position, texture coordinates, straight color and texture index, as in the default material.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Common {
    position: [f32; 2],
    uv: [f32; 2],
    color: [u8; 4],
    texture_slot: u32,
}

impl Common {
    fn new(element: &ElementRef<'_>, vertex: usize, place: &BatchPlacement) -> Option<Self> {
        let ([x, y], uv) = element.geometry.vertex(vertex)?;
        let mut position = element.node.transform.apply(Point::new(x, y));
        if place.round_pixels {
            position = Point::new(position.x.round(), position.y.round());
        }
        let color = element.color.at(vertex);
        let [red, green, blue] = element.node.tint.map(f32::from);
        let factors = [red, green, blue, place.alpha * 255.0];
        Some(Self {
            position: [position.x, position.y],
            uv,
            color: std::array::from_fn(|channel| (color[channel] * factors[channel]) as u8),
            texture_slot: place.texture_slot.into(),
        })
    }
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct TwoColorVertex {
    common: Common,
    dark: [u8; 4],
}

/// Two-color tinting for Spine.
struct TwoColor;

impl BatchMaterial for TwoColor {
    fn id(&self) -> MaterialId {
        MaterialId::TWO_COLOR
    }

    fn layout(&self) -> VertexLayout {
        VertexLayout {
            attributes: vec![
                VertexFormat::Float32x2,
                VertexFormat::Float32x2,
                VertexFormat::Unorm8x4,
                VertexFormat::Uint32,
                VertexFormat::Unorm8x4,
            ],
        }
    }

    fn extra_stride(&self) -> usize {
        4
    }

    fn wgsl(&self, max_textures: usize) -> String {
        format!("// {max_textures} textures")
    }

    fn pack(&self, element: &ElementRef<'_>, placement: &BatchPlacement, out: &mut [u8]) {
        let (vertices, _) = out.as_chunks_mut::<{ size_of::<TwoColorVertex>() }>();
        let (dark, _) = element.extras.as_chunks::<4>();
        for (index, (vertex, &dark)) in vertices.iter_mut().zip(dark).enumerate() {
            if let Some(common) = Common::new(element, index, placement) {
                *vertex = cast(TwoColorVertex { common, dark });
            }
        }
    }
}

/// Smooth lines have directions that turn and scale with the node, but do not move with it.
struct SmoothLine;

impl BatchMaterial for SmoothLine {
    fn id(&self) -> MaterialId {
        MaterialId("smooth-line")
    }

    fn layout(&self) -> VertexLayout {
        VertexLayout {
            attributes: vec![VertexFormat::Float32x2; 2],
        }
    }

    fn extra_stride(&self) -> usize {
        8
    }

    fn wgsl(&self, _max_textures: usize) -> String {
        String::new()
    }

    fn pack(&self, element: &ElementRef<'_>, _placement: &BatchPlacement, out: &mut [u8]) {
        let transform = element.node.transform;
        let Matrix { a, b, c, d, .. } = transform;
        let (vertices, _) = out.as_chunks_mut::<16>();
        let (directions, _) = element.extras.as_chunks::<8>();
        for (index, (vertex, direction)) in vertices.iter_mut().zip(directions).enumerate() {
            if let Some(([x, y], _)) = element.geometry.vertex(index) {
                let position = transform.apply(Point::new(x, y));
                let [x, y]: [f32; 2] = cast(*direction);
                let turned = [a * x + c * y, b * x + d * y];
                *vertex = cast([position.x, position.y, turned[0], turned[1]]);
            }
        }
    }
}

const PLACEMENT: BatchPlacement = BatchPlacement {
    texture_slot: 3,
    alpha: 0.5,
    round_pixels: true,
};

/// Packs one square the way a renderer does it.
fn pack(material: &dyn BatchMaterial, state: NodeState, extras: &[u8]) -> Vec<u8> {
    let mut builder = FrameBuilder::new();
    let geometry = GeometryRef::Quad {
        rect: Rectangle::new(0.25, 0.0, 1.0, 1.0),
        uvs: [[0.0; 2]; 4],
    };
    let desc = ElementDesc {
        color: ElementColor::Uniform([1.0, 0.0, 0.0, 1.0]),
        material: material.id(),
        extras,
        ..ElementDesc::new(ElementKey(0), geometry)
    };
    let node = NodeState {
        node: builder.node().node,
        ..state
    };
    let errors = builder.write(builder.root(), |writer| {
        writer.begin_node(node);
        writer.element(&desc)
    });
    assert_eq!(errors, []);
    let frame = builder.frame();
    let set = &frame.groups.get(frame.root).unwrap().instructions;
    let element = set.element(0).unwrap();
    let vertices = element.geometry.vertex_count();
    assert_eq!(element.extras.len(), vertices * material.extra_stride());
    let mut out = vec![0; vertices * material.layout().stride()];
    material.pack(&element, &PLACEMENT, &mut out);
    out
}

fn state(transform: Matrix) -> NodeState {
    NodeState {
        transform,
        ..NodeState::new(Default::default())
    }
}

#[test]
fn a_material_adds_a_second_color_to_the_vertex() {
    let vertices = pack(
        &TwoColor,
        state(Matrix::new(1.0, 0.0, 0.0, 1.0, 10.0, 0.0)),
        &[1, 2, 3, 0].repeat(4),
    );
    let first = &vertices[..28];
    assert_eq!(first[..4], 10.0_f32.to_le_bytes());
    assert_eq!(first[16..20], [255, 0, 0, 127]);
    assert_eq!(first[20..24], [3, 0, 0, 0]);
    assert_eq!(first[24..], [1, 2, 3, 0]);
}

#[test]
fn a_material_decides_how_the_transform_applies() {
    let extras = [1.0_f32, 0.0].repeat(4);
    // Turned by 90 degrees and moved.
    let vertices = pack(
        &SmoothLine,
        state(Matrix::new(0.0, 1.0, -1.0, 0.0, 7.0, 0.0)),
        cast_slice(&extras),
    );
    let first: [f32; 4] = pod_read_unaligned(&vertices[..16]);
    assert_eq!(first, [7.0, 0.25, 0.0, 1.0]);
}

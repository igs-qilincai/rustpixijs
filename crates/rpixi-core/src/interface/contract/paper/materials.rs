//! Vertex formats besides the default one.

use crate::interface::testing::FrameBuilder;
use crate::interface::{
    BatchMaterial, BatchPlacement, ElementColor, ElementDesc, ElementKey, ElementRef, GeometryRef,
    MaterialId, NodeState, VertexFormat, VertexLayout,
};
use crate::math::{Matrix, Point};
use crate::shapes::Rectangle;

fn push_floats(out: &mut Vec<u8>, floats: &[f32]) {
    out.extend(floats.iter().flat_map(|value| value.to_le_bytes()));
}

/// Position, texture coordinates, premultiplied color and texture index, as in the default material.
fn push_common(element: &ElementRef<'_>, vertex: usize, place: &BatchPlacement, out: &mut Vec<u8>) {
    let Some(([x, y], uv)) = element.geometry.vertex(vertex) else {
        return;
    };
    let mut position = element.node.transform.apply(Point::new(x, y));
    if place.round_pixels {
        position = Point::new(position.x.round(), position.y.round());
    }
    push_floats(out, &[position.x, position.y, uv[0], uv[1]]);
    let color = element.color.at(vertex);
    let alpha = color[3] * place.alpha;
    let tint = element.node.tint.map(f32::from);
    out.extend((0..3).map(|channel| (color[channel] * alpha * tint[channel]) as u8));
    out.push((alpha * 255.0) as u8);
    out.extend(u32::from(place.texture_slot).to_le_bytes());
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

    fn pack(&self, element: &ElementRef<'_>, placement: &BatchPlacement, out: &mut Vec<u8>) {
        for (vertex, dark) in element.extras.as_chunks::<4>().0.iter().enumerate() {
            push_common(element, vertex, placement, out);
            out.extend(dark);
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

    fn pack(&self, element: &ElementRef<'_>, _placement: &BatchPlacement, out: &mut Vec<u8>) {
        let Matrix { a, b, c, d, .. } = element.node.transform;
        let (directions, _) = element.extras.as_chunks::<4>();
        let directions: Vec<_> = directions.iter().map(|v| f32::from_le_bytes(*v)).collect();
        for (vertex, &[x, y]) in directions.as_chunks::<2>().0.iter().enumerate() {
            let Some((position, _)) = element.geometry.vertex(vertex) else {
                return;
            };
            let position = Point::new(position[0], position[1]);
            let position = element.node.transform.apply(position);
            let direction = [a * x + c * y, b * x + d * y];
            push_floats(out, &[position.x, position.y, direction[0], direction[1]]);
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
    let mut out = Vec::new();
    material.pack(&element, &PLACEMENT, &mut out);
    assert_eq!(out.len(), vertices * material.layout().stride());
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
    assert_eq!(first[16..20], [127, 0, 0, 127]);
    assert_eq!(first[20..24], [3, 0, 0, 0]);
    assert_eq!(first[24..], [1, 2, 3, 0]);
}

#[test]
fn a_material_decides_how_the_transform_applies() {
    let mut extras = Vec::new();
    push_floats(&mut extras, &[1.0, 0.0].repeat(4));
    // Turned by 90 degrees and moved.
    let vertices = pack(
        &SmoothLine,
        state(Matrix::new(0.0, 1.0, -1.0, 0.0, 7.0, 0.0)),
        &extras,
    );
    let mut expected = Vec::new();
    push_floats(&mut expected, &[7.0, 0.25, 0.0, 1.0]);
    assert_eq!(vertices[..16], expected);
}

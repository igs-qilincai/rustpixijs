// Ported from PixiJS v8.24.0 src/scene/text/sdfShader (SdfShader.ts, shader-bits/localUniformMSDFBit.ts and
// shader-bits/mSDFBit.ts) and src/scene/text-bitmap/AbstractBitmapTextPipe.ts (MIT, see THIRD_PARTY_NOTICES.md).

//! The material for glyphs whose texture is a distance field. All other text is drawn with the default one.

use rpixi_core::interface::{
    BatchMaterial, BatchPlacement, ElementRef, MaterialId, VertexFormat, VertexLayout,
};
use rpixi_core::math::Matrix;

use crate::registry::Extensions;
use crate::shader::batch_prelude;

mod copy;

pub use copy::copy_texture;

pub(crate) fn register(extensions: &mut Extensions) {
    extensions.add_material(DistanceFieldMaterial);
}

/// Draws [`MaterialId::DISTANCE_FIELD`]. Every renderer has it.
#[derive(Clone, Copy, Debug)]
pub struct DistanceFieldMaterial;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Vertex {
    position: [f32; 2],
    uv: [f32; 2],
    color: [u8; 4],
    round_pixels: u16,
    slot: u16,
    /// Width of the distance range in pixels.
    distance: f32,
}

impl BatchMaterial for DistanceFieldMaterial {
    fn id(&self) -> MaterialId {
        MaterialId::DISTANCE_FIELD
    }

    fn layout(&self) -> VertexLayout {
        VertexLayout {
            attributes: vec![
                VertexFormat::Float32x2,
                VertexFormat::Float32x2,
                VertexFormat::Unorm8x4,
                VertexFormat::Uint16x2,
                VertexFormat::Float32,
            ],
        }
    }

    fn extra_stride(&self) -> usize {
        size_of::<f32>()
    }

    fn wgsl(&self, max_textures: usize) -> String {
        batch_prelude(max_textures) + include_str!("distance_field.wgsl")
    }

    fn pack(&self, element: &ElementRef<'_>, placement: &BatchPlacement, out: &mut [u8]) {
        let node = element.node;
        let Matrix { a, b, c, d, tx, ty } = node.transform;
        // As upstream, this leaves out the transform of the render group and the resolution.
        let scale = (a.hypot(b) + c.hypot(d)) / 2.0;
        let (vertices, _) = out.as_chunks_mut::<{ size_of::<Vertex>() }>();
        let (extras, _) = element.extras.as_chunks::<4>();
        for (index, (out, distance)) in vertices.iter_mut().zip(extras).enumerate() {
            let Some(([x, y], uv)) = element.geometry.vertex(index) else {
                return;
            };
            let vertex = Vertex {
                position: [a * x + c * y + tx, b * x + d * y + ty],
                uv,
                color: crate::graphics::color_bytes(
                    element.color.at(index),
                    node.tint,
                    placement.alpha,
                ),
                round_pixels: placement.round_pixels.into(),
                slot: placement.texture_slot,
                distance: f32::from_ne_bytes(*distance) * scale,
            };
            out.copy_from_slice(bytemuck::bytes_of(&vertex));
        }
    }
}

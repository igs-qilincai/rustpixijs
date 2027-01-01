// Ported from the Spine Runtimes 4.3.17 spine-ts/spine-pixi-v8/src/darktint (DarkTintBatcher.ts, DarkTintBatchGeometry.ts
// and darkTintBit.ts), see LICENSE.

use rpixi_core::interface::{
    BatchMaterial, BatchPlacement, ElementRef, MaterialId, VertexFormat, VertexLayout,
};
use rpixi_core::math::Matrix;
use rpixi_render::registry::Extensions;
use rpixi_render::shader::batch_prelude;

/// Adds what a renderer needs for skeletons with two-color tinting. Without it, it leaves those out.
pub fn register(extensions: &mut Extensions) {
    extensions.add_material(TwoColorMaterial);
}

/// Draws [`MaterialId::TWO_COLOR`]: white texels take the color of the element, black ones the color in its extra data,
/// and those between something between.
///
/// The tint of the node only applies to the first color. The alpha of the second one has no meaning.
#[derive(Clone, Copy, Debug)]
pub struct TwoColorMaterial;

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
struct Vertex {
    position: [f32; 2],
    uv: [f32; 2],
    light: [u8; 4],
    dark: [u8; 4],
    round_pixels: u16,
    slot: u16,
}

impl BatchMaterial for TwoColorMaterial {
    fn id(&self) -> MaterialId {
        MaterialId::TWO_COLOR
    }

    fn layout(&self) -> VertexLayout {
        VertexLayout {
            attributes: vec![
                VertexFormat::Float32x2,
                VertexFormat::Float32x2,
                VertexFormat::Unorm8x4,
                VertexFormat::Unorm8x4,
                VertexFormat::Uint16x2,
            ],
        }
    }

    fn extra_stride(&self) -> usize {
        4
    }

    fn wgsl(&self, max_textures: usize) -> String {
        batch_prelude(max_textures) + include_str!("two_color.wgsl")
    }

    fn pack(&self, element: &ElementRef<'_>, placement: &BatchPlacement, out: &mut [u8]) {
        let node = element.node;
        let Matrix { a, b, c, d, tx, ty } = node.transform;
        let (vertices, _) = out.as_chunks_mut::<{ size_of::<Vertex>() }>();
        let (extras, _) = element.extras.as_chunks::<4>();
        for (index, (out, dark)) in vertices.iter_mut().zip(extras).enumerate() {
            let Some(([x, y], uv)) = element.geometry.vertex(index) else {
                return;
            };
            let [red, green, blue, alpha] = element.color.at(index);
            let tint = node.tint.map(f32::from);
            let vertex = Vertex {
                position: [a * x + c * y + tx, b * x + d * y + ty],
                uv,
                // Cuts off the fraction, as the default material and upstream.
                light: [
                    (red * tint[0]) as u8,
                    (green * tint[1]) as u8,
                    (blue * tint[2]) as u8,
                    (alpha * placement.alpha * 255.0) as u8,
                ],
                dark: *dark,
                round_pixels: placement.round_pixels.into(),
                slot: placement.texture_slot,
            };
            out.copy_from_slice(bytemuck::bytes_of(&vertex));
        }
    }
}

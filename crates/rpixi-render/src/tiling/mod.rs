// Ported from PixiJS v8.24.0 src/scene/sprite-tiling/shader/tilingBit.ts
// (MIT, see THIRD_PARTY_NOTICES.md).

//! Whole images use the default material. Sub-frames wrap and clamp within the atlas.

use rpixi_core::interface::{
    BatchMaterial, BatchPlacement, ElementRef, MaterialId, VertexFormat, VertexLayout,
};
use rpixi_core::math::Matrix;
use rpixi_core::objects::tiling::ATLAS_MATERIAL;

use crate::gpu::Gpu;
use crate::registry::Extensions;
use crate::shader::batch_prelude;

pub(crate) fn register(extensions: &mut Extensions, gpu: &Gpu) {
    extensions.add_material(AtlasMaterial {
        gl: gpu.backends() == wgpu::Backends::GL,
    });
}

struct AtlasMaterial {
    gl: bool,
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Vertex {
    position: [f32; 2],
    uv: [f32; 2],
    color: [u8; 4],
    round_pixels: u16,
    slot: u16,
    atlas: [f32; 12],
}

impl BatchMaterial for AtlasMaterial {
    fn id(&self) -> MaterialId {
        ATLAS_MATERIAL
    }

    fn layout(&self) -> VertexLayout {
        VertexLayout {
            attributes: vec![
                VertexFormat::Float32x2,
                VertexFormat::Float32x2,
                VertexFormat::Unorm8x4,
                VertexFormat::Uint16x2,
                VertexFormat::Float32x4,
                VertexFormat::Float32x4,
                VertexFormat::Float32x4,
            ],
        }
    }

    fn extra_stride(&self) -> usize {
        size_of::<[f32; 12]>()
    }

    fn wgsl(&self, max_textures: usize) -> String {
        let mut source = batch_prelude(max_textures);
        // In v8.24.0 the GLSL and WGSL versions apply the mip bias on opposite sides of
        // the same test. Desktop follows the WebGPU version.
        source.push_str(if self.gl {
            "const biasInside = false;\n"
        } else {
            "const biasInside = true;\n"
        });
        source.push_str(include_str!("atlas.wgsl"));
        source
    }

    fn pack(&self, element: &ElementRef<'_>, placement: &BatchPlacement, out: &mut [u8]) {
        let node = element.node;
        let Matrix { a, b, c, d, tx, ty } = node.transform;
        let (vertices, _) = out.as_chunks_mut::<{ size_of::<Vertex>() }>();
        let matrices = element.extras.chunks_exact(self.extra_stride());
        for (index, (dst, matrix)) in vertices.iter_mut().zip(matrices).enumerate() {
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
                atlas: bytemuck::pod_read_unaligned(matrix),
            };
            dst.copy_from_slice(bytemuck::bytes_of(&vertex));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use naga::valid::{Capabilities, ValidationFlags, Validator};

    #[test]
    fn atlas_material_validates_on_both_bias_paths() {
        for gl in [true, false] {
            let material = AtlasMaterial { gl };
            assert_eq!(material.layout().stride(), size_of::<Vertex>());
            assert_eq!(material.extra_stride(), 48);
            for slots in [1, 2, 16] {
                let wgsl = material.wgsl(slots);
                let module = naga::front::wgsl::parse_str(&wgsl).unwrap();
                Validator::new(ValidationFlags::all(), Capabilities::all())
                    .validate(&module)
                    .unwrap();
            }
        }
    }
}

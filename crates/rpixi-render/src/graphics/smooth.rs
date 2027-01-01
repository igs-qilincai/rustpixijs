// Ported from PixiJS v8.24.0 src/scene/graphics-smooth/shared/batcher (SmoothBatcher.ts, SmoothTexturedBatcher.ts and
// smoothShaderSource.ts) and src/scene/graphics-smooth/shared/DashLineShader.ts (MIT, see THIRD_PARTY_NOTICES.md).

//! Vertices and shaders of [`SmoothGraphics`]. The fragment shader computes how much of a pixel an edge covers.

use rpixi_core::graphics::SmoothGraphics;
use rpixi_core::interface::{
    BatchMaterial, BatchPlacement, ElementRef, MaterialId, VertexFormat, VertexLayout,
};
use rpixi_core::math::Matrix;

use super::color_bytes;
use crate::shader::batch_prelude;

/// The material of [`SmoothGraphics`]. Every renderer has both kinds of it.
#[derive(Clone, Copy, Debug)]
pub(super) struct SmoothMaterial {
    pub is_textured: bool,
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Vertex {
    previous: [f32; 2],
    start: [f32; 2],
    end: [f32; 2],
    next: [f32; 2],
    travel: f32,
    joint: f32,
    line_width: f32,
    style: f32,
    color: [u8; 4],
    slot: u32,
}

/// `a`, `c`, `tx`, `b`, `d`, `ty` of the matrix from positions to texture coordinates.
type TextureMatrix = [f32; 6];

/// Numbers per vertex, without and with a [`TextureMatrix`].
const EXTRAS: usize = 10;
const TEXTURED_EXTRAS: usize = 16;

/// From this joint on, `next` is a direction.
const FILL_EXPAND: f32 = 24.0;

pub(super) const fn attributes(is_textured: bool) -> &'static [VertexFormat] {
    use VertexFormat::{Float32, Float32x2, Float32x3, Uint32, Unorm8x4};
    const ALL: [VertexFormat; 12] = [
        Float32x2, Float32x2, Float32x2, Float32x2, Float32, Float32, Float32, Float32, Unorm8x4,
        Uint32, Float32x3, Float32x3,
    ];
    if is_textured {
        &ALL
    } else {
        ALL.split_at(ALL.len() - 2).0
    }
}

impl BatchMaterial for SmoothMaterial {
    fn id(&self) -> MaterialId {
        if self.is_textured {
            SmoothGraphics::TEXTURED_MATERIAL
        } else {
            SmoothGraphics::MATERIAL
        }
    }

    fn layout(&self) -> VertexLayout {
        VertexLayout {
            attributes: attributes(self.is_textured).to_vec(),
        }
    }

    fn extra_stride(&self) -> usize {
        let numbers = if self.is_textured {
            TEXTURED_EXTRAS
        } else {
            EXTRAS
        };
        numbers * size_of::<f32>()
    }

    fn wgsl(&self, max_textures: usize) -> String {
        wgsl(max_textures, self.is_textured, false)
    }

    fn pack(&self, element: &ElementRef<'_>, placement: &BatchPlacement, out: &mut [u8]) {
        pack(element, placement, self.is_textured, out);
    }
}

/// Lets a matrix start with `node` undone, because the shader only knows the transformed positions.
fn without(node: &Matrix, [a, c, tx, b, d, ty]: TextureMatrix) -> TextureMatrix {
    if node.is_identity() {
        return [a, c, tx, b, d, ty];
    }
    let mut matrix = Matrix::new(a, b, c, d, tx, ty);
    let mut inverse = *node;
    inverse.invert();
    matrix.append(&inverse);
    let Matrix { a, b, c, d, tx, ty } = matrix;
    [a, c, tx, b, d, ty]
}

/// Elements without a texture can also get the vertices with a matrix, so that they fit into the same draw call.
pub(super) fn pack(
    element: &ElementRef<'_>,
    placement: &BatchPlacement,
    is_textured: bool,
    out: &mut [u8],
) {
    let count = element.geometry.vertex_count();
    let has_matrix = element.extras.len() >= count * TEXTURED_EXTRAS * size_of::<f32>();
    let numbers = if has_matrix { TEXTURED_EXTRAS } else { EXTRAS };
    let stride = size_of::<Vertex>()
        + if is_textured {
            size_of::<TextureMatrix>()
        } else {
            0
        };
    let node = &element.node.transform;
    let Matrix { a, b, c, d, tx, ty } = *node;
    let transform = |[x, y]: [f32; 2]| [a * x + c * y + tx, b * x + d * y + ty];
    let scale = (a * d - b * c).abs().sqrt();

    // Neighbors often have the same one.
    let mut known: Option<(TextureMatrix, TextureMatrix)> = None;
    let mut color = None;
    let vertices = out
        .chunks_exact_mut(stride)
        .zip(element.extras.chunks_exact(numbers * size_of::<f32>()))
        .enumerate();
    for (index, (out, extras)) in vertices {
        let Some((start, _)) = element.geometry.vertex(index) else {
            return;
        };
        let (base, matrix) = extras.split_at(EXTRAS * size_of::<f32>());
        let base: [f32; EXTRAS] = bytemuck::pod_read_unaligned(base);
        let [x0, y0, x1, y1, next_x, next_y, travel, joint, width, style] = base;
        let straight = element.color.at(index);
        let color = match color {
            Some((known, bytes)) if known == straight => bytes,
            _ => {
                let bytes = color_bytes(straight, element.node.tint, placement.alpha);
                color = Some((straight, bytes));
                bytes
            }
        };
        let next = [next_x, next_y];
        // Lines that stay as wide as they are say so with a style below 1.
        let scale = if style < 1.0 { 1.0 } else { scale };
        let vertex = Vertex {
            previous: transform([x0, y0]),
            start: transform(start),
            end: transform([x1, y1]),
            next: if (joint / 16.0).floor() % 32.0 >= FILL_EXPAND {
                turn(node, next)
            } else {
                transform(next)
            },
            travel: travel * scale,
            joint,
            line_width: width * scale,
            style,
            color,
            slot: placement.texture_slot.into(),
        };
        let (out, out_matrix) = out.split_at_mut(size_of::<Vertex>());
        out.copy_from_slice(bytemuck::bytes_of(&vertex));
        if is_textured {
            let matrix = if has_matrix {
                let own: TextureMatrix = bytemuck::pod_read_unaligned(matrix);
                match known {
                    Some((known, result)) if known == own => result,
                    _ => {
                        let result = without(node, own);
                        known = Some((own, result));
                        result
                    }
                }
            } else {
                [0.0; 6]
            };
            out_matrix.copy_from_slice(bytemuck::bytes_of(&matrix));
        }
    }
}

/// A direction that keeps its length.
fn turn(node: &Matrix, [x, y]: [f32; 2]) -> [f32; 2] {
    let turned = [node.a * x + node.c * y, node.b * x + node.d * y];
    let length = turned[0].hypot(turned[1]);
    let factor = if length > 0.0 {
        x.hypot(y) / length
    } else {
        0.0
    };
    turned.map(|value| value * factor)
}

const TEXTURE_INPUTS: &str = "@location(10) aUvU: vec3f,
    @location(11) aUvV: vec3f,";

const TEXTURE_COORDINATES: &str = "let rel = pos - worldMatrix[2].xy;
    let det = worldMatrix[0][0] * worldMatrix[1][1] - worldMatrix[1][0] * worldMatrix[0][1];
    let local = vec3f(
        (worldMatrix[1][1] * rel.x - worldMatrix[1][0] * rel.y) / det,
        (worldMatrix[0][0] * rel.y - worldMatrix[0][1] * rel.x) / det,
        1.0);
    output.vTextureCoord = vec2f(dot(input.aUvU, local), dot(input.aUvV, local));";

const DASH_UNIFORMS: &str = "
struct DashUniforms {
    uDash: f32,
    uGap: f32,
    // WebGL2 needs a multiple of 16 bytes.
    uUnused: vec2f,
}
@group(2) @binding(0) var<uniform> dashUniforms: DashUniforms;
";

const DASHES: &str = "let dd = dashUniforms.uDash * input.vTravel.y;
    if (dd > 0.0) {
        let gg = dashUniforms.uGap * input.vTravel.y;
        if (gg > 0.0) {
            let t = input.vTravel.x % (dd + gg);
            alpha *= mix(
                min(0.5 * dd + 0.5 - abs(t - 0.5 * dd), 1.0),
                max(abs(t - 0.5 * gg - dd) - 0.5 * gg + 0.5, 0.0),
                step(dd, t)
            );
        }
    } else {
        alpha = 0.0;
    }";

/// With dashes, the shader needs their length and that of the gaps in `@group(2)`.
pub(super) fn wgsl(max_textures: usize, is_textured: bool, is_dashed: bool) -> String {
    let when = |condition, text| if condition { text } else { "" };
    let main = include_str!("smooth.wgsl")
        .replace("/* TEXTURE INPUTS */", when(is_textured, TEXTURE_INPUTS))
        .replace(
            "/* TEXTURE COORDINATES */",
            when(is_textured, TEXTURE_COORDINATES),
        )
        .replace("/* DASHES */", when(is_dashed, DASHES));
    batch_prelude(max_textures) + when(is_dashed, DASH_UNIFORMS) + &main
}

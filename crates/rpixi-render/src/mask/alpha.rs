//! Multiplies something with a channel of a texture.
//!
//! Ported from PixiJS v8.24.0 src/filters/mask/MaskFilter.ts and mask.wgsl, src/rendering/mask/alpha/AlphaMaskPipe.ts
//! (MIT, see THIRD_PARTY_NOTICES.md).

use std::rc::Rc;

use rpixi_core::interface::{
    ElementColor, ElementRef, Filter, FilterAntialias, FilterProgram, FilterResolution,
    GeometryRef, MaterialId, Shader, TextureId,
};
use rpixi_core::math::Matrix;
use rpixi_core::shapes::Rectangle;

use crate::filter::shared_source;

// In contrast to PixiJS, the place is measured in the sprite instead of the texture, so that it does not matter how the
// image lies there.
const WGSL: &str = "\
struct MaskUniforms {
    uAcross: vec4f,
    uDown: vec4f,
    uCorner: vec4f,
    uEdges: vec4f,
    uOptions: vec4f,
}
@group(1) @binding(0) var<uniform> maskUniforms: MaskUniforms;
@group(1) @binding(1) var uMaskTexture: texture_2d<f32>;
@group(1) @binding(2) var uMaskSampler: sampler;

@fragment
fn mainFragment(@location(0) uv: vec2f) -> @location(0) vec4f {
    let place = vec3f(uv * gfu.uInputSize.xy, 1.0);
    let inner = vec2f(dot(maskUniforms.uAcross.xyz, place), dot(maskUniforms.uDown.xyz, place));
    let edges = maskUniforms.uEdges;
    let maskUv = maskUniforms.uCorner.xy + edges.xy * inner.x + edges.zw * inner.y;
    let mask = textureSample(uMaskTexture, uMaskSampler, maskUv);
    let isInside = step(3.5, dot(vec4f(step(vec2f(0.0), inner), step(inner, vec2f(1.0))), vec4f(1.0)));
    let value = mask.a * mix(mask.r, 1.0, maskUniforms.uOptions.x) * isInside;
    return textureSample(uTexture, uSampler, uv) * abs(maskUniforms.uOptions.y - value);
}
";

/// Everything has four components, which WebGL2 reads from the right places.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct MaskUniforms {
    /// From the distance to the top left corner of the area to the place in the mask, which goes from 0 to 1 in both
    /// directions.
    across: [f32; 4],
    down: [f32; 4],
    /// The texture coordinates of the top left corner.
    corner: [f32; 4],
    /// How the texture coordinates change from there to the right, and to the bottom.
    edges: [f32; 4],
    /// 1 for the alpha channel, and 1 for the opposite of the mask.
    options: [f32; 4],
}

/// Where the mask is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum MaskImage {
    Texture(TextureId),
    /// A position in the targets of the plan. Nobody else needs its content.
    Target(usize),
    /// Transparent everywhere.
    Nothing,
}

/// A mask and how to use it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct AlphaMask {
    pub image: MaskImage,
    pub uniforms: MaskUniforms,
}

/// What the user of the mask wants.
#[derive(Clone, Copy, Debug)]
pub(crate) struct MaskOptions {
    pub inverse: bool,
    /// Uses only the alpha channel, instead of red multiplied by alpha.
    pub alpha: bool,
}

impl AlphaMask {
    /// An image that covers the whole area, which is a part of its texture that begins at the top left corner.
    pub fn covering(
        image: MaskImage,
        area: &Rectangle,
        [right, bottom]: [f32; 2],
        options: MaskOptions,
    ) -> Self {
        Self {
            image,
            uniforms: MaskUniforms {
                across: [1.0 / area.width, 0.0, 0.0, 0.0],
                down: [0.0, 1.0 / area.height, 0.0, 0.0],
                corner: [0.0; 4],
                edges: [right, 0.0, 0.0, bottom],
                options: options.numbers(),
            },
        }
    }

    /// A sprite of which only the texture counts. `transform` leads from its coordinates to those of `area`. `None` if
    /// it has to be drawn first.
    pub fn of_sprite(
        element: &ElementRef<'_>,
        transform: &Matrix,
        area: &Rectangle,
        options: MaskOptions,
    ) -> Option<Self> {
        let GeometryRef::Quad { rect, uvs } = element.geometry else {
            return None;
        };
        let is_plain = element.material == MaterialId::DEFAULT
            && element.color == ElementColor::WHITE
            && element.node.tint == [255; 3]
            && element.node.alpha == 1.0;
        let texture = element.texture.filter(|_| is_plain)?;
        // The corners instead of an inverse matrix, whose numbers can get very large.
        let mut to_target = *transform;
        to_target.append(&element.node.transform);
        let [a, b, c, d, tx, ty] = [
            to_target.a * rect.width,
            to_target.b * rect.width,
            to_target.c * rect.height,
            to_target.d * rect.height,
            to_target.a * rect.x + to_target.c * rect.y + to_target.tx - area.x,
            to_target.b * rect.x + to_target.d * rect.y + to_target.ty - area.y,
        ]
        .map(f64::from);
        let determinant = a * d - b * c;
        let image = if determinant == 0.0 || !determinant.is_finite() {
            MaskImage::Nothing
        } else {
            MaskImage::Texture(texture)
        };
        let row = |x: f64, y: f64| {
            let start = -(x * tx + y * ty);
            [x, y, start, 0.0].map(|value| {
                let value = (value / determinant) as f32;
                if value.is_finite() { value } else { 0.0 }
            })
        };
        let [start, right, _, bottom] = uvs;
        Some(Self {
            image,
            uniforms: MaskUniforms {
                across: row(d, -c),
                down: row(-b, a),
                corner: [start[0], start[1], 0.0, 0.0],
                edges: [
                    right[0] - start[0],
                    right[1] - start[1],
                    bottom[0] - start[0],
                    bottom[1] - start[1],
                ],
                options: options.numbers(),
            },
        })
    }
}

impl MaskOptions {
    const fn numbers(self) -> [f32; 4] {
        let Self { inverse, alpha } = self;
        [alpha as u8 as f32, inverse as u8 as f32, 0.0, 0.0]
    }
}

/// The filter with which alpha masks are applied, without what belongs to a single one. Every call returns the same.
pub(crate) fn filters() -> Rc<[Filter]> {
    thread_local! {
        static FILTERS: Rc<[Filter]> = {
            let shader = Shader::new(shared_source!("mask", WGSL));
            Rc::new([Filter {
                resolution: FilterResolution::Inherit,
                antialias: FilterAntialias::Inherit,
                clip_to_viewport: false,
                ..Filter::new(FilterProgram::Shader(shader))
            }])
        };
    }
    FILTERS.with(Rc::clone)
}

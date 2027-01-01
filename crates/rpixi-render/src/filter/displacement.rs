//! Moves the pixels of a picture by what another picture says.
//!
//! Ported from PixiJS v8.24.0 src/filters/defaults/displacement/DisplacementFilter.ts and displacement.wgsl, and
//! `calculateSpriteMatrix` in src/filters/FilterSystem.ts (MIT, see THIRD_PARTY_NOTICES.md).

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use rpixi_core::interface::{
    Filter, FilterProgram, NodeId, Payload, PipeId, RenderError, Shader, Texture,
};
use rpixi_core::math::{Matrix, Point};
use rpixi_core::scene::{Scene, Sprite};

use super::shared_source;
use crate::registry::{FilterPass, FilterPipe, PipeContext};
use crate::shader::ShaderInput;

const WGSL: &str = "\
struct DisplacementUniforms {
    uFilterMatrix: mat3x3f,
    uScale: vec2f,
    // WebGL2 would read the columns of a mat2x2f from the wrong places.
    uRotation: vec4f,
}
@group(1) @binding(0) var<uniform> filterUniforms: DisplacementUniforms;
@group(1) @binding(1) var uMapTexture: texture_2d<f32>;
@group(1) @binding(2) var uMapSampler: sampler;

@fragment
fn mainFragment(@location(0) uv: vec2f) -> @location(0) vec4f {
    let place = (filterUniforms.uFilterMatrix * vec3f(uv, 1.0)).xy;
    let rotation = mat2x2f(filterUniforms.uRotation.xy, filterUniforms.uRotation.zw);
    let map = textureSample(uMapTexture, uMapSampler, place);
    let offset = gfu.uInputSize.zw * (rotation * (map.xy - 0.5)) * filterUniforms.uScale;
    return textureSample(uTexture, uSampler, clamp(uv + offset, gfu.uInputClamp.xy, gfu.uInputClamp.zw));
}
";

/// `DisplacementUniforms` in the shader.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Uniforms {
    matrix: [[f32; 4]; 3],
    scale: [f32; 2],
    padding: [f32; 2],
    rotation: [[f32; 2]; 2],
}

#[derive(Debug)]
struct Values {
    sprite: Cell<NodeId>,
    map: RefCell<Texture>,
    anchor: Cell<Point>,
    scale: Cell<Point>,
}

/// Takes every pixel from another place. How far away that is depends on the red channel of a map for the horizontal and
/// on the green one for the vertical direction. Half of the brightness means no movement. Clones are the same filter.
///
/// The map lies where a sprite is, and moves, turns and grows with it. What is outside of the sprite depends on how its
/// texture wraps.
#[derive(Clone, Debug)]
pub struct DisplacementFilter(Rc<Values>);

impl DisplacementFilter {
    /// Uses the texture of a sprite, which is no longer drawn by itself. `None` if the node is no sprite with a texture.
    /// Later changes of its texture and anchor have to be told to the filter.
    pub fn new(scene: &mut Scene, sprite: NodeId) -> Option<Self> {
        let view = scene.view::<Sprite>(sprite)?;
        let (map, anchor) = (view.texture()?.clone(), view.anchor());
        scene.set_renderable(sprite, false).ok()?;
        Some(Self::with_map(sprite, map, anchor))
    }

    /// `node` only says where the map is. `anchor` is the part of the map that lies at its origin.
    pub fn with_map(node: NodeId, map: impl Into<Texture>, anchor: Point) -> Self {
        Self(Rc::new(Values {
            sprite: Cell::new(node),
            map: RefCell::new(map.into()),
            anchor: Cell::new(anchor),
            scale: Cell::new(Point::new(20.0, 20.0)),
        }))
    }

    /// For [`Effects::filters`](rpixi_core::interface::Effects::filters). Changes of this filter apply to all that it
    /// returned.
    pub fn filter(&self) -> Filter {
        let program = FilterProgram::Pipe {
            pipe: Displacement::ID,
            parameters: Payload::new(self.clone()),
        };
        Filter {
            follow: Some(self.0.sprite.get()),
            ..Filter::new(program)
        }
    }

    pub fn map(&self) -> Texture {
        self.0.map.borrow().clone()
    }

    /// The whole image counts, no matter which part of it the texture shows.
    pub fn set_map(&self, map: impl Into<Texture>) {
        self.0.map.replace(map.into());
    }

    pub fn set_anchor(&self, anchor: Point) {
        self.0.anchor.set(anchor);
    }

    /// How far a pixel can come from the other side of the range, in logical units.
    pub fn scale(&self) -> Point {
        self.0.scale.get()
    }

    /// 20 in both directions at first.
    pub fn set_scale(&self, scale: impl Into<Point>) {
        self.0.scale.set(scale.into());
    }

    fn apply(
        &self,
        ctx: &mut PipeContext<'_>,
        encoder: &mut wgpu::CommandEncoder,
        pass: &FilterPass<'_>,
    ) -> Result<(), RenderError> {
        let map = self.map();
        let layout = ctx.textures.layout(&map);
        let binding = match layout {
            Some(_) => ctx.texture(map.source())?,
            None => None,
        };
        // Nothing moves without a sprite or a map.
        let sprite = pass.followed.filter(|_| binding.is_some());
        let (matrix, rotation) = match (&sprite, &layout) {
            (Some(sprite), Some(layout)) => {
                let size = Point::new(layout.orig.width, layout.orig.height);
                place(sprite, size, self.0.anchor.get(), pass)
            }
            _ => (Matrix::IDENTITY, [[0.0; 2]; 2]),
        };
        let Point { x, y } = self.scale();
        let uniforms = Uniforms {
            matrix: [
                [matrix.a, matrix.b, 0.0, 0.0],
                [matrix.c, matrix.d, 0.0, 0.0],
                [matrix.tx, matrix.ty, 1.0, 0.0],
            ],
            scale: [x, y],
            padding: [0.0; 2],
            rotation,
        };
        let shader = Shader::new(shared_source!("displacement", WGSL));
        let (view, sampler) = match &binding {
            Some(binding) => (binding.view.clone(), binding.sampler.clone()),
            None => ctx.filter_placeholder(),
        };
        let inputs = [
            (
                "filterUniforms",
                ShaderInput::Uniforms(bytemuck::bytes_of(&uniforms)),
            ),
            ("uMapTexture", ShaderInput::Texture(&view)),
            ("uMapSampler", ShaderInput::Sampler(&sampler)),
        ];
        ctx.draw_filter(encoder, pass, &shader, pass.filter.blend, &inputs)
    }
}

/// From the texture coordinates of the input to those of a map at the place of `sprite`, and the directions of the
/// sprite. Those are zero if it is as flat as a line.
fn place(
    sprite: &Matrix,
    size: Point,
    anchor: Point,
    pass: &FilterPass<'_>,
) -> (Matrix, [[f32; 2]; 2]) {
    let [width, height, ..] = pass.uniforms.input_size;
    let mut matrix = Matrix::new(width, 0.0, 0.0, height, pass.area.x, pass.area.y);
    let mut to_sprite = *sprite;
    matrix.prepend(to_sprite.invert());
    matrix.scale(1.0 / size.x, 1.0 / size.y);
    matrix.translate(anchor.x, anchor.y);

    let Matrix { a, b, c, d, .. } = *sprite;
    let (across, down) = (a.hypot(b), c.hypot(d));
    let is_finite = matrix.to_array(false).iter().all(|value| value.is_finite());
    if !is_finite || across == 0.0 || down == 0.0 {
        return (Matrix::IDENTITY, [[0.0; 2]; 2]);
    }
    let rotation = [[a / across, b / across], [c / down, d / down]];
    (matrix, rotation)
}

/// Runs the filters of every [`DisplacementFilter`].
pub(super) struct Displacement;

impl Displacement {
    pub const ID: PipeId = PipeId("displacement-filter");
}

impl FilterPipe for Displacement {
    fn apply(
        &mut self,
        ctx: &mut PipeContext<'_>,
        encoder: &mut wgpu::CommandEncoder,
        pass: &FilterPass<'_>,
    ) -> Result<(), RenderError> {
        match pass.parameters.get::<DisplacementFilter>() {
            Some(filter) => filter.apply(ctx, encoder, pass),
            None => Ok(()),
        }
    }

    fn reset(&mut self) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Ported from PixiJS v8.24.0 src/filters/defaults/displacement/__tests__/DisplacementFilter.test.ts.
    #[test]
    fn filters_follow_a_sprite() {
        let mut scene = Scene::new();
        let descriptor = rpixi_core::interface::TextureDescriptor::new(1, 1);
        let white = scene.textures.create(descriptor, vec![255; 4]).unwrap();
        let sprite = scene.create(Sprite::new(white));
        let filter = DisplacementFilter::new(&mut scene, sprite).unwrap();
        filter.set_scale([8.0, 10.0]);
        assert_eq!(filter.scale(), Point::new(8.0, 10.0));
        assert_eq!(filter.map().source(), white);
        let other = scene.create(rpixi_core::interface::NodeKind::Container);
        assert!(DisplacementFilter::new(&mut scene, other).is_none());
    }
}

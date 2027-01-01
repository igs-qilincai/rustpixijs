//! Cached groups among the elements of the group around them.
//!
//! Ported from PixiJS v8.24.0 src/scene/container/RenderGroupPipe.ts and src/scene/sprite/BatchableSprite.ts (MIT, see
//! THIRD_PARTY_NOTICES.md).

use rpixi_core::bounds::Bounds;
use rpixi_core::interface::{BlendMode, RenderGroup, RenderGroupId};
use rpixi_core::math::Matrix;
use rpixi_core::shapes::Rectangle;

use super::BatchContext;
use super::group::Placed;
use super::material::{Vertex, image_vertices};
use crate::buffer::MirroredBuffer;

/// What the groups in a group need to know about it to get into its batches, where they move and fade with it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Around {
    /// From the coordinates to which [`RenderGroup::transform`] leads to those of the group.
    pub inverse: Matrix,
    pub tint: [u8; 3],
    pub alpha: f32,
}

impl Around {
    /// For the content of a cached group, which has nothing around it.
    pub const CACHED: Self = Self {
        inverse: Matrix::IDENTITY,
        tint: [255; 3],
        alpha: 1.0,
    };

    /// For the content of a group that is not cached.
    pub fn new(group: &RenderGroup, is_transformed: bool) -> Self {
        let mut inverse = group.transform;
        inverse.invert();
        // Without an extent, there is none, but then nothing is visible wherever it is.
        let is_finite = inverse
            .to_array(false)
            .iter()
            .all(|value| value.is_finite());
        if !is_transformed || !is_finite {
            inverse = Matrix::IDENTITY;
        }
        Self {
            inverse,
            tint: group.tint,
            alpha: group.alpha,
        }
    }

    /// The color that becomes `color` once that of the group is applied.
    fn color(&self, color: ([u8; 3], f32)) -> ([u8; 3], f32) {
        let (tint, alpha) = color;
        let channel = |index: usize| match (u16::from(tint[index]), u16::from(self.tint[index])) {
            (own, 255) => own as u8,
            (_, 0) => 0,
            (own, around) => ((own * 255 + around / 2) / around).min(255) as u8,
        };
        let alpha = if self.alpha == 1.0 {
            alpha
        } else if self.alpha > 0.0 {
            // Dividing must not lead to the next lower byte.
            (alpha / self.alpha + 1e-5).min(1.0)
        } else {
            0.0
        };
        ([0, 1, 2].map(channel), alpha)
    }
}

/// Shows the texture of a cached group.
pub(super) struct CachedQuad {
    pub group: RenderGroupId,
    /// The position of the element before which it is drawn.
    pub before: u32,
    pub placed: Placed,
    /// Box around it in the coordinates of the group around it.
    pub bounds: Bounds,
    area: Rectangle,
    uv: [f32; 2],
    transform: Matrix,
    color: ([u8; 3], f32),
}

impl CachedQuad {
    pub fn new(group: RenderGroupId, before: u32) -> Self {
        Self {
            group,
            before,
            placed: Placed::NOWHERE,
            bounds: Bounds::default(),
            area: Rectangle::default(),
            uv: [0.0; 2],
            transform: Matrix::IDENTITY,
            color: ([255; 3], 1.0),
        }
    }

    /// Looks where the group is now, and gives it the right texture. Returns its blend mode.
    pub fn refresh(&mut self, ctx: &mut BatchContext<'_>) -> BlendMode {
        let Some(group) = ctx.groups.get(self.group) else {
            return BlendMode::Normal;
        };
        let RenderGroup {
            transform,
            tint,
            alpha,
            blend,
            bounds,
            ..
        } = group;
        self.transform = ctx.around.inverse;
        self.transform.append(transform);
        self.color = ctx.around.color((*tint, *alpha));
        self.bounds = Bounds::default();
        self.bounds.add_bounds(bounds, Some(&self.transform));
        let (gpu, resources, store) = (ctx.gpu, &mut *ctx.resources, &mut *ctx.store);
        let id = (self.group, group);
        let image = ctx
            .caches
            .prepare(gpu, resources, store, id, &ctx.cache_defaults);
        if let Some(image) = image {
            (self.area, self.uv) = (image.area, image.uv);
        }
        *blend
    }

    /// Writes the vertices if they changed.
    pub fn pack(&self, out: &mut MirroredBuffer) {
        let slot = self.placed.slot.into();
        let vertices = image_vertices(&self.area, self.uv, &self.transform, self.color, slot);
        let start = self.placed.first_vertex as usize * size_of::<Vertex>();
        out.set(start, bytemuck::bytes_of(&vertices));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_without_extent_lead_nowhere() {
        for (scale, expected) in [
            ([2.0, 0.5], [0.5, 2.0]),
            ([0.0, 0.0], [1.0, 1.0]),
            ([0.0, 3.0], [1.0, 1.0]),
            ([1e-30, 1e-30], [1e30, 1e30]),
            ([f32::NAN, 1.0], [1.0, 1.0]),
        ] {
            let group = RenderGroup {
                transform: Matrix::new(scale[0], 0.0, 0.0, scale[1], 0.0, 0.0),
                ..RenderGroup::default()
            };
            let Matrix { a, d, .. } = Around::new(&group, true).inverse;
            assert_eq!([a, d], expected);
            assert_eq!(Around::new(&group, false).inverse, Matrix::IDENTITY);
        }
    }

    /// With the colors of all steps multiplied like in scenes, every byte comes back.
    #[test]
    fn colors_are_relative_to_the_group_around() {
        for around in 1..=255_u8 {
            for own in 0..=255_u8 {
                let shown = (u16::from(own) * u16::from(around) / 255) as u8;
                let around = Around {
                    inverse: Matrix::IDENTITY,
                    tint: [around; 3],
                    alpha: f32::from(around) / 255.0,
                };
                let alpha = f32::from(own) / 255.0;
                let (tint, relative) = around.color(([shown; 3], alpha * around.alpha));
                let product = f32::from(tint[0]) * f32::from(around.tint[0]) / 255.0;
                assert!((product - f32::from(shown)).abs() <= 0.5, "{own}");
                let (expected, actual) = ((alpha * 255.0) as u8, (relative * 255.0) as u8);
                assert_eq!(actual, expected, "{own} in {}", around.tint[0]);
            }
        }
        let hidden = Around {
            inverse: Matrix::IDENTITY,
            tint: [0; 3],
            alpha: 0.0,
        };
        assert_eq!(hidden.color(([0; 3], 0.0)), ([0; 3], 0.0));
    }
}

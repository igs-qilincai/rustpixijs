// Ported from PixiJS v8.24.0 src/scene/particle-container/shared/Particle.ts
// (MIT, see THIRD_PARTY_NOTICES.md).

use crate::color::{Color, ColorError, ColorSource};
use crate::interface::Texture;
use crate::math::Point;

/// A small sprite that shares the transform and texture source of its particle container.
#[derive(Clone, Debug)]
pub struct Particle {
    /// An image or atlas frame from the same source as every other particle in the container.
    pub texture: Texture,
    pub position: Point,
    pub anchor: Point,
    pub scale: Point,
    /// In radians, around the anchor.
    pub rotation: f32,
    tint: u32,
    alpha: f32,
}

impl Particle {
    pub fn new(texture: impl Into<Texture>) -> Self {
        Self {
            texture: texture.into(),
            position: Point::ZERO,
            anchor: Point::ZERO,
            scale: Point::splat(1.0),
            rotation: 0.0,
            tint: 0xffffff,
            alpha: 1.0,
        }
    }

    /// RGB in 0xRRGGBB order.
    pub const fn tint(&self) -> u32 {
        self.tint
    }

    pub fn set_tint(&mut self, color: impl Into<ColorSource>) -> Result<(), ColorError> {
        self.tint = Color::new(color)?.to_number();
        Ok(())
    }

    pub const fn alpha(&self) -> f32 {
        self.alpha
    }

    pub fn set_alpha(&mut self, alpha: f32) {
        self.alpha = alpha.clamp(0.0, 1.0);
    }

    /// The packed ABGR number used by PixiJS, with straight alpha.
    pub fn color(&self) -> u32 {
        let [_, r, g, b] = self.tint.to_be_bytes();
        u32::from_le_bytes([r, g, b, (self.alpha * 255.0) as u8])
    }
}

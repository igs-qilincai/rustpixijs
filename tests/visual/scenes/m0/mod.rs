//! M0: the first sprite on three backends.

use crate::scene::Scene;

mod batch_split;
pub mod picture;
mod pixel_centers;
mod sprites;
mod textures_16;

pub const SCENES: &[Scene] = &[
    sprites::SCENE,
    pixel_centers::SCENE,
    textures_16::SCENE,
    batch_split::SCENE,
];

/// What each scene shows, in the same order.
pub const PICTURES: &[fn() -> picture::Picture] = &[
    sprites::picture,
    pixel_centers::picture,
    textures_16::picture,
    batch_split::picture,
];

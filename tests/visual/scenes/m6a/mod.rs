//! M6a: tiling and nine-slice sprites, particles, culling and SVG export.

use crate::scene::Scene;

mod nine_slice;
mod particles;
mod tiling;

pub const SCENES: &[Scene] = &[
    particles::FILTER,
    particles::PARTICLES,
    nine_slice::FULL,
    nine_slice::TRIM,
    nine_slice::NORMAL,
    tiling::CLAMP,
    tiling::ROTATION,
    tiling::POSITION,
    tiling::TRANSLUCENT,
    tiling::UVS,
    tiling::NORMAL,
];

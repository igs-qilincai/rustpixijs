//! M6a: tiling and nine-slice sprites, particles, culling and SVG export.

use crate::scene::Scene;

mod nine_slice;

pub const SCENES: &[Scene] = &[nine_slice::FULL, nine_slice::TRIM, nine_slice::NORMAL];

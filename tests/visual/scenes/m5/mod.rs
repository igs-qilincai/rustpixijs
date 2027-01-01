//! M5: application layer, spritesheets and compressed textures.

use crate::scene::Scene;

mod compressed;

pub const SCENES: &[Scene] = &[
    compressed::ASTC_RESOLUTION,
    compressed::ASTC,
    compressed::DDS,
    compressed::KTX_MIPMAP,
    compressed::KTX,
    compressed::RESTORE_CONTEXT,
];

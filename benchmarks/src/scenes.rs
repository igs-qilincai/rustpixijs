//! The rpixi side of every scene, which is next to the PixiJS side. All of them are listed, so that writing one only
//! takes changes in its own directory.

use crate::scene::{Create, Error};

#[path = "../scenes/bitmap-text/rpixi.rs"]
mod bitmap_text;
#[path = "../scenes/blending/rpixi.rs"]
mod blending;
#[path = "../scenes/fill/rpixi.rs"]
mod fill;
#[path = "../scenes/filters/rpixi.rs"]
mod filters;
#[path = "../scenes/graphics/rpixi.rs"]
mod graphics;
#[path = "../scenes/hit-test/rpixi.rs"]
mod hit_test;
#[path = "../scenes/masks/rpixi.rs"]
mod masks;
#[path = "../scenes/mesh/rpixi.rs"]
mod mesh;
#[path = "../scenes/nine-slice/rpixi.rs"]
mod nine_slice;
#[path = "../scenes/particles/rpixi.rs"]
mod particles;
#[path = "../scenes/spine/rpixi.rs"]
mod spine;
#[path = "../scenes/sprites/rpixi.rs"]
mod sprites;
#[path = "../scenes/text/rpixi.rs"]
mod text;
#[path = "../scenes/textures/rpixi.rs"]
mod textures;
#[path = "../scenes/tiling/rpixi.rs"]
mod tiling;
#[path = "../scenes/tree/rpixi.rs"]
mod tree;

/// Their names, and `None` for those that are not written yet.
pub const ALL: [(&str, Option<Create>); 16] = [
    ("bitmap-text", bitmap_text::CREATE),
    ("blending", blending::CREATE),
    ("fill", fill::CREATE),
    ("filters", filters::CREATE),
    ("graphics", graphics::CREATE),
    ("hit-test", hit_test::CREATE),
    ("masks", masks::CREATE),
    ("mesh", mesh::CREATE),
    ("nine-slice", nine_slice::CREATE),
    ("particles", particles::CREATE),
    ("spine", spine::CREATE),
    ("sprites", sprites::CREATE),
    ("text", text::CREATE),
    ("textures", textures::CREATE),
    ("tiling", tiling::CREATE),
    ("tree", tree::CREATE),
];

pub fn find(name: &str) -> Result<Create, Error> {
    let (_, create) = ALL
        .iter()
        .find(|(known, _)| *known == name)
        .ok_or_else(|| format!("there is no scene {name}"))?;
    create.ok_or_else(|| format!("the scene {name} is not written yet").into())
}

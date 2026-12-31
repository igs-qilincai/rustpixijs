//! As many images as fit into one batch, each with a filter of its own. Using them again needs no
//! further batch.

use super::picture::{Picture, Pixels, Quad};
use crate::engine::Setup;
use crate::scene::Scene;

pub const SCENE: Scene = Scene::new("m0-textures-16", |cx| {
    Box::pin(async { picture().draw(&mut cx.stage) })
})
.setup(Setup::sized(158, 106));

pub fn picture() -> Picture {
    let images: Vec<_> = (0..16).map(Pixels::numbered).collect();
    let quads = (0..24)
        .map(|index| {
            let (column, row) = ((index % 6) as f32, (index / 6) as f32);
            let image = index * 5 % 16;
            Quad {
                scale: [6.0, 6.0],
                tint: if index < 16 {
                    [255; 3]
                } else {
                    [255, 255, 160]
                },
                ..images[image].quad(image, [14.0 + column * 26.0, 14.0 + row * 26.0])
            }
        })
        .collect();
    Picture {
        images,
        quads,
        draw_calls: 1,
    }
}

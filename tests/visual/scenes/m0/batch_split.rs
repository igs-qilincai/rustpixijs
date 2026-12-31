//! More images than fit into one batch. Every quad covers a part of those before it, also where a new
//! batch begins, and the last batch uses images of the first one again.

use super::picture::{Picture, Pixels, Quad};
use crate::engine::Setup;
use crate::scene::Scene;

const IMAGES: usize = 40;

pub const SCENE: Scene = Scene::new("m0-batch-split", |cx| {
    Box::pin(async { picture().draw(&mut cx.stage) })
})
.setup(Setup::sized(260, 200));

pub fn picture() -> Picture {
    let images: Vec<_> = (0..IMAGES).map(Pixels::numbered).collect();
    let quads = (0..IMAGES + 8)
        .map(|index| {
            let (column, row) = ((index % 8) as f32, (index / 8) as f32);
            let image = index % IMAGES;
            Quad {
                scale: [10.0, 10.0],
                ..images[image].quad(image, [25.0 + column * 30.0, 25.0 + row * 30.0])
            }
        })
        .collect();
    Picture {
        images,
        quads,
        // Images 0 to 15, 16 to 31, and 32 to 39 with 0 to 7.
        draw_calls: 3,
    }
}

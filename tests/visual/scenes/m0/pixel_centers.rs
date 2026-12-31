//! Edges that run exactly through the centers of pixels. The pixels on the left and top edge belong to a
//! quad and those on the right and bottom edge do not, so neighbors neither overlap nor leave a gap.

use super::picture::{Picture, Pixels, Quad};
use crate::engine::Setup;
use crate::scene::Scene;

pub const SCENE: Scene = Scene::new("m0-pixel-centers", |cx| {
    Box::pin(async { picture().draw(&mut cx.stage) })
})
.setup(Setup {
    background: [0, 0, 64],
    ..Setup::sized(72, 56)
});

pub fn picture() -> Picture {
    let white = Pixels::new(1, false, |_, _| [255; 4]);
    let quad = |center, scale, tint, alpha| Quad {
        scale,
        tint,
        alpha,
        ..white.quad(0, center)
    };
    let quads = vec![
        // Both directions, then only one, then mirrored.
        quad([11.5, 11.5], [10.0, 10.0], [255, 60, 0], 1.0),
        quad([27.5, 11.0], [10.0, 10.0], [255, 120, 0], 1.0),
        quad([43.0, 11.5], [10.0, 10.0], [255, 180, 0], 1.0),
        quad([59.5, 11.5], [-10.0, -10.0], [255, 240, 0], 1.0),
        // Neighbors that share an edge. Translucent, so that pixels drawn twice would show.
        quad([11.5, 27.5], [10.0, 10.0], [0, 255, 120], 0.5),
        quad([21.5, 27.5], [10.0, 10.0], [0, 255, 200], 0.5),
        quad([43.5, 25.0], [10.0, 5.0], [200, 255, 120], 0.5),
        quad([43.5, 30.0], [10.0, 5.0], [120, 255, 255], 0.5),
        // One pixel wide, from one center to the next.
        quad([59.0, 27.5], [1.0, 10.0], [255, 255, 255], 1.0),
        quad([35.5, 44.0], [58.0, 1.0], [255, 0, 255], 1.0),
    ];
    Picture {
        images: vec![white],
        quads,
        draw_calls: 1,
    }
}

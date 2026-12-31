//! Rotation, scale, mirroring, tint, alpha, blending, both filters and parts of an image.

use std::f32::consts::PI;

use super::picture::{Picture, Pixels, Quad};
use crate::engine::Setup;
use crate::scene::Scene;

pub const SCENE: Scene = Scene::new("m0-sprites", |cx| {
    Box::pin(async { picture().draw(&mut cx.stage) })
})
.setup(Setup::sized(256, 256));

pub fn picture() -> Picture {
    let gradient = Pixels::new(32, true, |x, y| [x as u8 * 8, y as u8 * 8, 160, 255]);
    // Opaque in the middle, with a soft edge.
    let disc = Pixels::new(32, true, |x, y| {
        let distance = (x as f32 - 15.5).hypot(y as f32 - 15.5);
        let alpha = ((15.5 - distance) / 6.0).clamp(0.0, 1.0);
        [255, 240, 200, (alpha * 255.0) as u8]
    });
    let checker = Pixels::new(8, false, |x, y| match (x + y) % 2 {
        0 => [200, 40, 40, 255],
        _ => [255, 255, 255, 255],
    });
    // The letter F, which looks different in every orientation.
    let letter = Pixels::new(8, false, |x, y| {
        let is_ink =
            x == 1 && y > 0 && y < 7 || y == 1 && x < 6 && x > 0 || y == 3 && x < 5 && x > 0;
        if is_ink {
            [20, 20, 90, 255]
        } else {
            [255, 220, 90, 255]
        }
    });
    let white = Pixels::new(1, false, |_, _| [255; 4]);

    let quads = vec![
        Quad {
            scale: [150.0, 244.0],
            tint: [38, 50, 56],
            ..white.quad(4, [81.0, 128.0])
        },
        gradient.quad(0, [32.0, 32.0]),
        Quad {
            scale: [2.0, 2.0],
            rotation: PI / 6.0,
            ..gradient.quad(0, [100.0, 60.0])
        },
        Quad {
            scale: [-1.7, 1.2],
            rotation: -PI / 4.0,
            tint: [255, 128, 64],
            ..gradient.quad(0, [190.0, 60.0])
        },
        Quad {
            scale: [7.3, 7.3],
            rotation: 0.3,
            ..checker.quad(2, [54.0, 124.0])
        },
        Quad {
            scale: [3.0, 2.0],
            tint: [120, 220, 255],
            ..disc.quad(1, [80.0, 150.0])
        },
        Quad {
            scale: [3.0, 3.0],
            alpha: 0.7,
            ..disc.quad(1, [170.0, 140.0])
        },
        Quad {
            scale: [1.5, 1.5],
            rotation: 1.0,
            alpha: 0.5,
            ..gradient.quad(0, [190.0, 160.0])
        },
        Quad {
            scale: [5.0, 5.0],
            rotation: -0.4,
            tint: [80, 255, 120],
            alpha: 0.35,
            ..checker.quad(2, [218.0, 200.0])
        },
        Quad {
            frame: [8.0, 16.0, 16.0, 8.0],
            scale: [3.6, 3.6],
            rotation: 0.1,
            ..gradient.quad(0, [50.0, 215.0])
        },
        Quad {
            scale: [4.0, 4.0],
            ..letter.quad(3, [116.0, 216.0])
        },
        Quad {
            scale: [-4.0, 4.0],
            ..letter.quad(3, [154.0, 216.0])
        },
        Quad {
            scale: [4.0, -4.0],
            rotation: PI / 2.0,
            ..letter.quad(3, [26.0, 170.0])
        },
        // Only the crossing of the letter.
        Quad {
            frame: [0.0, 0.0, 4.0, 5.0],
            scale: [7.0, 7.0],
            ..letter.quad(3, [236.0, 24.5])
        },
    ];
    Picture {
        images: vec![gradient, disc, checker, letter, white],
        quads,
        draw_calls: 1,
    }
}

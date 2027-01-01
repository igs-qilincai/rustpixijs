//! Check the limits of the text-on-ropes scene against a missing rope and changes in how each
//! rope samples its texture.

#![cfg(not(target_arch = "wasm32"))]

use std::fs;

use rpixi_visual::compare::{Failure, Strict, compare};
use rpixi_visual::engine::Backend;
use rpixi_visual::frame::Frame;
use rpixi_visual::judge::entries;
use rpixi_visual::manifest::Milestone;
use rpixi_visual::paths::Paths;
use rpixi_visual::runner::Suite;

#[derive(Clone, Copy, Debug)]
enum Damage {
    Missing,
    ReverseU,
    ReverseV,
    ShiftPatch,
}

#[test]
fn missing_ropes_and_distorted_uvs_are_noticed() {
    let suite = Suite::Milestone(Milestone::M6b);
    let paths = Paths::from_env();
    let manifest = entries(&paths, suite).unwrap();
    let entry = manifest.get("mesh-textures").unwrap();
    let path = paths.baseline(suite, entry, Backend::Metal);
    let frame = Frame::from_png(&fs::read(path).unwrap()).unwrap();
    assert_eq!((frame.width(), frame.height()), (128, 128));
    let background = frame.dominant_color();
    let limits = entry.limits();
    let mut original = limits;
    original.strict = Strict::default_for(limits.max_diff);

    // At scale 0.2 the two radii are 40 and 50. U runs around a circle and V across its width.
    for radius in [40., 50.] {
        for damage in [
            Damage::Missing,
            Damage::ReverseU,
            Damage::ReverseV,
            Damage::ShiftPatch,
        ] {
            let damaged = frame.map(|x, y, color| {
                let (dx, dy) = (f64::from(x) - 63.5, f64::from(y) - 63.5);
                let distance = dx.hypot(dy);
                if (distance - radius).abs() >= 5. {
                    return color;
                }
                match damage {
                    Damage::Missing => background,
                    Damage::ReverseU => frame.pixel(x, 127 - y).unwrap(),
                    Damage::ReverseV => {
                        let scale = (2. * radius - distance) / distance;
                        let reflect = |d: f64| (63.5 + d * scale).round() as u32;
                        frame.pixel(reflect(dx), reflect(dy)).unwrap()
                    }
                    // Near the top the tangent is horizontal. Move just that patch two pixels
                    // along the rope and one pixel across it.
                    Damage::ShiftPatch if dy < 0. && dx.abs() < 6. => {
                        frame.pixel(x + 2, y + 1).unwrap()
                    }
                    Damage::ShiftPatch => color,
                }
            });
            let outcome = compare(&frame, &damaged, &limits, None);
            assert!(
                outcome
                    .failures
                    .iter()
                    .any(|failure| matches!(failure, Failure::Strict { .. })),
                "radius {radius}, {damage:?}, {} pixels off",
                outcome.off
            );
            if matches!(damage, Damage::ShiftPatch) {
                assert!(
                    compare(&frame, &damaged, &original, None)
                        .failures
                        .is_empty()
                );
            }
        }
    }
}

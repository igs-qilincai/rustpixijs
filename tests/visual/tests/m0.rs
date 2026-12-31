//! Computes the pictures of M0 on the CPU, without rpixi, and compares its reference pictures with them.
//! Then damages every single quad and checks that the limits notice it.

#![cfg(not(target_arch = "wasm32"))]

use std::collections::BTreeSet;
use std::fs;
use std::ops::Range;

use rpixi_visual::compare::{Outcome, compare};
use rpixi_visual::engine::{Backend, Setup};
use rpixi_visual::frame::Frame;
use rpixi_visual::judge::entries;
use rpixi_visual::manifest::Milestone;
use rpixi_visual::paths::Paths;
use rpixi_visual::runner::Suite;
use rpixi_visual::scenes::m0::picture::{Picture, Pixels, Quad};
use rpixi_visual::scenes::m0::{PICTURES, SCENES};
use rpixi_visual::upstream::for_each_parallel;

const M0: Suite = Suite::Milestone(Milestone::M0);

/// Levels per channel. GPUs interpolate and blend with a precision of their own.
const ROUNDING: u8 = 2;

type Color = [f64; 4];

/// Premultiplied color of an image at a position in its pixels. The outermost ones reach to infinity.
fn sample(image: &Pixels, x: f64, y: f64) -> Color {
    let last = f64::from(image.size - 1);
    let texel = |x: f64, y: f64| {
        let (x, y) = (x.clamp(0.0, last) as u32, y.clamp(0.0, last) as u32);
        let [r, g, b, a] = image.rgba[(y * image.size + x) as usize].map(|c| f64::from(c) / 255.0);
        [r * a, g * a, b * a, a]
    };
    if !image.smooth {
        return texel(x.floor(), y.floor());
    }
    let (x, y) = (x - 0.5, y - 0.5);
    let (left, top) = (x.floor(), y.floor());
    let mix = |a: Color, b: Color, t: f64| [0, 1, 2, 3].map(|i| a[i] * (1.0 - t) + b[i] * t);
    mix(
        mix(texel(left, top), texel(left + 1.0, top), x - left),
        mix(
            texel(left, top + 1.0),
            texel(left + 1.0, top + 1.0),
            x - left,
        ),
        y - top,
    )
}

/// Premultiplied color of a quad at a position of the output, or `None` outside of it.
fn shade(images: &[Pixels], quad: &Quad, x: f64, y: f64) -> Option<Color> {
    let [center_x, center_y] = quad.center.map(f64::from);
    let [scale_x, scale_y] = quad.scale.map(f64::from);
    let [left, top, width, height] = quad.frame.map(f64::from);
    let (sin, cos) = f64::from(quad.rotation).sin_cos();
    let (x, y) = (x - center_x, y - center_y);
    let (x, y) = (cos * x + sin * y, cos * y - sin * x);
    // The left and the top edge belong to the quad, also when it is mirrored.
    let half = [width * scale_x.abs() / 2.0, height * scale_y.abs() / 2.0];
    if !(-half[0]..half[0]).contains(&x) || !(-half[1]..half[1]).contains(&y) {
        return None;
    }
    let u = left + width / 2.0 + x / scale_x;
    let v = top + height / 2.0 + y / scale_y;
    let alpha = f64::from(quad.alpha);
    let [r, g, b, a] = sample(&images[quad.image], u, v);
    let [red, green, blue] = quad.tint.map(|c| f64::from(c) / 255.0 * alpha);
    Some([r * red, g * green, b * blue, a * alpha])
}

/// The color of a pixel of the output after all quads were drawn.
fn blend(picture: &Picture, setup: &Setup, column: u32, row: u32) -> [u8; 4] {
    let (x, y) = (f64::from(column) + 0.5, f64::from(row) + 0.5);
    let [r, g, b] = setup.background;
    picture.quads.iter().fold([r, g, b, 255], |below, quad| {
        let Some(above) = shade(&picture.images, quad, x, y) else {
            return below;
        };
        // The output holds 8 bits per channel after every quad.
        let blend = |i: usize| above[i] * 255.0 + f64::from(below[i]) * (1.0 - above[3]);
        [0, 1, 2, 3].map(|i| blend(i).round() as u8)
    })
}

fn is_near(a: [u8; 4], b: [u8; 4]) -> bool {
    a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= ROUNDING)
}

fn reference(id: &str) -> Frame {
    let paths = Paths::from_env();
    let manifest = entries(&paths, M0).unwrap();
    let path = paths.baseline(M0, manifest.get(id).unwrap(), Backend::Metal);
    Frame::from_png(&fs::read(path).unwrap()).unwrap()
}

#[test]
fn every_scene_has_a_picture() {
    let manifest = entries(&Paths::from_env(), M0).unwrap();
    let listed: BTreeSet<_> = manifest
        .scenes
        .iter()
        .map(|entry| entry.id.as_str())
        .collect();
    let written: BTreeSet<_> = SCENES.iter().map(|scene| scene.id).collect();
    assert_eq!(listed, written);
    assert_eq!(SCENES.len(), PICTURES.len());
}

#[test]
fn reference_pictures_show_what_the_cpu_computes() {
    for (scene, picture) in SCENES.iter().zip(PICTURES) {
        let (reference, picture) = (reference(scene.id), picture());
        let size = (scene.setup.width, scene.setup.height);
        assert_eq!(reference.size(), size, "{}", scene.id);
        reference.map(|x, y, color| {
            let expected = blend(&picture, &scene.setup, x, y);
            let id = scene.id;
            assert!(
                is_near(color, expected),
                "{id}: {color:?} at {x}, {y} instead of {expected:?}"
            );
            color
        });
    }
}

/// What can go wrong with one quad. Each one is applied to every quad.
fn damages(picture: &Picture, index: usize) -> Vec<(String, Vec<Quad>)> {
    let quad = &picture.quads[index];
    let mut changed: Vec<(String, Quad)> = Vec::new();
    for image in (0..picture.images.len()).filter(|image| *image != quad.image) {
        changed.push((
            format!("image {image}"),
            Quad {
                image,
                ..quad.clone()
            },
        ));
    }
    for (x, y) in [(-1.0, 0.0), (1.0, 0.0), (0.0, -1.0), (0.0, 1.0)] {
        let center = [quad.center[0] + x, quad.center[1] + y];
        changed.push((
            format!("moved by {x}, {y}"),
            Quad {
                center,
                ..quad.clone()
            },
        ));
    }
    for channel in 0..3 {
        let mut tint = quad.tint;
        tint[channel] ^= 0x20;
        changed.push((
            format!("tint {tint:?}"),
            Quad {
                tint,
                ..quad.clone()
            },
        ));
    }
    let alpha = if quad.alpha > 0.5 {
        quad.alpha - 0.1
    } else {
        quad.alpha + 0.1
    };
    changed.push((
        format!("alpha {alpha}"),
        Quad {
            alpha,
            ..quad.clone()
        },
    ));

    let mut missing = picture.quads.clone();
    missing.remove(index);
    let mut damages = vec![("missing".to_owned(), missing)];
    damages.extend(changed.into_iter().map(|(name, quad)| {
        let mut quads = picture.quads.clone();
        quads[index] = quad;
        (name, quads)
    }));
    damages
}

/// The columns and rows a quad can reach, also after it was moved. Drawing and comparing no more than
/// these saves most of the time.
fn surroundings(quad: &Quad, setup: &Setup) -> [Range<u32>; 2] {
    let [_, _, width, height] = quad.frame;
    let reach = (width * quad.scale[0]).hypot(height * quad.scale[1]) / 2.0 + 4.0;
    let around = |center: f32, size: u32| {
        (center - reach).max(0.0) as u32..((center + reach) as u32).min(size)
    };
    [
        around(quad.center[0], setup.width),
        around(quad.center[1], setup.height),
    ]
}

fn cut([columns, rows]: &[Range<u32>; 2], color: impl Fn(u32, u32) -> [u8; 4]) -> Frame {
    let rgba: Vec<_> = rows
        .clone()
        .flat_map(|row| columns.clone().map(move |column| (column, row)))
        .flat_map(|(column, row)| color(column, row))
        .collect();
    Frame::new(columns.len() as u32, rows.len() as u32, rgba).unwrap()
}

#[test]
fn the_limits_notice_every_damaged_quad() {
    let manifest = entries(&Paths::from_env(), M0).unwrap();
    for (scene, picture) in SCENES.iter().zip(PICTURES) {
        let limits = manifest.get(scene.id).unwrap().limits();
        let (reference, picture) = (reference(scene.id), picture());
        let indices: Vec<_> = (0..picture.quads.len()).collect();
        let results = for_each_parallel(&indices, |index| {
            let area = surroundings(&picture.quads[*index], &scene.setup);
            let expected = cut(&area, |x, y| reference.pixel(x, y).unwrap());
            let compared = |mut quads: Vec<Quad>| {
                quads.retain(|quad| {
                    let [columns, rows] = surroundings(quad, &scene.setup);
                    let overlap =
                        |a: &Range<u32>, b: &Range<u32>| a.start < b.end && b.start < a.end;
                    overlap(&columns, &area[0]) && overlap(&rows, &area[1])
                });
                let picture = Picture {
                    quads,
                    images: picture.images.clone(),
                    ..picture
                };
                let actual = cut(&area, |x, y| blend(&picture, &scene.setup, x, y));
                compare(&expected, &actual, &limits, None)
            };
            let healthy = compared(picture.quads.clone());
            assert_eq!(healthy.failures, [], "{}", scene.id);

            let results = damages(&picture, *index)
                .into_iter()
                .map(|(damage, quads)| {
                    let Outcome { off, different, .. } = compared(quads);
                    // Not `failures`, because the surroundings can become empty while the picture does not.
                    let is_noticed = off as u32 > limits.strict.max_diff
                        || different.is_some_and(|different| different as u32 > limits.max_diff);
                    (off, is_noticed, format!("quad {index}: {damage}"))
                });
            results.collect()
        });
        println!(
            "{}: {} damages, the least visible: {:?}",
            scene.id,
            results.len(),
            results.iter().min()
        );
        let unnoticed: Vec<_> = results.iter().filter(|(_, noticed, _)| !noticed).collect();
        assert!(unnoticed.is_empty(), "{}: {unnoticed:#?}", scene.id);
    }
}

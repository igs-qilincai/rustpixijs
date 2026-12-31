//! Measures the time for drawing. `speed.mjs` does the same with PixiJS.
//!
//! ```sh
//! node crates/rpixi-core/src/graphics/compare/speed.mjs reference/npm/pixi.js/dist/pixi.mjs \
//!     reference/pixijs/examples/assets/tiger.svg
//! RPIXI_GRAPHICS_TIGER=/path/to/tiger.svg cargo test --release -p rpixi-core --lib -- --ignored --nocapture compare::speed
//! ```

use std::hint::black_box;
use std::time::Instant;

use crate::graphics::{Graphics, GraphicsContext, SvgDocument};
use crate::interface::{Counters, FrameInput, LineJoin, NodeKind, StrokeStyle, TextureLibrary};
use crate::math::Point;
use crate::scene::Scene;

/// Prints milliseconds after a warm-up.
fn measure(name: &str, times: usize, mut work: impl FnMut(usize)) {
    (0..times).for_each(&mut work);
    let durations = (0..times).map(|index| {
        let start = Instant::now();
        work(index);
        start.elapsed()
    });
    let mut durations: Vec<_> = durations.collect();
    durations.sort();
    let [best, median] = [0, times / 2].map(|index| durations[index].as_secs_f64() * 1000.0);
    println!("{name}: {best:.3} ms at best, {median:.3} ms median");
}

fn draw_shapes(context: &GraphicsContext, frame: usize) {
    for index in 0..1000 {
        let x = (index % 40 * 20) as f32;
        let y = (index / 40 * 20) as f32;
        let size = (5 + ((index + frame) % 5)) as f32;
        match index % 4 {
            0 => context.rect(x, y, size, size),
            1 => context.circle(x, y, size),
            2 => context.round_rect(x, y, size * 2.0, size, 3.0),
            _ => context.star(x, y, 5, size, size / 2.0, 0.0),
        };
        context.fill((index as u32 * 2_654_435) & 0xff_ffff);
        if index % 2 == 0 {
            context.stroke(StrokeStyle {
                width: 2.0,
                ..StrokeStyle::default()
            });
        }
    }
}

fn spiral(count: usize, frame: usize) -> Vec<f32> {
    let points = (0..count).flat_map(|index| {
        let angle = index as f32 * 0.05;
        let radius = 1.0 + (index as f32 * 0.05) + (frame % 3) as f32 + (index % 2) as f32;
        [angle.cos() * radius, angle.sin() * radius]
    });
    points.collect()
}

fn wreath(count: usize) -> Vec<f32> {
    let points = (0..count).flat_map(|index| {
        let angle = index as f32 / count as f32 * std::f32::consts::TAU;
        let radius = 300.0 + ((angle * 40.0).sin() * 100.0) + ((index % 2) as f32 * 5.0);
        [angle.cos() * radius, angle.sin() * radius]
    });
    points.collect()
}

#[test]
#[ignore = "prints how long things take"]
fn speed() {
    let mut library = TextureLibrary::default();
    let mut counters = Counters::default();
    let mut build = |context: &GraphicsContext| {
        black_box(context.geometry(false, &mut library, &mut counters));
    };

    if let Ok(file) = std::env::var("RPIXI_GRAPHICS_TIGER") {
        let text = std::fs::read_to_string(file).unwrap();
        measure("tiger.svg, text to elements", 100, |_| {
            black_box(SvgDocument::parse(&text).unwrap());
        });
        let document = SvgDocument::parse(&text).unwrap();
        let draw = || {
            let context = GraphicsContext::new();
            document.draw(&context).unwrap();
            context
        };
        measure("tiger.svg, elements to instructions", 100, |_| {
            black_box(draw());
        });
        // The first use of a path divides its curves, which PixiJS counts to the instructions.
        let context = draw();
        measure("tiger.svg, triangles", 100, |_| {
            context.outdate();
            build(&context);
        });
        measure("tiger.svg, bounds and 1000 hit tests", 20, |_| {
            context.outdate();
            black_box(context.bounds());
            for index in 0..1000 {
                let x = (index * 37 % 600 - 200) as f32;
                let y = (index * 59 % 600 - 200) as f32;
                black_box(context.contains_point(Point::new(x, y)));
            }
        });
        measure(
            "tiger.svg as an image, elements to instructions",
            100,
            |_| {
                black_box(document.draw_image(900.0, 900.0));
            },
        );
        let context = document.draw_image(900.0, 900.0);
        measure("tiger.svg as an image, triangles", 100, |_| {
            context.outdate();
            build(&context);
        });
    }

    measure("1000 shapes, new context", 200, |frame| {
        let context = GraphicsContext::new();
        draw_shapes(&context, frame);
        build(&context);
    });
    let context = GraphicsContext::new();
    measure("1000 shapes, cleared and drawn again", 200, |frame| {
        context.clear();
        draw_shapes(&context, frame);
        build(&context);
    });
    measure("a line with 10000 points, round joins", 200, |frame| {
        let style = StrokeStyle {
            width: 3.0,
            join: LineJoin::Round,
            ..StrokeStyle::default()
        };
        context
            .clear()
            .poly(spiral(10_000, frame), false)
            .stroke(style);
        build(&context);
    });
    measure("a line with 1000 points, miter joins", 200, |frame| {
        let style = StrokeStyle {
            width: 3.0,
            ..StrokeStyle::default()
        };
        context
            .clear()
            .poly(spiral(1000, frame), false)
            .stroke(style);
        build(&context);
    });
    let mut scene = Scene::new();
    let root = scene.create(NodeKind::Container);
    let contexts: Vec<_> = (0..1000)
        .map(|_| {
            let graphics = Graphics::new();
            let context = graphics.context().clone();
            let node = scene.create_view(graphics);
            scene.add_child(root, node).unwrap();
            context
        })
        .collect();
    for (name, is_changing) in [
        ("1000 Graphics, each drawn again, frame of the scene", true),
        ("1000 Graphics without changes, frame of the scene", false),
    ] {
        measure(name, 200, |frame| {
            if is_changing {
                for (index, context) in contexts.iter().enumerate() {
                    let size = (5 + ((index + frame) % 5)) as f32;
                    context
                        .clear()
                        .rect(index as f32, 0.0, size, size)
                        .fill("red");
                }
            }
            let report = scene.update(&FrameInput {
                root,
                resolution: 1.0,
                delta_ms: 16.0,
            });
            assert_eq!(report.counters.triangulations > 0, is_changing);
        });
    }
    let polygon = wreath(4000);
    measure("a polygon with 4000 points", 200, |_| {
        context.clear().poly(&*polygon, true).fill(0xff_ffff);
        build(&context);
    });
}

//! The actual common filters, drawn to an offscreen texture on each backend.

use std::time::Duration;

use demos::common::DropShadowFilter;
use rpixi::app::{App, AppOptions};
use rpixi_core::graphics::Graphics;
use rpixi_core::interface::{CaptureOptions, CapturedImage, Effects, Filter};
use rpixi_render::RendererOptions;
use rpixi_render::filter::AlphaFilter;
use rpixi_render::gpu::GpuOptions;
use rpixi_render::wgpu::Backends;

#[cfg(target_arch = "wasm32")]
wasm_bindgen_test::wasm_bindgen_test_configure!(run_in_browser);

async fn open(backends: Backends) -> App {
    let mut app = App::open(AppOptions {
        renderer: RendererOptions {
            width: 96.,
            height: 64.,
            gpu: GpuOptions {
                backends,
                ..Default::default()
            },
            ..Default::default()
        },
        ..Default::default()
    })
    .await
    .unwrap();
    let renderer = app.context().app.wgpu().unwrap();
    DropShadowFilter::register(renderer.extensions());
    app
}

async fn capture(app: &mut App, shape: Graphics, filters: Vec<Filter>) -> CapturedImage {
    let options = CaptureOptions {
        width: 96,
        height: 64,
        clear: [0.; 4],
        transform: None,
        antialias: false,
        timeout: Duration::from_secs(20),
    };
    let mut cx = app.context();
    let node = cx.scene.create(shape);
    cx.scene
        .set_effects(
            node,
            Effects {
                filters: Some(filters.into()),
                ..Default::default()
            },
        )
        .unwrap();
    let stage = cx.app.stage();
    cx.scene.add_child(stage, node).unwrap();
    let result = cx.capture(stage, 1., &options).await.unwrap();
    cx.scene.destroy(node).unwrap();
    assert!(cx.app.wgpu().unwrap().gpu().take_errors().is_empty());
    result
}

fn pixel(image: &CapturedImage, x: usize, y: usize) -> [u8; 4] {
    image.pixels.as_chunks::<4>().0[y * image.width as usize + x]
}

fn square() -> Graphics {
    let shape = Graphics::new();
    shape.rect(24., 16., 32., 24.).fill(0xff0000);
    shape
}

async fn shadows(backends: Backends) {
    let mut app = open(backends).await;
    let simple = DropShadowFilter {
        offset: [14., 0.],
        blur: 1.5,
        quality: 1,
        color: [0, 255, 0],
        ..Default::default()
    };
    // A 2-pixel kernel has four equally weighted samples at integer offsets.
    for (shadow_only, chained) in [(false, false), (true, false), (false, true)] {
        let mut stack = vec![
            DropShadowFilter {
                shadow_only,
                ..simple
            }
            .filter(),
        ];
        if chained {
            stack.push(AlphaFilter::new(0.5).filter());
        }
        let image = capture(&mut app, square(), stack).await;
        let red = [255, 0, 0, if chained { 128 } else { 255 }];
        let alpha = if chained { 64 } else { 128 };
        let green = [0, 255, 0, alpha];
        assert_eq!(
            pixel(&image, 28, 28),
            if shadow_only { [0; 4] } else { red }
        );
        assert_eq!(pixel(&image, 50, 28), if shadow_only { green } else { red });
        assert_eq!(pixel(&image, 60, 28), green);
        assert_eq!(pixel(&image, 68, 28), [0, 255, 0, alpha / 2]);
        assert_eq!(pixel(&image, 70, 40), [0, 255, 0, alpha / 4]);
        assert_eq!(pixel(&image, 72, 40), [0; 4]);
    }

    // Both demo qualities. Use a tall rectangle and compare a horizontal
    // scan line with a 1D convolution, away from both vertical boundaries.
    for quality in [3, 10] {
        let shadow = DropShadowFilter {
            offset: [-10., 0.],
            blur: 4.,
            quality,
            shadow_only: true,
            ..Default::default()
        };
        let shape = Graphics::new();
        shape.rect(40., 0., 24., 64.).fill(0xffffff);
        let image = capture(&mut app, shape, vec![shadow.filter()]).await;
        let mut row: [f64; 96] =
            std::array::from_fn(|x| if (30..54).contains(&x) { 128. } else { 0. });
        for i in 0..quality {
            let r = 4.5 - 4. * f64::from(i) / f64::from(quality);
            let lerp = |x: f64| {
                let x = x.clamp(0., 95.);
                row[x.floor() as usize] * (1. - x.fract()) + row[x.ceil() as usize] * x.fract()
            };
            row =
                std::array::from_fn(|x| ((lerp(x as f64 - r) + lerp(x as f64 + r)) * 0.5).round());
        }
        for (x, expected) in row.into_iter().enumerate() {
            let [r, g, b, a] = pixel(&image, x, 32);
            assert_eq!([r, g, b], [0; 3]);
            // Linear interpolation may use a different subpixel precision.
            assert!(
                a.abs_diff(expected as u8) <= 2,
                "{quality} passes at {x}: {a} vs {expected}"
            );
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
#[cfg_attr(not(target_os = "macos"), ignore = "needs a GPU")]
fn native() {
    pollster::block_on(shadows(Backends::all()));
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen_test::wasm_bindgen_test]
async fn webgpu() {
    shadows(Backends::BROWSER_WEBGPU).await;
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen_test::wasm_bindgen_test]
async fn webgl2() {
    shadows(Backends::GL).await;
}

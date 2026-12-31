//! Applications with the real renderer, on each backend.

use std::rc::Rc;
use std::time::Duration;

use rpixi::app::{App, AppOptions, Context, UpdatePriority};
use rpixi_core::color::Color;
use rpixi_core::interface::{
    CaptureOptions, CapturedImage, NodeId, NodeKind, RenderError, RenderOptions, RenderTarget,
    TextureDescriptor,
};
use rpixi_core::scene::Sprite;
use rpixi_core::shapes::Rectangle;
use rpixi_render::gpu::GpuOptions;
use rpixi_render::registry::ManualClock;
use rpixi_render::wgpu::Backends;
use rpixi_render::{GenerateTextureOptions, RendererOptions};

use crate::support::{Log, square};

const TIMEOUT: Duration = Duration::from_secs(20);

pub fn options(backends: Backends) -> AppOptions<'static> {
    AppOptions {
        renderer: RendererOptions {
            width: 4.0,
            height: 2.0,
            gpu: GpuOptions {
                backends,
                ..GpuOptions::default()
            },
            ..RendererOptions::default()
        },
        background: Color::new("blue").unwrap(),
        ..AppOptions::default()
    }
}

/// A letter for each pixel.
pub fn rows(image: &CapturedImage) -> Vec<String> {
    let letter = |pixel: &[u8; 4]| match pixel {
        [255, 0, 0, 255] => 'R',
        [0, 255, 0, 255] => 'G',
        [0, 0, 255, 255] => 'B',
        [_, _, _, 0] => '.',
        _ => '?',
    };
    image
        .pixels
        .chunks_exact(4 * image.width as usize)
        .map(|row| row.as_chunks::<4>().0.iter().map(letter).collect())
        .collect()
}

/// Draws the node into an image as large as the screen, and leaves its rows in the log.
fn capture(cx: &mut Context<'_>, node: NodeId, log: &Log<Result<Vec<String>, RenderError>>) {
    let options = CaptureOptions {
        width: 4,
        height: 2,
        clear: [0.0; 4],
        transform: None,
        antialias: false,
        timeout: TIMEOUT,
    };
    let image = cx.capture(node, 1.0, &options);
    let log = log.clone();
    cx.spawn(image, move |_, image| {
        log.add(image.map(|image| rows(&image)))
    });
}

/// A callback draws a part of the scene into two textures. The stage shows them in the same frame.
async fn textures_are_drawn_and_shown_in_one_frame(backends: Backends) {
    let clock = ManualClock::default();
    let mut options = options(backends);
    options.renderer.clock = Rc::new(clock.clone());
    let mut app = App::open(options).await.unwrap();
    let log = Log::default();
    let group = app.with(|cx| {
        let stage = cx.app.stage();
        let group = cx.scene.create(NodeKind::Container);
        square(cx.scene, group, 1, [255, 0, 0, 255]);
        let green = square(cx.scene, group, 1, [0, 255, 0, 255]);
        cx.scene.set_position(green, (0.0, 1.0)).unwrap();
        let target = cx
            .scene
            .textures
            .create_target(TextureDescriptor::new(2, 2));
        let target = target.unwrap();
        let shown = cx.scene.create(Sprite::new(target));
        cx.scene.add_child(stage, shown).unwrap();
        cx.app
            .ticker
            .add_once(UpdatePriority::NORMAL, move |cx, _| {
                let options = RenderOptions {
                    target: RenderTarget::texture(target),
                    ..RenderOptions::default()
                };
                cx.render(group, &options).unwrap();
                let region = Rectangle::new(0.0, 1.0, 1.0, 1.0);
                let texture = cx.generate_texture(group, &GenerateTextureOptions::new(region));
                let sprite = cx.scene.create(Sprite::new(texture.unwrap()));
                cx.scene.add_child(cx.app.stage(), sprite).unwrap();
                cx.scene.set_position(sprite, (2.0, 0.0)).unwrap();
            });
        // After the stage.
        let log = log.clone();
        cx.app
            .ticker
            .add_once(UpdatePriority::UTILITY, move |cx, _| {
                capture(cx, cx.app.stage(), &log);
            });
        group
    });
    // Without a window, the stage is not drawn into the screen, but everything else works.
    clock.advance(16.0);
    let frame = app.frame().unwrap();
    assert!(!frame.is_presented && frame.report.errors.is_empty());
    app.with(|cx| cx.scene.set_visible(group, false).unwrap());
    app.settled().await;
    let expected = vec!["R.G.".to_owned(), "G...".to_owned()];
    assert_eq!(log.take(), [Ok(expected)]);
    app.with(|cx| {
        let renderer = cx.app.wgpu().unwrap();
        assert_eq!(renderer.gpu().take_errors(), [""; 0]);
    });
}

macro_rules! on_all_backends {
    ($($name:ident),* $(,)?) => {
        #[cfg(not(target_arch = "wasm32"))]
        mod native {
            $(
                #[test]
                #[cfg_attr(not(target_os = "macos"), ignore = "needs a GPU")]
                fn $name() {
                    pollster::block_on(super::$name(rpixi_render::wgpu::Backends::all()));
                }
            )*
        }
        #[cfg(target_arch = "wasm32")]
        mod webgpu {
            $(
                #[wasm_bindgen_test::wasm_bindgen_test]
                async fn $name() {
                    super::$name(rpixi_render::wgpu::Backends::BROWSER_WEBGPU).await;
                }
            )*
        }
        #[cfg(target_arch = "wasm32")]
        mod webgl2 {
            $(
                #[wasm_bindgen_test::wasm_bindgen_test]
                async fn $name() {
                    super::$name(rpixi_render::wgpu::Backends::GL).await;
                }
            )*
        }
    };
}

#[cfg(target_arch = "wasm32")]
pub(crate) use on_all_backends;

on_all_backends!(textures_are_drawn_and_shown_in_one_frame);

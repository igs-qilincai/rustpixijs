//! Draws skeletons on real GPUs and looks at the pixels: natively, and in Chrome with WebGPU and WebGL2.

#[cfg(target_arch = "wasm32")]
wasm_bindgen_test::wasm_bindgen_test_configure!(run_in_browser);

#[path = "../common/mod.rs"]
mod common;
mod loss;
mod slots;
mod two_color;

use std::time::Duration;

use rpixi_core::interface::{
    CaptureOptions, FrameInput, NodeId, NodeKind, Renderer, SamplerStyle, ScaleMode,
    TextureDescriptor, TextureId, WrapMode,
};
use rpixi_core::scene::Scene;
use rpixi_render::gpu::{GpuOptions, Screen};
use rpixi_render::wgpu::Backends;
use rpixi_render::{RendererOptions, WgpuRenderer};

/// Makes a test for each backend out of `async fn name(backend: Backends)`.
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

pub(crate) use on_all_backends;

struct Stage {
    scene: Scene,
    root: NodeId,
    renderer: WgpuRenderer,
}

impl Stage {
    async fn new(backends: Backends) -> Self {
        Self::on(backends, None).await
    }

    async fn on(backends: Backends, screen: Option<Screen<'static>>) -> Self {
        let mut renderer = WgpuRenderer::new(RendererOptions {
            screen,
            width: 32.0,
            height: 40.0,
            gpu: GpuOptions {
                backends,
                ..GpuOptions::default()
            },
            ..RendererOptions::default()
        })
        .await
        .expect("a GPU");
        rpixi_spine::register(renderer.extensions());
        let mut scene = Scene::new();
        let root = scene.create(NodeKind::Container);
        Self {
            scene,
            root,
            renderer,
        }
    }

    /// Without filtering, and with straight alpha.
    fn texture(&mut self, width: u32, height: u32, pixels: &[[u8; 4]]) -> TextureId {
        let descriptor = TextureDescriptor {
            style: SamplerStyle::new(WrapMode::ClampToEdge, ScaleMode::Nearest),
            ..TextureDescriptor::new(width, height)
        };
        let pixels = pixels.as_flattened().to_vec();
        let texture = self.scene.textures.create(descriptor, pixels);
        texture.expect("a texture")
    }

    /// The pixels from the top left corner on, with colors that are premultiplied as far as 8 bits allow it.
    async fn capture(&mut self, width: u32, height: u32) -> Vec<[f32; 4]> {
        let report = self.scene.update(&FrameInput {
            root: self.root,
            resolution: 1.0,
            delta_ms: 16.0,
        });
        assert!(report.errors.is_empty(), "{:?}", report.errors);
        let options = CaptureOptions {
            width,
            height,
            clear: [0.0; 4],
            transform: None,
            antialias: false,
            timeout: Duration::from_secs(20),
        };
        let mut frame = self.scene.render_frame().expect("a frame");
        let image = self.renderer.capture(&mut frame, &options).await;
        let image = image.expect("an image");
        let (pixels, _) = image.pixels.as_chunks::<4>();
        pixels
            .iter()
            .map(|pixel| {
                let [red, green, blue, alpha] = pixel.map(f32::from);
                [red, green, blue, 255.0].map(|channel| channel * alpha / 255.0)
            })
            .collect()
    }
}

//! Runs every test on each backend and compares pixels as text.

use std::time::Duration;

use rpixi_core::interface::testing::FrameBuilder;
use rpixi_core::interface::{
    CaptureOptions, CapturedImage, ContractError, ElementDesc, ElementKey, GeometryRef,
    InstructionWriter, NodeState, RenderError, RenderGroup, RenderGroupId, RenderOptions,
    RenderTarget, Renderer, SamplerStyle, ScaleMode, TextureDescriptor, TextureId, TextureLibrary,
    WrapMode,
};
use rpixi_core::math::Matrix;
use rpixi_core::shapes::Rectangle;
use rpixi_render::gpu::GpuOptions;
use rpixi_render::wgpu::Backends;
use rpixi_render::{RendererOptions, WgpuRenderer};

/// Makes a test for each backend out of `async fn name(backend: Backends)`.
macro_rules! on_all_backends {
    // wasm-bindgen-test expects the raw string token in #[ignore], without a literal fragment's group.
    ($($(#[ignore_webgl2 = $reason:tt])? $name:ident),* $(,)?) => {
        #[cfg(not(target_arch = "wasm32"))]
        mod native {
            $(
                #[test]
                #[cfg_attr(not(target_os = "macos"), ignore = "needs a GPU")]
                fn $name() {
                    crate::harness::block_on(super::$name(rpixi_render::wgpu::Backends::all()));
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
                $(#[ignore = $reason])?
                async fn $name() {
                    super::$name(rpixi_render::wgpu::Backends::GL).await;
                }
            )*
        }
    };
}

pub(crate) use on_all_backends;

#[cfg(not(target_arch = "wasm32"))]
pub fn block_on<T>(future: impl Future<Output = T>) -> T {
    let mut future = std::pin::pin!(future);
    let mut context = std::task::Context::from_waker(std::task::Waker::noop());
    loop {
        if let std::task::Poll::Ready(value) = future.as_mut().poll(&mut context) {
            return value;
        }
    }
}

pub fn options(backends: Backends) -> RendererOptions<'static> {
    RendererOptions {
        gpu: GpuOptions {
            backends,
            #[cfg(target_arch = "wasm32")]
            filter_webgl_calls: crate::webgl::filter(),
            ..GpuOptions::default()
        },
        ..RendererOptions::default()
    }
}

pub async fn open(backends: Backends) -> WgpuRenderer {
    WgpuRenderer::new(options(backends)).await.unwrap()
}

pub const TIMEOUT: Duration = Duration::from_secs(20);

/// An image without antialiasing on a transparent background.
pub const fn image(width: u32, height: u32) -> CaptureOptions {
    CaptureOptions {
        width,
        height,
        clear: [0.0; 4],
        transform: None,
        antialias: false,
        timeout: TIMEOUT,
    }
}

/// A frame made by hand and what to draw it with.
pub struct Stage {
    pub builder: FrameBuilder,
    pub renderer: WgpuRenderer,
}

impl Stage {
    pub async fn new(backends: Backends) -> Self {
        Self::with(options(backends)).await
    }

    pub async fn with(options: RendererOptions<'_>) -> Self {
        Self {
            builder: FrameBuilder::new(),
            renderer: WgpuRenderer::new(options).await.unwrap(),
        }
    }

    pub fn write(
        &mut self,
        write: impl FnOnce(&mut InstructionWriter) -> Result<(), ContractError>,
    ) {
        let root = self.builder.root();
        self.write_group(root, write);
    }

    pub fn write_group(
        &mut self,
        group: RenderGroupId,
        write: impl FnOnce(&mut InstructionWriter) -> Result<(), ContractError>,
    ) {
        assert_eq!(self.builder.write(group, write), []);
    }

    pub fn group(&mut self, id: RenderGroupId) -> &mut RenderGroup {
        self.builder.groups.get_mut(id).unwrap()
    }

    pub fn root(&mut self) -> &mut RenderGroup {
        let root = self.builder.root();
        self.group(root)
    }

    pub async fn capture_with(&mut self, options: &CaptureOptions) -> CapturedImage {
        let mut frame = self.builder.frame();
        let image = self.renderer.capture(&mut frame, options).await.unwrap();
        assert_eq!((image.width, image.height), (options.width, options.height));
        image
    }

    pub async fn capture(&mut self, width: u32, height: u32) -> CapturedImage {
        self.capture_with(&image(width, height)).await
    }

    /// Draws into a texture of the library.
    pub fn render_to(
        &mut self,
        id: TextureId,
        clear: Option<[f32; 4]>,
        transform: Option<Matrix>,
    ) -> Result<(), RenderError> {
        let options = RenderOptions {
            target: target(id),
            clear,
            transform,
        };
        self.renderer.render(&mut self.builder.frame(), &options)
    }

    pub async fn read(&mut self, id: TextureId) -> CapturedImage {
        let library = &self.builder.textures;
        let image = self.renderer.read_texture(library, id, None, TIMEOUT);
        image.await.unwrap()
    }
}

pub const fn target(id: TextureId) -> RenderTarget {
    RenderTarget::texture(id)
}

pub const NEAREST: SamplerStyle = SamplerStyle::new(WrapMode::ClampToEdge, ScaleMode::Nearest);

/// An image with nearest filtering.
pub fn texture(library: &mut TextureLibrary, width: u32, pixels: &[[u8; 4]]) -> TextureId {
    let height = pixels.len() as u32 / width;
    let descriptor = TextureDescriptor {
        style: NEAREST,
        ..TextureDescriptor::new(width, height)
    };
    library
        .create(descriptor, pixels.as_flattened().to_vec())
        .unwrap()
}

pub const WHOLE: [[f32; 2]; 4] = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];

pub fn quad(key: u64, [x, y, width, height]: [f32; 4]) -> ElementDesc<'static> {
    let rect = Rectangle::new(x, y, width, height);
    ElementDesc::new(ElementKey(key), GeometryRef::Quad { rect, uvs: WHOLE })
}

/// A quad with a texture.
pub fn sprite(key: u64, area: [f32; 4], texture: TextureId) -> ElementDesc<'static> {
    ElementDesc {
        texture: Some(texture),
        ..quad(key, area)
    }
}

pub fn colored(key: u64, area: [f32; 4], color: [f32; 4]) -> ElementDesc<'static> {
    ElementDesc {
        color: rpixi_core::interface::ElementColor::Uniform(color),
        ..quad(key, area)
    }
}

/// Writes one node with some elements.
pub fn draw(
    writer: &mut InstructionWriter,
    node: NodeState,
    elements: &[ElementDesc<'_>],
) -> Result<(), ContractError> {
    writer.begin_node(node);
    for element in elements {
        writer.element(element)?;
    }
    Ok(())
}

pub const RED: [u8; 4] = [255, 0, 0, 255];
pub const GREEN: [u8; 4] = [0, 255, 0, 255];
pub const BLUE: [u8; 4] = [0, 0, 255, 255];
pub const WHITE: [u8; 4] = [255; 4];

/// One letter per pixel: `R`, `G`, `B`, `W` for opaque colors, a small one if alpha is one half, a dot for transparent
/// pixels, and `?` for everything else. Channels may differ by one.
pub fn rows(image: &CapturedImage) -> Vec<String> {
    let names = [
        ('R', RED),
        ('G', GREEN),
        ('B', BLUE),
        ('W', WHITE),
        ('K', [0, 0, 0, 255]),
    ];
    let is = |pixel: &[u8; 4], color: [u8; 4]| {
        let mut channels = pixel.iter().zip(color);
        channels.all(|(a, b)| a.abs_diff(b) <= 1)
    };
    let name = |pixel: &[u8; 4]| {
        if pixel == &[0; 4] {
            return '.';
        }
        for (name, [r, g, b, _]) in names {
            if is(pixel, [r, g, b, 255]) {
                return name;
            }
            if is(pixel, [r, g, b, 128]) {
                return name.to_ascii_lowercase();
            }
        }
        '?'
    };
    image
        .pixels
        .chunks(image.width as usize * 4)
        .map(|row| row.as_chunks::<4>().0.iter().map(name).collect())
        .collect()
}

pub fn pixel(image: &CapturedImage, x: u32, y: u32) -> [u8; 4] {
    let start = (y * image.width + x) as usize * 4;
    image.pixels[start..start + 4].try_into().unwrap()
}

#[track_caller]
pub fn assert_near(actual: [u8; 4], expected: [u8; 4], tolerance: u8) {
    let mut channels = actual.iter().zip(expected);
    assert!(
        channels.all(|(a, b)| a.abs_diff(b) <= tolerance),
        "{actual:?} instead of {expected:?}"
    );
}

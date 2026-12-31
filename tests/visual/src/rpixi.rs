//! The real renderer as an [`Engine`].
//!
//! So far, a stage is a list of sprites that become the instructions of a single render group. Scenes that need more
//! have to wait for the scene graph, which W2.5 connects here.

use std::time::Duration;

use rpixi_core::color::Color;
use rpixi_core::interface::testing::FrameBuilder;
use rpixi_core::interface::{
    Backend as UsedBackend, CaptureOptions, ElementDesc, ElementKey, GeometryRef, NodeState,
    Renderer, SamplerStyle, ScaleMode, TextureDescriptor, WrapMode,
};
use rpixi_core::shapes::Rectangle;
use rpixi_render::batch::Sprite;
use rpixi_render::gpu::{GpuOptions, Screen};
use rpixi_render::wgpu::{self, FilterMode};
use rpixi_render::{RendererOptions, WgpuRenderer};

use crate::engine::{Backend, Engine, EngineInfo, SceneError, Setup};
use crate::fault::{Fault, injected};
use crate::frame::Frame;

pub struct RpixiEngine {
    renderer: WgpuRenderer,
    info: EngineInfo,
}

/// Tightly packed RGBA8 whose alpha is not premultiplied.
#[derive(Debug, Clone)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub filter: FilterMode,
}

/// Everything lives on the CPU until the capture, so tests can look at a scene without a GPU.
#[derive(Debug, Clone)]
pub struct RpixiStage {
    setup: Setup,
    images: Vec<Image>,
    sprites: Vec<Sprite>,
    draw_calls: Option<usize>,
}

impl RpixiStage {
    pub fn new(setup: &Setup) -> Self {
        Self {
            setup: *setup,
            images: Vec::new(),
            sprites: Vec::new(),
            draw_calls: None,
        }
    }

    /// Returns the index by which sprites refer to the image.
    pub fn image(&mut self, image: Image) -> usize {
        self.images.push(image);
        self.images.len() - 1
    }

    /// Draws above everything drawn so far.
    pub fn sprite(&mut self, sprite: Sprite) {
        self.sprites.push(sprite);
    }

    /// Fails the capture if the sprites are not split into this many batches.
    pub fn expect_draw_calls(&mut self, count: usize) {
        self.draw_calls = Some(count);
    }
}

impl Engine for RpixiEngine {
    const NAME: &'static str = "rpixi";

    type Stage = RpixiStage;

    async fn open(backend: Backend) -> Result<Self, SceneError> {
        let backend = match (injected(), backend) {
            (Some(Fault::Fallback), Backend::WebGpu) => Backend::WebGl2,
            (Some(Fault::Fallback), Backend::WebGl2) => Backend::WebGpu,
            _ => backend,
        };
        open(backend)
            .await
            .map_err(|message| SceneError::Backend { backend, message })
    }

    fn info(&self) -> EngineInfo {
        self.info.clone()
    }

    /// Nothing has to be done for `Setup::depth`, because targets get a depth buffer as soon as something needs one.
    async fn stage(&mut self, setup: &Setup) -> Result<RpixiStage, SceneError> {
        Ok(RpixiStage::new(setup))
    }

    async fn capture(&mut self, mut stage: RpixiStage) -> Result<Frame, SceneError> {
        if let Some(fault) = injected() {
            show(fault, &mut stage);
        }
        let result = draw(&mut self.renderer, &stage).await;
        // Browsers report some errors late, and they explain a failed capture better than what it reports itself.
        let mut problems = self.renderer.gpu().take_errors();
        problems.extend(self.renderer.lost());
        match result {
            Ok(frame) if problems.is_empty() => Ok(frame),
            Ok(_) => Err(SceneError::Engine(problems.join("; "))),
            Err(error) => {
                problems.insert(0, error.to_string());
                Err(SceneError::Engine(problems.join("; ")))
            }
        }
    }
}

/// Opens exactly the asked backend, without the fallback a game would want.
async fn open(backend: Backend) -> Result<RpixiEngine, String> {
    #[cfg(target_arch = "wasm32")]
    let screen = Some(Screen::Canvas(crate::web::create_canvas()?));
    #[cfg(not(target_arch = "wasm32"))]
    let screen: Option<Screen<'_>> = None;
    let options = RendererOptions {
        screen,
        gpu: GpuOptions {
            backends: match backend {
                Backend::Metal => wgpu::Backends::METAL,
                Backend::WebGpu => wgpu::Backends::BROWSER_WEBGPU,
                Backend::WebGl2 => wgpu::Backends::GL,
            },
            ..GpuOptions::default()
        },
        ..RendererOptions::default()
    };
    let renderer = WgpuRenderer::new(options)
        .await
        .map_err(|error| error.to_string())?;
    let info = renderer.info();
    let used = match info.backend {
        UsedBackend::Metal => Backend::Metal,
        UsedBackend::WebGpu => Backend::WebGpu,
        UsedBackend::WebGl2 => Backend::WebGl2,
        other => return Err(format!("wgpu opened {other:?} instead")),
    };
    #[cfg(target_arch = "wasm32")]
    let adapter = if info.adapter.is_empty() {
        // wgpu only passes on the description, which Chrome leaves empty.
        crate::web::adapter(used)
            .await
            .map_err(|error| error.to_string())?
    } else {
        info.adapter.clone()
    };
    #[cfg(not(target_arch = "wasm32"))]
    let adapter = info.adapter.clone();
    Ok(RpixiEngine {
        info: EngineInfo {
            backend: used,
            adapter,
        },
        renderer,
    })
}

async fn draw(
    renderer: &mut WgpuRenderer,
    stage: &RpixiStage,
) -> Result<Frame, Box<dyn std::error::Error>> {
    let mut frame = FrameBuilder::new();
    let mut textures = Vec::new();
    for image in &stage.images {
        let scale_mode = match image.filter {
            FilterMode::Nearest => ScaleMode::Nearest,
            FilterMode::Linear => ScaleMode::Linear,
        };
        let descriptor = TextureDescriptor {
            style: SamplerStyle::new(WrapMode::ClampToEdge, scale_mode),
            ..TextureDescriptor::new(image.width, image.height)
        };
        textures.push(frame.textures.create(descriptor, image.rgba.clone())?);
    }
    let nodes: Vec<_> = stage.sprites.iter().map(|_| frame.node()).collect();
    let root = frame.root();
    let problems = frame.write(root, |writer| {
        for (sprite, node) in stage.sprites.iter().zip(nodes) {
            let [r, g, b] = sprite.tint.to_uint8_rgb_array();
            writer.begin_node(NodeState {
                transform: sprite.transform,
                tint: [r, g, b],
                alpha: sprite.alpha,
                ..node
            });
            let Rectangle {
                x,
                y,
                width,
                height,
            } = sprite.frame;
            let (right, bottom) = (x + width, y + height);
            let geometry = GeometryRef::Quad {
                rect: Rectangle::new(0.0, 0.0, sprite.size.x, sprite.size.y),
                uvs: [[x, y], [right, y], [right, bottom], [x, bottom]],
            };
            writer.element(&ElementDesc {
                texture: textures.get(sprite.texture).copied(),
                ..ElementDesc::new(ElementKey(0), geometry)
            })?;
        }
        Ok(())
    });
    if !problems.is_empty() {
        return Err(format!("{problems:?}").into());
    }

    let Setup {
        width,
        height,
        background: [r, g, b],
        antialias,
        ..
    } = stage.setup;
    let options = CaptureOptions {
        width,
        height,
        clear: [r, g, b, 255].map(|channel| f32::from(channel) / 255.0),
        transform: None,
        antialias,
        timeout: Duration::from_secs(10),
    };
    let image = renderer.capture(&mut frame.frame(), &options);
    if let Some(expected) = stage.draw_calls {
        let actual = renderer.stats().draw_calls as usize;
        if actual != expected {
            return Err(format!("{actual} draw calls instead of {expected}").into());
        }
    }
    let image = image.await?;
    Ok(Frame::new(image.width, image.height, image.pixels)?)
}

fn show(fault: Fault, stage: &mut RpixiStage) {
    let images = stage.images.len();
    let middle = stage.sprites.len() / 2;
    let Some(sprite) = stage.sprites.get_mut(middle) else {
        return;
    };
    match fault {
        Fault::MissingSprite => {
            stage.sprites.remove(middle);
        }
        Fault::WrongTexture => sprite.texture = (sprite.texture + 1) % images.max(1),
        Fault::MovedSprite => sprite.transform.tx += 1.0,
        Fault::WrongTint => {
            let [r, g, b] = sprite.tint.to_uint8_rgb_array();
            sprite.tint = Color::new([r, g ^ 0x20, b]).unwrap_or_default();
        }
        // The others belong to the test double.
        _ => {}
    }
}

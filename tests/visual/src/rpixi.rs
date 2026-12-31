//! The real renderer as an [`Engine`].
//!
//! So far `rpixi-render` draws lists of sprites, so a stage is such a list. Scenes that need more have to
//! wait for the scene graph, which W2.5 connects here.

use rpixi_core::color::Color;
use rpixi_render::batch::{DrawTarget, Sprite, SpriteRenderer};
use rpixi_render::extract::{create_target, read_texture};
use rpixi_render::gpu::{Gpu, GpuOptions};
use rpixi_render::texture::Texture;
use rpixi_render::wgpu::{self, FilterMode};

use crate::engine::{Backend, Engine, EngineInfo, SceneError, Setup};
use crate::fault::{Fault, injected};
use crate::frame::Frame;

pub struct RpixiEngine {
    gpu: Gpu,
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

    async fn stage(&mut self, setup: &Setup) -> Result<RpixiStage, SceneError> {
        if setup.antialias || setup.depth {
            let message = "antialiasing and depth buffers are not implemented yet";
            return Err(SceneError::Engine(message.to_owned()));
        }
        Ok(RpixiStage::new(setup))
    }

    async fn capture(&mut self, mut stage: RpixiStage) -> Result<Frame, SceneError> {
        if let Some(fault) = injected() {
            show(fault, &mut stage);
        }
        let result = draw(&self.gpu, &stage).await;
        // They explain a failed capture better than what it reports itself.
        let mut problems = self.gpu.take_errors();
        problems.extend(self.gpu.lost_reason());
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

impl Drop for RpixiEngine {
    fn drop(&mut self) {
        self.gpu.destroy();
    }
}

/// Opens exactly the asked backend, without the fallback a game would want.
async fn open(backend: Backend) -> Result<RpixiEngine, String> {
    let options = GpuOptions {
        backends: match backend {
            Backend::Metal => wgpu::Backends::METAL,
            Backend::WebGpu => wgpu::Backends::BROWSER_WEBGPU,
            Backend::WebGl2 => wgpu::Backends::GL,
        },
        optional_features: wgpu::Features::empty(),
    };
    #[cfg(target_arch = "wasm32")]
    let canvas = match backend {
        // Its adapter can only be found through a canvas.
        Backend::WebGl2 => Some(crate::web::create_canvas()?),
        _ => None,
    };
    #[cfg(target_arch = "wasm32")]
    let opened = match canvas {
        Some(canvas) => {
            let create = move |instance: &wgpu::Instance| {
                instance.create_surface(wgpu::SurfaceTarget::Canvas(canvas.clone()))
            };
            Gpu::open(&options, Some(&create)).await
        }
        None => Gpu::open(&options, None).await,
    };
    #[cfg(not(target_arch = "wasm32"))]
    let opened = Gpu::open(&options, None).await;

    let (gpu, _) = opened.map_err(|error| error.to_string())?;
    let adapter = gpu.adapter.get_info();
    let used = match adapter.backend {
        wgpu::Backend::Metal => Backend::Metal,
        wgpu::Backend::BrowserWebGpu => Backend::WebGpu,
        wgpu::Backend::Gl => Backend::WebGl2,
        other => return Err(format!("wgpu opened {other:?} instead")),
    };
    #[cfg(target_arch = "wasm32")]
    let adapter = match adapter.name {
        // wgpu only passes on the description, which Chrome leaves empty.
        name if name.is_empty() => crate::web::adapter(used)
            .await
            .map_err(|error| error.to_string())?,
        name => name,
    };
    #[cfg(not(target_arch = "wasm32"))]
    let adapter = adapter.name;
    Ok(RpixiEngine {
        gpu,
        info: EngineInfo {
            backend: used,
            adapter,
        },
    })
}

async fn draw(gpu: &Gpu, stage: &RpixiStage) -> Result<Frame, Box<dyn std::error::Error>> {
    let Setup {
        width,
        height,
        background,
        ..
    } = stage.setup;
    let textures = stage
        .images
        .iter()
        .map(|image| Texture::from_rgba8(gpu, image.width, image.height, &image.rgba, image.filter))
        .collect::<Result<Vec<_>, _>>()?;
    let target = create_target(gpu, width, height)?;
    let renderer = SpriteRenderer::new(gpu, target.format())?;
    let view = target.create_view(&wgpu::TextureViewDescriptor::default());
    let stats = renderer.draw(
        gpu,
        DrawTarget {
            view: &view,
            width,
            height,
            clear: Color::new(background)?,
            timestamp_writes: None,
        },
        &textures,
        &stage.sprites,
    )?;
    if let Some(expected) = stage.draw_calls
        && stats.draw_calls != expected
    {
        let actual = stats.draw_calls;
        return Err(format!("{actual} draw calls instead of {expected}").into());
    }
    let pixels = read_texture(gpu, &target).await?;
    Ok(Frame::new(pixels.width, pixels.height, pixels.data)?)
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

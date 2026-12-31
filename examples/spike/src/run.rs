//! What the desktop and the browser build have in common.

use std::time::Duration;

use rpixi_core::interface::testing::FrameBuilder;
use rpixi_core::interface::{
    CaptureOptions, CapturedImage, RenderError, RenderOptions, RenderTarget, Renderer,
};
use rpixi_render::gpu::Gpu;
use rpixi_render::{WgpuRenderer, wgpu};

use crate::scene::Scene;

pub type Error = Box<dyn std::error::Error>;

/// A scene as the renderer gets it.
pub struct LoadedScene {
    pub scene: Scene,
    frame: FrameBuilder,
}

pub struct Capture {
    pub image: CapturedImage,
    pub draw_calls: u32,
    /// Deviations from the expected picture; empty if there are none.
    pub problems: Vec<String>,
}

impl LoadedScene {
    pub fn new(name: &str) -> Result<Self, Error> {
        let scene = Scene::by_name(name).ok_or_else(|| format!("unknown scene {name:?}"))?;
        let frame = scene.frame()?;
        Ok(Self { scene, frame })
    }

    /// Renders offscreen and reads the result back.
    pub async fn capture(&mut self, renderer: &mut WgpuRenderer) -> Result<Capture, Error> {
        let options = CaptureOptions {
            width: self.scene.width,
            height: self.scene.height,
            clear: self.scene.clear,
            transform: None,
            antialias: false,
            timeout: Duration::from_secs(10),
        };
        let image = renderer.capture(&mut self.frame.frame(), &options);
        let draw_calls = renderer.stats().draw_calls;
        let image = image.await?;
        let problems = self.scene.verify(draw_calls, &image);
        Ok(Capture {
            image,
            draw_calls,
            problems,
        })
    }

    /// Draws into the window or canvas, which gets the size of the scene.
    pub fn draw(&mut self, renderer: &mut WgpuRenderer) -> Result<(), RenderError> {
        let Scene { width, height, .. } = self.scene;
        renderer.resize(width as f32, height as f32, 1.0);
        let options = RenderOptions {
            target: RenderTarget::Screen,
            clear: Some(self.scene.clear),
            transform: None,
        };
        renderer.render(&mut self.frame.frame(), &options)
    }
}

/// Tries sizes that a screen can and cannot have, and returns the deviations.
pub fn check_screen_sizes(renderer: &mut WgpuRenderer) -> Vec<String> {
    let max = renderer.info().max_texture_size;
    let mut problems = Vec::new();
    let mut frame = FrameBuilder::new();
    let options = RenderOptions {
        target: RenderTarget::Screen,
        clear: Some([0.0; 4]),
        transform: None,
    };
    let too_large = |width, height| Err(RenderError::Size { width, height });
    for (width, height, expected) in [
        (0, 1, Ok(())),
        (1, 0, Ok(())),
        (max + 1, 1, too_large(max + 1, 1)),
        (1, max + 1, too_large(1, max + 1)),
        (max, 1, Ok(())),
        (1, max, Ok(())),
    ] {
        renderer.resize(width as f32, height as f32, 1.0);
        let result = renderer.render(&mut frame.frame(), &options);
        if result != expected {
            problems.push(format!("{width}x{height}: {result:?}"));
        }
    }
    problems
}

/// Name and value pairs that describe the device.
pub fn describe(gpu: &Gpu) -> Vec<(&'static str, String)> {
    let info = gpu.adapter().get_info();
    let limits = gpu.adapter().limits();
    let flags = gpu.adapter().get_downlevel_capabilities().flags;
    let has_timestamps = gpu.features().contains(wgpu::Features::TIMESTAMP_QUERY);
    vec![
        ("backend", format!("{:?}", info.backend)),
        ("adapter", info.name),
        ("driver", info.driver),
        ("skipped", gpu.skipped_backends().join(" | ")),
        (
            "maxTextureSize",
            limits.max_texture_dimension_2d.to_string(),
        ),
        (
            "maxSampledTextures",
            limits.max_sampled_textures_per_shader_stage.to_string(),
        ),
        (
            "missingDownlevelFlags",
            format!("{:?}", wgpu::DownlevelFlags::compliant() - flags),
        ),
        ("timestampQuery", has_timestamps.to_string()),
    ]
}

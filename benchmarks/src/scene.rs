//! What all scenes have in common.

use std::collections::HashMap;
use std::time::Duration;

use rpixi::app::{AppOptions, Context};
use rpixi_core::interface::{
    CapturedImage, LocalFuture, NodeId, RenderError, RenderOptions, RenderTarget, Renderer,
    TextureDescriptor, TextureId,
};
use rpixi_render::gpu::GpuOptions;
use rpixi_render::{RendererOptions, wgpu};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::scenes;

pub type Error = Box<dyn std::error::Error>;

/// Width and height of everything that is drawn.
pub const SIZE: [u32; 2] = [1280, 720];

/// What a scene does once it is there.
pub trait Content {
    /// What an application does before frame `step`, which starts with 1. Time never matters, only the number.
    fn change(&mut self, cx: &mut Context<'_>, step: u32) -> Result<(), Error>;

    /// All texts, if `scene.json` says that these are compared instead of pixels.
    fn blocks(&self, _cx: &mut Context<'_>) -> Vec<Block> {
        Vec::new()
    }
}

/// A text as it was laid out.
#[derive(Serialize)]
pub struct Block {
    pub text: String,
    /// Of the font.
    pub size: f32,
    pub lines: usize,
    pub width: f32,
    pub height: f32,
}

/// Fills the stage. `pixi.js` in the directory of the scene exports the same as `create`.
pub type Create = fn(&mut Context<'_>, NodeId, &Options) -> Result<Box<dyn Content>, Error>;

/// Which scene, and in which way. The driver writes this from `scene.json`.
#[derive(Clone, Debug, Deserialize)]
pub struct Options {
    pub scene: String,
    /// How many objects the scene has.
    pub count: usize,
    /// What the variant says in `scene.json`.
    #[serde(default)]
    params: serde_json::Value,
    #[serde(default)]
    pub antialias: bool,
    /// Ordinary picture checks keep the renderer defaults.
    #[serde(default, rename = "suspendGc")]
    pub suspend_gc: bool,
    /// What `scene.json` names in `files`.
    #[serde(skip)]
    pub files: HashMap<String, Vec<u8>>,
}

impl Options {
    /// The content of one of the files.
    #[allow(dead_code, reason = "for scenes of later milestones")]
    pub fn file(&self, name: &str) -> Result<&[u8], Error> {
        let content = self.files.get(name);
        Ok(content.ok_or_else(|| format!("scene.json has no file {name}"))?)
    }

    /// The parameters of the variant.
    pub fn params<T: DeserializeOwned>(&self) -> Result<T, Error> {
        Ok(T::deserialize(&self.params)?)
    }
}

/// An application that only draws when it is told to.
pub fn app_options(backends: wgpu::Backends) -> AppOptions<'static> {
    AppOptions {
        renderer: RendererOptions {
            width: SIZE[0] as f32,
            height: SIZE[1] as f32,
            gpu: GpuOptions {
                backends,
                ..GpuOptions::default()
            },
            ..RendererOptions::default()
        },
        auto_start: false,
        ..AppOptions::default()
    }
}

/// Disable the renderer's own timer independently of the application ticker.
/// Record what the renderer reports, so old results can be distinguished.
pub fn configure_gc(cx: &mut Context<'_>, enabled: bool) -> Result<bool, Error> {
    let renderer = cx.app.wgpu().ok_or("there is no renderer")?;
    renderer.set_gc_enabled(enabled);
    let actual = renderer.gc_enabled();
    if actual != enabled {
        return Err("the renderer did not change its resource collection schedule".into());
    }
    Ok(actual)
}

/// A scene together with the texture that it is drawn into, so that no display limits the rate.
pub struct Run {
    pub scheduled_gc: bool,
    content: Box<dyn Content>,
    stage: NodeId,
    target: TextureId,
}

impl Run {
    pub fn new(cx: &mut Context<'_>, options: &Options) -> Result<Self, Error> {
        let scheduled_gc = configure_gc(cx, !options.suspend_gc)?;
        let create = scenes::find(&options.scene)?;
        let target = cx.scene.textures.create_target(TextureDescriptor {
            antialias: options.antialias,
            ..TextureDescriptor::new(SIZE[0], SIZE[1])
        })?;
        let stage = cx.app.stage();
        Ok(Self {
            scheduled_gc,
            content: create(cx, stage, options)?,
            stage,
            target,
        })
    }

    pub fn change(&mut self, cx: &mut Context<'_>, step: u32) -> Result<(), Error> {
        self.content.change(cx, step)
    }

    /// Updates the scene and submits the frame.
    pub fn draw(&self, cx: &mut Context<'_>) -> Result<(), Error> {
        let options = RenderOptions {
            target: RenderTarget::texture(self.target),
            clear: Some([0.0, 0.0, 0.0, 1.0]),
            transform: None,
        };
        cx.render(self.stage, &options)?;
        let report = cx.app.take_report();
        if report.errors.is_empty() {
            return Ok(());
        }
        Err(format!("{:?}", report.errors).into())
    }

    pub fn blocks(&self, cx: &mut Context<'_>) -> Vec<Block> {
        self.content.blocks(cx)
    }

    /// What was drawn last.
    pub fn read(
        &self,
        cx: &mut Context<'_>,
    ) -> Result<LocalFuture<'static, Result<CapturedImage, RenderError>>, Error> {
        let renderer = cx.app.wgpu().ok_or("there is no renderer")?;
        let timeout = Duration::from_secs(20);
        Ok(renderer.read_texture(&cx.scene.textures, self.target, None, timeout))
    }
}

/// How often the renderer says that it has drawn something since this was last asked.
pub fn draw_calls(cx: &mut Context<'_>) -> Option<u32> {
    Some(cx.app.wgpu()?.take_stats().draw_calls)
}

pub fn gpu_errors(cx: &mut Context<'_>) -> Vec<String> {
    let Some(renderer) = cx.app.wgpu() else {
        return Vec::new();
    };
    let mut errors = renderer.gpu().take_errors();
    errors.extend(
        renderer
            .lost()
            .map(|reason| format!("the device is lost: {reason}")),
    );
    errors
}

//! What the desktop and the browser build have in common.

use rpixi_render::batch::{BatchError, DrawStats, DrawTarget, SpriteRenderer};
use rpixi_render::extract::{Pixels, create_target, read_buffer, read_texture, wait_until_idle};
use rpixi_render::gpu::{Gpu, GpuError};
use rpixi_render::texture::{Texture, TextureError};
use rpixi_render::wgpu;

use crate::scene::Scene;

pub type Error = Box<dyn std::error::Error>;

/// A scene whose textures are on the GPU.
pub struct LoadedScene {
    pub scene: Scene,
    textures: Vec<Texture>,
}

pub struct Capture {
    pub pixels: Pixels,
    pub stats: DrawStats,
    /// Deviations from the expected picture; empty if there are none.
    pub problems: Vec<String>,
}

impl LoadedScene {
    pub fn new(gpu: &Gpu, name: &str) -> Result<Self, Error> {
        let scene = Scene::by_name(name).ok_or_else(|| format!("unknown scene {name:?}"))?;
        let textures = scene.upload(gpu)?;
        Ok(Self { scene, textures })
    }

    pub fn draw(
        &self,
        gpu: &Gpu,
        renderer: &SpriteRenderer,
        view: &wgpu::TextureView,
        timestamp_writes: Option<wgpu::RenderPassTimestampWrites<'_>>,
    ) -> Result<DrawStats, BatchError> {
        let target = DrawTarget {
            view,
            width: self.scene.width,
            height: self.scene.height,
            clear: self.scene.clear.clone(),
            timestamp_writes,
        };
        renderer.draw(gpu, target, &self.textures, &self.scene.sprites)
    }

    /// Renders offscreen and reads the result back.
    pub async fn capture(&self, gpu: &Gpu) -> Result<Capture, Error> {
        let target = create_target(gpu, self.scene.width, self.scene.height)?;
        let renderer = offscreen_renderer(gpu)?;
        let stats = self.draw(
            gpu,
            &renderer,
            &target.create_view(&Default::default()),
            None,
        )?;
        let pixels = read_texture(gpu, &target).await?;
        let problems = self.scene.verify(stats, &pixels);
        Ok(Capture {
            pixels,
            stats,
            problems,
        })
    }
}

fn offscreen_renderer(gpu: &Gpu) -> Result<SpriteRenderer, TextureError> {
    SpriteRenderer::new(gpu, wgpu::TextureFormat::Rgba8Unorm)
}

/// Checks which sizes a surface that was never configured accepts, and returns the deviations.
///
/// Accepting one that is not supported would make wgpu panic when it is asked for a texture.
pub fn check_surface_sizes(gpu: &Gpu, surface: &wgpu::Surface<'_>) -> Vec<String> {
    let max = gpu.device.limits().max_texture_dimension_2d;
    let mut problems = Vec::new();
    for (width, height) in [(0, 1), (1, 0), (max + 1, 1), (1, max + 1), (u32::MAX, 1)] {
        match gpu.configure_surface(surface, width, height) {
            Err(GpuError::SurfaceSize(TextureError::Size { max: limit, .. })) if limit == max => {}
            other => problems.push(format!("{width}x{height}: {other:?}")),
        }
    }
    for (width, height) in [(max, 1), (1, max)] {
        match gpu.configure_surface(surface, width, height) {
            Ok(_) => match surface.get_current_texture() {
                wgpu::CurrentSurfaceTexture::Success(_) => {}
                other => problems.push(format!("{width}x{height}: {other:?}")),
            },
            Err(error) => problems.push(format!("{width}x{height}: {error}")),
        }
    }
    problems
}

/// Name and value pairs that describe the device.
pub fn describe(gpu: &Gpu) -> Vec<(&'static str, String)> {
    let info = gpu.adapter.get_info();
    let limits = gpu.adapter.limits();
    let flags = gpu.adapter.get_downlevel_capabilities().flags;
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
        (
            "timestampQuery",
            gpu.adapter
                .features()
                .contains(wgpu::Features::TIMESTAMP_QUERY)
                .to_string(),
        ),
    ]
}

const TIMED_PASSES: u32 = 8;

/// Times render passes and returns begin and end of each one in nanoseconds, relative to the first.
pub async fn time_passes(gpu: &Gpu) -> Result<Vec<f64>, Error> {
    if !gpu
        .device
        .features()
        .contains(wgpu::Features::TIMESTAMP_QUERY)
    {
        return Err("the device has no timestamp queries".into());
    }
    let loaded = LoadedScene::new(gpu, "sprites")?;
    let target = create_target(gpu, loaded.scene.width, loaded.scene.height)?;
    let view = target.create_view(&Default::default());
    let renderer = offscreen_renderer(gpu)?;
    let count = TIMED_PASSES * 2;
    let query_set = gpu.device.create_query_set(&wgpu::QuerySetDescriptor {
        label: None,
        ty: wgpu::QueryType::Timestamp,
        count,
    });
    for pass in 0..TIMED_PASSES {
        let writes = wgpu::RenderPassTimestampWrites {
            query_set: &query_set,
            beginning_of_pass_write_index: Some(pass * 2),
            end_of_pass_write_index: Some(pass * 2 + 1),
        };
        loaded.draw(gpu, &renderer, &view, Some(writes))?;
    }
    // Metal does not order the resolve after the passes, so an end timestamp can still be missing.
    wait_until_idle(gpu).await?;

    let buffer = |usage| {
        gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: u64::from(count) * 8,
            usage,
            mapped_at_creation: false,
        })
    };
    let resolved = buffer(wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC);
    let readback = buffer(wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ);
    let mut encoder = gpu.device.create_command_encoder(&Default::default());
    encoder.resolve_query_set(&query_set, 0..count, &resolved, 0);
    encoder.copy_buffer_to_buffer(&resolved, 0, &readback, 0, resolved.size());
    gpu.queue.submit([encoder.finish()]);

    let bytes = read_buffer(gpu, &readback).await?;
    let ticks: Vec<_> = bytes
        .as_chunks::<8>()
        .0
        .iter()
        .map(|bytes| u64::from_le_bytes(*bytes))
        .collect();
    let period = f64::from(gpu.queue.get_timestamp_period());
    let first = ticks.first().copied().unwrap_or(0);
    Ok(ticks
        .iter()
        .map(|tick| tick.wrapping_sub(first) as i64 as f64 * period)
        .collect())
}

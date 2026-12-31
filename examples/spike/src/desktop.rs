//! Offscreen and windowed rendering on the desktop.
//!
//! Every command prints one JSON object per line. Captures are written as `<scene>.rgba`.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use rpixi_render::batch::SpriteRenderer;
use rpixi_render::extract::{Pixels, read_texture};
use rpixi_render::gpu::{Gpu, GpuOptions};
use rpixi_render::wgpu;
use winit::application::ApplicationHandler;
use winit::dpi::PhysicalSize;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::window::{Window, WindowId};

use crate::run::{Error, LoadedScene, check_surface_sizes, describe, time_passes};
use crate::scene;

const USAGE: &str = "usage: spike offscreen <output directory>
       spike window <output directory> [frames]
       spike probe";

pub fn main() -> Result<(), Error> {
    env_logger::init();
    let arguments: Vec<_> = std::env::args().skip(1).collect();
    let arguments: Vec<_> = arguments.iter().map(String::as_str).collect();
    match arguments[..] {
        ["offscreen", directory] => pollster::block_on(offscreen(Path::new(directory))),
        ["window", directory] => window(directory.into(), 60),
        ["window", directory, frames] => window(directory.into(), frames.parse()?),
        ["probe"] => pollster::block_on(probe()),
        _ => Err(USAGE.into()),
    }
}

async fn offscreen(directory: &Path) -> Result<(), Error> {
    let (gpu, _) = Gpu::open(&GpuOptions::default(), None).await?;
    print_json(&describe(&gpu));
    for name in scene::NAMES {
        let capture = LoadedScene::new(&gpu, name)?.capture(&gpu).await?;
        save(directory, name, &capture.pixels)?;
        print_json(&[
            ("scene", name.to_owned()),
            ("width", capture.pixels.width.to_string()),
            ("height", capture.pixels.height.to_string()),
            ("drawCalls", capture.stats.draw_calls.to_string()),
            ("problems", capture.problems.join(" | ")),
            ("errors", gpu.take_errors().join(" | ")),
        ]);
    }
    Ok(())
}

async fn probe() -> Result<(), Error> {
    let options = GpuOptions {
        optional_features: wgpu::Features::TIMESTAMP_QUERY,
        ..Default::default()
    };
    let (gpu, _) = Gpu::open(&options, None).await?;
    print_json(&describe(&gpu));
    let times = time_passes(&gpu).await?;
    print_json(&[("timestampsNs", format!("{times:?}"))]);
    gpu.device.destroy();
    _ = gpu.device.poll(wgpu::PollType::Poll);
    print_json(&[(
        "lostAfterDestroy",
        gpu.lost_reason().unwrap_or_else(|| "not reported".into()),
    )]);
    Ok(())
}

fn window(directory: PathBuf, frames: u32) -> Result<(), Error> {
    let mut app = App {
        directory,
        frames,
        state: None,
        result: Err("the window never became ready".into()),
    };
    EventLoop::new()?.run_app(&mut app)?;
    app.result
}

struct App {
    directory: PathBuf,
    frames: u32,
    state: Option<WindowState>,
    result: Result<(), Error>,
}

struct WindowState {
    window: Arc<Window>,
    gpu: Gpu,
    surface: wgpu::Surface<'static>,
    format: wgpu::TextureFormat,
    renderer: SpriteRenderer,
    scene: LoadedScene,
    presented: u32,
    skipped: u32,
    start: Instant,
}

const WINDOW_SCENE: &str = "sprites";

impl WindowState {
    async fn new(event_loop: &ActiveEventLoop) -> Result<Self, Error> {
        let window = Arc::new(
            event_loop.create_window(
                Window::default_attributes()
                    .with_title("rpixi spike")
                    .with_inner_size(PhysicalSize::new(256, 256)),
            )?,
        );
        let create_surface = |instance: &wgpu::Instance| instance.create_surface(window.clone());
        let (gpu, surface) = Gpu::open(&GpuOptions::default(), Some(&create_surface)).await?;
        let surface = surface.ok_or("no surface was created")?;
        let scene = LoadedScene::new(&gpu, WINDOW_SCENE)?;
        let size_problems = check_surface_sizes(&gpu, &surface);
        let configuration =
            gpu.configure_surface(&surface, scene.scene.width, scene.scene.height)?;
        print_json(&describe(&gpu));
        print_json(&[
            ("surfaceSizeProblems", size_problems.join(" | ")),
            ("surfaceFormat", format!("{:?}", configuration.format)),
            ("surfaceUsage", format!("{:?}", configuration.usage)),
            ("presentMode", format!("{:?}", configuration.present_mode)),
        ]);
        Ok(Self {
            renderer: SpriteRenderer::new(&gpu, configuration.format)?,
            format: configuration.format,
            window,
            gpu,
            surface,
            scene,
            presented: 0,
            skipped: 0,
            start: Instant::now(),
        })
    }

    /// Presents one frame and returns whether there are more to come.
    fn frame(&mut self, frames: u32, directory: &Path) -> Result<bool, Error> {
        use wgpu::CurrentSurfaceTexture::{Occluded, Suboptimal, Success, Timeout};

        let frame = match self.surface.get_current_texture() {
            Success(frame) | Suboptimal(frame) => frame,
            Timeout | Occluded if self.skipped < 1000 => {
                self.skipped += 1;
                std::thread::sleep(std::time::Duration::from_millis(5));
                return Ok(true);
            }
            other => return Err(format!("no surface texture: {other:?}").into()),
        };
        let view = frame.texture.create_view(&Default::default());
        let stats = self.scene.draw(&self.gpu, &self.renderer, &view, None)?;
        let last = self.presented + 1 == frames;
        let pixels = if last
            && frame
                .texture
                .usage()
                .contains(wgpu::TextureUsages::COPY_SRC)
        {
            Some(pollster::block_on(read_texture(&self.gpu, &frame.texture))?)
        } else {
            None
        };
        self.gpu.queue.present(frame);
        self.presented += 1;
        if !last {
            return Ok(true);
        }

        let seconds = self.start.elapsed().as_secs_f64();
        if let Some(pixels) = &pixels {
            save(directory, WINDOW_SCENE, pixels)?;
        }
        print_json(&[
            ("scene", WINDOW_SCENE.to_owned()),
            ("format", format!("{:?}", self.format)),
            ("frames", self.presented.to_string()),
            ("skippedFrames", self.skipped.to_string()),
            ("seconds", format!("{seconds:.3}")),
            ("captured", pixels.is_some().to_string()),
            ("drawCalls", stats.draw_calls.to_string()),
            ("errors", self.gpu.take_errors().join(" | ")),
        ]);
        Ok(false)
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.state.is_some() {
            return;
        }
        match pollster::block_on(WindowState::new(event_loop)) {
            Ok(state) => {
                state.window.request_redraw();
                self.state = Some(state);
            }
            Err(error) => {
                self.result = Err(error);
                event_loop.exit();
            }
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        let Some(state) = &mut self.state else {
            return;
        };
        match event {
            WindowEvent::CloseRequested => {
                self.result = Err("the window was closed".into());
                event_loop.exit();
            }
            WindowEvent::RedrawRequested => match state.frame(self.frames, &self.directory) {
                Ok(true) => state.window.request_redraw(),
                Ok(false) => {
                    self.result = Ok(());
                    event_loop.exit();
                }
                Err(error) => {
                    self.result = Err(error);
                    event_loop.exit();
                }
            },
            _ => {}
        }
    }
}

fn save(directory: &Path, name: &str, pixels: &Pixels) -> Result<(), Error> {
    std::fs::create_dir_all(directory)?;
    std::fs::write(directory.join(format!("{name}.rgba")), &pixels.data)?;
    Ok(())
}

fn print_json(fields: &[(&str, String)]) {
    let mut json = String::new();
    for (name, value) in fields {
        let separator = if json.is_empty() { "" } else { "," };
        _ = write!(json, "{separator}\"{name}\":\"");
        for character in value.chars() {
            _ = match character {
                '"' | '\\' => write!(json, "\\{character}"),
                '\0'..='\x1f' => write!(json, "\\u{:04x}", u32::from(character)),
                _ => write!(json, "{character}"),
            };
        }
        json.push('"');
    }
    println!("{{{json}}}");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg_attr(not(target_os = "macos"), ignore = "needs a GPU")]
    fn every_scene_renders_as_expected() {
        pollster::block_on(async {
            let (gpu, _) = Gpu::open(&GpuOptions::default(), None).await.unwrap();
            for name in scene::NAMES {
                let scene = LoadedScene::new(&gpu, name).unwrap();
                let capture = scene.capture(&gpu).await.unwrap();
                assert_eq!(capture.problems, [""; 0], "{name}");
                assert_eq!(gpu.take_errors(), [""; 0], "{name}");
            }
        });
    }
}

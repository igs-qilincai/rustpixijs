//! Offscreen and windowed rendering on the desktop.
//!
//! Every command prints one JSON object per line. Captures are written as `<scene>.rgba`.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use rpixi_core::interface::{CapturedImage, Renderer};
use rpixi_render::gpu::{GpuOptions, Screen};
use rpixi_render::{RendererOptions, WgpuRenderer, wgpu};
use winit::application::ApplicationHandler;
use winit::dpi::PhysicalSize;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::window::{Window, WindowId};

use crate::bench::{self, Bench};
use crate::run::{Error, LoadedScene, check_screen_sizes, describe};
use crate::scene;

const USAGE: &str = "usage: spike offscreen <output directory>
       spike window <output directory> [frames]
       spike bench [sprites] [frames]
       spike probe";

pub fn main() -> Result<(), Error> {
    env_logger::init();
    let arguments: Vec<_> = std::env::args().skip(1).collect();
    let arguments: Vec<_> = arguments.iter().map(String::as_str).collect();
    match arguments[..] {
        ["offscreen", directory] => pollster::block_on(offscreen(Path::new(directory))),
        ["window", directory] => window(directory.into(), 60),
        ["window", directory, frames] => window(directory.into(), frames.parse()?),
        ["bench"] => pollster::block_on(measure(100_000, 200)),
        ["bench", sprites] => pollster::block_on(measure(sprites.parse()?, 200)),
        ["bench", sprites, frames] => {
            pollster::block_on(measure(sprites.parse()?, frames.parse()?))
        }
        ["probe"] => pollster::block_on(probe()),
        _ => Err(USAGE.into()),
    }
}

async fn offscreen(directory: &Path) -> Result<(), Error> {
    let mut renderer = WgpuRenderer::new(RendererOptions::default()).await?;
    print_json(&describe(renderer.gpu()));
    for name in scene::NAMES {
        let capture = LoadedScene::new(name)?.capture(&mut renderer).await?;
        save(directory, name, &capture.image)?;
        print_json(&[
            ("scene", name.to_owned()),
            ("width", capture.image.width.to_string()),
            ("height", capture.image.height.to_string()),
            ("drawCalls", capture.draw_calls.to_string()),
            ("problems", capture.problems.join(" | ")),
            ("errors", renderer.gpu().take_errors().join(" | ")),
        ]);
    }
    Ok(())
}

async fn measure(sprites: usize, frames: usize) -> Result<(), Error> {
    let mut renderer = WgpuRenderer::new(RendererOptions::default()).await?;
    print_json(&describe(renderer.gpu()));
    for case in &bench::CASES {
        let mut bench = Bench::new(case, sprites)?;
        let start = Instant::now();
        bench.render(&mut renderer)?;
        let first = start.elapsed().as_secs_f64() * 1000.0;
        let mut times = Vec::new();
        let mut stats = *renderer.stats();
        for frame in 0..frames + 10 {
            bench.change()?;
            let start = Instant::now();
            stats = bench.render(&mut renderer)?;
            if frame >= 10 {
                times.push(start.elapsed().as_secs_f64() * 1000.0);
            }
            // The next frame does not have to wait for the GPU then.
            wait_for(&renderer, None)?;
        }
        let (median, slow) = bench::summary(&mut times);
        let whole = frame_time(&mut bench, &mut renderer)?;
        print_json(&[
            ("case", case.name.to_owned()),
            ("sprites", bench.sprites().to_string()),
            ("firstMs", format!("{first:.2}")),
            ("medianMs", format!("{median:.3}")),
            ("p95Ms", format!("{slow:.3}")),
            ("frameMs", format!("{whole:.3}")),
            ("drawCalls", stats.draw_calls.to_string()),
            ("bufferUploads", stats.buffer_uploads.to_string()),
            ("uploadedBytes", stats.uploaded_bytes.to_string()),
        ]);
    }
    Ok(())
}

/// Waits for a submission, or for all of them.
fn wait_for(
    renderer: &WgpuRenderer,
    submission: Option<wgpu::SubmissionIndex>,
) -> Result<(), Error> {
    renderer.gpu().device().poll(wgpu::PollType::Wait {
        submission_index: submission,
        timeout: Some(Duration::from_secs(10)),
    })?;
    Ok(())
}

/// Milliseconds per frame, including the GPU, while two more frames are under way.
fn frame_time(bench: &mut Bench, renderer: &mut WgpuRenderer) -> Result<f64, Error> {
    const FRAMES: usize = 60;
    let mut under_way = [None, None];
    let start = Instant::now();
    for frame in 0..FRAMES {
        bench.change()?;
        bench.render(renderer)?;
        let submission = renderer.gpu().queue().submit([]);
        if let Some(earlier) = std::mem::replace(&mut under_way[frame % 2], submission) {
            wait_for(renderer, Some(earlier))?;
        }
    }
    wait_for(renderer, None)?;
    Ok(start.elapsed().as_secs_f64() * 1000.0 / FRAMES as f64)
}

async fn probe() -> Result<(), Error> {
    let mut renderer = WgpuRenderer::new(RendererOptions {
        gpu: GpuOptions {
            optional_features: wgpu::Features::TIMESTAMP_QUERY,
            ..GpuOptions::default()
        },
        ..RendererOptions::default()
    })
    .await?;
    print_json(&describe(renderer.gpu()));
    let gpu = renderer.gpu().clone();
    gpu.device().destroy();
    _ = gpu.device().poll(wgpu::PollType::Poll);
    print_json(&[(
        "lostAfterDestroy",
        renderer.lost().unwrap_or_else(|| "not reported".into()),
    )]);
    renderer.destroy();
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
    renderer: WgpuRenderer,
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
        let mut renderer = WgpuRenderer::new(RendererOptions {
            screen: Some(Screen::Surface(&create_surface)),
            width: 256.0,
            height: 256.0,
            auto_present: false,
            ..RendererOptions::default()
        })
        .await?;
        print_json(&describe(renderer.gpu()));
        let problems = check_screen_sizes(&mut renderer);
        print_json(&[("surfaceSizeProblems", problems.join(" | "))]);
        Ok(Self {
            window,
            renderer,
            scene: LoadedScene::new(WINDOW_SCENE)?,
            presented: 0,
            skipped: 0,
            start: Instant::now(),
        })
    }

    /// Presents one frame and returns whether there are more to come.
    fn frame(&mut self, frames: u32, directory: &Path) -> Result<bool, Error> {
        self.scene.draw(&mut self.renderer)?;
        let draw_calls = self.renderer.stats().draw_calls;
        if draw_calls == 0 {
            // The window is hidden.
            self.skipped += 1;
            if self.skipped > 1000 {
                return Err("the window never became visible".into());
            }
            std::thread::sleep(Duration::from_millis(5));
            return Ok(true);
        }
        let last = self.presented + 1 == frames;
        let image = last.then(|| self.renderer.read_screen(Duration::from_secs(10)));
        self.renderer.present();
        self.presented += 1;
        let Some(image) = image else {
            return Ok(true);
        };

        let seconds = self.start.elapsed().as_secs_f64();
        save(directory, WINDOW_SCENE, &pollster::block_on(image)?)?;
        print_json(&[
            ("scene", WINDOW_SCENE.to_owned()),
            ("frames", self.presented.to_string()),
            ("skippedFrames", self.skipped.to_string()),
            ("seconds", format!("{seconds:.3}")),
            ("drawCalls", draw_calls.to_string()),
            ("errors", self.renderer.gpu().take_errors().join(" | ")),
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

fn save(directory: &Path, name: &str, image: &CapturedImage) -> Result<(), Error> {
    std::fs::create_dir_all(directory)?;
    std::fs::write(directory.join(format!("{name}.rgba")), &image.pixels)?;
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
            let mut renderer = WgpuRenderer::new(RendererOptions::default()).await.unwrap();
            for name in scene::NAMES {
                let mut scene = LoadedScene::new(name).unwrap();
                let capture = scene.capture(&mut renderer).await.unwrap();
                assert_eq!(capture.problems, [""; 0], "{name}");
                assert_eq!(renderer.gpu().take_errors(), [""; 0], "{name}");
            }
        });
    }
}

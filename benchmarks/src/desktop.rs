//! The same measurements as those of the page, without a window.

use std::collections::VecDeque;
use std::io::{Write, stdin, stdout};
use std::time::Instant;

use rpixi::app::App;
use rpixi_render::wgpu;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::scene::{Error, Options, Run, app_options, draw_calls, gpu_errors};
use crate::scenes;

const USAGE: &str = "usage: benchmarks scenes | benchmarks <job as JSON>";

/// What `page/main.js` gets as well.
#[derive(Deserialize)]
struct Job {
    #[serde(flatten)]
    options: Options,
    metric: Metric,
    /// The steps before the picture is taken, or before memory is measured.
    #[serde(default)]
    steps: u32,
    #[serde(default)]
    frames: usize,
    #[serde(default, rename = "warmUp")]
    warm_up: WarmUp,
    /// Where to write the picture.
    #[serde(default)]
    file: String,
    /// Milliseconds that every change takes longer. Shows that a difference is measured as large as it is.
    #[serde(default, rename = "delayMs")]
    delay_ms: f64,
}

#[derive(Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum Metric {
    Time,
    Draws,
    Picture,
    Memory,
    Start,
    Gpu,
}

/// See `page/measure.js`.
#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct WarmUp {
    min_ms: f64,
    max_ms: f64,
    segment: usize,
    tolerance: f64,
}

/// No more frames than these are with the GPU at any time.
const UNDER_WAY: usize = 2;
/// Medians that differ by less than this are the same, whatever their ratio is.
const SAME_MS: f64 = 0.01;

pub fn main() -> Result<(), Error> {
    env_logger::init();
    let start = Instant::now();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["scenes"] => {
            let written = scenes::ALL.iter().filter(|(_, create)| create.is_some());
            json!(written.map(|(name, _)| *name).collect::<Vec<_>>())
        }
        [job] => pollster::block_on(run(serde_json::from_str(job)?, start))?,
        _ => return Err(USAGE.into()),
    };
    println!("{result}");
    Ok(())
}

async fn run(job: Job, start: Instant) -> Result<Value, Error> {
    if job.metric == Metric::Gpu {
        return Err(
            "the GPU time of the desktop has to wait for timestamps in rpixi-render".into(),
        );
    }
    let mut app = App::open(app_options(wgpu::Backends::METAL | wgpu::Backends::VULKAN)).await?;
    let run = Run::new(&mut app.context(), &job.options)?;
    let info = app.context().app.renderer().info();
    let (backend, adapter) = (format!("{:?}", info.backend), info.adapter.clone());
    let mut bench = Bench {
        app,
        run,
        step: 0,
        delay_ms: job.delay_ms,
        under_way: VecDeque::new(),
    };
    let mut result = match job.metric {
        Metric::Time => bench.time(&job)?,
        Metric::Draws => bench.draws(job.frames)?,
        Metric::Start => {
            bench.frame()?;
            let submitted = milliseconds(start);
            bench.finish()?;
            json!({ "firstFrameMs": submitted, "firstFinishedMs": milliseconds(start) })
        }
        Metric::Picture => {
            bench.frames(job.steps)?;
            let picture = bench.run.read(&mut bench.app.context())?.await?;
            std::fs::write(&job.file, picture.pixels)?;
            json!({ "width": picture.width, "height": picture.height })
        }
        Metric::Memory => {
            bench.frames(job.steps)?;
            // The driver measures from outside now, and answers when it is done.
            println!("ready");
            stdout().flush()?;
            stdin().read_line(&mut String::new())?;
            json!({})
        }
        Metric::Gpu => Value::Null,
    };
    let errors = gpu_errors(&mut bench.app.context());
    if !errors.is_empty() {
        return Err(errors.join("; ").into());
    }
    result["backend"] = json!(backend.to_lowercase());
    result["adapter"] = json!(adapter);
    Ok(result)
}

fn milliseconds(since: Instant) -> f64 {
    since.elapsed().as_secs_f64() * 1000.0
}

fn micros(times: &[f64]) -> Vec<u64> {
    times
        .iter()
        .map(|time| (time * 1000.0).round() as u64)
        .collect()
}

fn median(times: &[f64]) -> f64 {
    let mut times = times.to_vec();
    times.sort_by(f64::total_cmp);
    let middle = times.len() / 2;
    if times.len().is_multiple_of(2) {
        f64::midpoint(times[middle - 1], times[middle])
    } else {
        times[middle]
    }
}

struct Bench {
    app: App,
    run: Run,
    step: u32,
    delay_ms: f64,
    /// `None` stands for everything that was submitted.
    under_way: VecDeque<Option<wgpu::SubmissionIndex>>,
}

impl Bench {
    /// Draws one frame, and returns how long the change and all of it took on this thread.
    fn frame(&mut self) -> Result<[f64; 2], Error> {
        while self.under_way.len() >= UNDER_WAY {
            self.wait()?;
        }
        self.step += 1;
        let start = Instant::now();
        self.run.change(&mut self.app.context(), self.step)?;
        let before_delay = Instant::now();
        while milliseconds(before_delay) < self.delay_ms {
            std::hint::spin_loop();
        }
        let changed = milliseconds(start);
        self.run.draw(&mut self.app.context())?;
        let all = milliseconds(start);
        let renderer = self
            .app
            .context()
            .app
            .wgpu()
            .ok_or("there is no renderer")?;
        self.under_way.push_back(renderer.gpu().queue().submit([]));
        Ok([changed, all])
    }

    fn frames(&mut self, count: u32) -> Result<(), Error> {
        for _ in 0..count {
            self.frame()?;
        }
        self.finish()
    }

    /// Waits for the oldest frame that is under way.
    fn wait(&mut self) -> Result<(), Error> {
        let Some(submission) = self.under_way.pop_front() else {
            return Ok(());
        };
        let renderer = self
            .app
            .context()
            .app
            .wgpu()
            .ok_or("there is no renderer")?;
        renderer.gpu().device().poll(wgpu::PollType::Wait {
            submission_index: submission,
            timeout: None,
        })?;
        Ok(())
    }

    fn finish(&mut self) -> Result<(), Error> {
        while !self.under_way.is_empty() {
            self.wait()?;
        }
        Ok(())
    }

    fn time(&mut self, job: &Job) -> Result<Value, Error> {
        let warm_up = self.warm_up(&job.warm_up)?;
        let (mut change, mut cpu) = (Vec::new(), Vec::new());
        let start = Instant::now();
        let (mut before, mut longest) = (start, 0.0);
        for _ in 0..job.frames {
            let [changed, all] = self.frame()?;
            change.push(changed);
            cpu.push(all);
            longest = f64::max(longest, milliseconds(before));
            before = Instant::now();
        }
        self.finish()?;
        Ok(json!({
            "frameMs": milliseconds(start) / job.frames as f64,
            "longestMs": longest,
            "cpuUs": micros(&cpu),
            "changeMs": median(&change),
            "warmUp": warm_up,
        }))
    }

    fn warm_up(&mut self, options: &WarmUp) -> Result<Value, Error> {
        let start = Instant::now();
        let mut frames = 0;
        let mut before = None;
        let mut is_steady = false;
        loop {
            let mut times = Vec::with_capacity(options.segment);
            for _ in 0..options.segment {
                times.push(self.frame()?[1]);
            }
            frames += options.segment;
            let now = median(&times);
            if let Some(before) = before.replace(now) {
                let difference = f64::abs(now - before);
                is_steady = difference <= f64::max(before * options.tolerance, SAME_MS);
            }
            let elapsed = milliseconds(start);
            if options.segment == 0
                || elapsed >= options.min_ms && is_steady
                || elapsed >= options.max_ms
            {
                self.finish()?;
                return Ok(json!({ "frames": frames, "ms": elapsed, "isSteady": is_steady }));
            }
        }
    }

    /// The draw calls of each frame, as the renderer counts them. In browsers, the page counts as well.
    fn draws(&mut self, frames: usize) -> Result<Value, Error> {
        let mut stats = Vec::new();
        for _ in 0..frames {
            self.frame()?;
            stats.push(draw_calls(&mut self.app.context()));
        }
        self.finish()?;
        Ok(json!({ "stats": stats }))
    }
}

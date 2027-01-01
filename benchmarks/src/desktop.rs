//! The same measurements as those of the page, without a window.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::io::{Write, stdin, stdout};
use std::time::Instant;

use rpixi::app::App;
use rpixi_render::batch::MAX_TEXTURES;
use rpixi_render::gpu::Gpu;
use rpixi_render::wgpu;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::demo;
use crate::scene::{Error, Options, Run, app_options, draw_calls, gpu_errors};
use crate::scenes;

const USAGE: &str =
    "usage: benchmarks scenes | benchmarks <job as JSON> | benchmarks demo <job as JSON>";

/// What `page/main.js` gets as well.
#[derive(Deserialize)]
struct Job {
    #[serde(flatten)]
    options: Options,
    metric: Metric,
    /// Where the files of the scene are, by name.
    #[serde(default)]
    files: HashMap<String, String>,
    /// The steps before the picture is taken, or before memory is measured.
    #[serde(default)]
    steps: u32,
    #[serde(default)]
    frames: usize,
    /// How long `time` takes at least.
    #[serde(default, rename = "minMs")]
    min_ms: f64,
    #[serde(default)]
    alone: Alone,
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

/// Frames that are drawn one at a time, see `page/measure.js`.
#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Alone {
    frames: usize,
    min_ms: f64,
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

/// Medians that differ by less than this are the same, whatever their ratio is.
const SAME_MS: f64 = 0.01;
/// See `page/gpu-time.js`.
const MOST_PASSES: usize = 32_768;

pub fn main() -> Result<(), Error> {
    env_logger::init();
    let start = Instant::now();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["scenes"] => {
            let written = scenes::ALL.iter().filter(|(_, create)| create.is_some());
            json!(written.map(|(name, _)| *name).collect::<Vec<_>>())
        }
        ["demo", job] => pollster::block_on(demo::run(serde_json::from_str(job)?))?,
        [job] => pollster::block_on(run(serde_json::from_str(job)?, start))?,
        _ => return Err(USAGE.into()),
    };
    println!("{result}");
    Ok(())
}

async fn run(mut job: Job, start: Instant) -> Result<Value, Error> {
    let mut options = app_options(wgpu::Backends::METAL | wgpu::Backends::VULKAN);
    if job.metric == Metric::Gpu {
        options.renderer.gpu.optional_features = wgpu::Features::TIMESTAMP_QUERY;
    }
    let mut app = App::open(options).await?;
    for (name, path) in &job.files {
        job.options.files.insert(name.clone(), std::fs::read(path)?);
    }
    job.options.suspend_gc = job.metric != Metric::Picture;
    let run = Run::new(&mut app.context(), &job.options)?;
    let info = app.context().app.renderer().info();
    let (backend, adapter) = (format!("{:?}", info.backend), info.adapter.clone());
    let under_way = UnderWay::new(&mut app)?;
    let mut bench = Bench {
        app,
        run,
        step: 0,
        delay_ms: job.delay_ms,
        under_way,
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
            let blocks = bench.run.blocks(&mut bench.app.context());
            json!({ "width": picture.width, "height": picture.height, "blocks": blocks })
        }
        Metric::Memory => {
            bench.frames(job.steps)?;
            // The driver measures from outside now, and answers when it is done.
            println!("ready");
            stdout().flush()?;
            stdin().read_line(&mut String::new())?;
            json!({})
        }
        Metric::Gpu => bench.gpu_time(&job)?,
    };
    let errors = gpu_errors(&mut bench.app.context());
    if !errors.is_empty() {
        return Err(errors.join("; ").into());
    }
    result["backend"] = json!(backend.to_lowercase());
    result["adapter"] = json!(adapter);
    result["texturesPerBatch"] = json!(MAX_TEXTURES);
    result["scheduledGc"] = json!(bench.run.scheduled_gc);
    Ok(result)
}

pub fn milliseconds(since: Instant) -> f64 {
    since.elapsed().as_secs_f64() * 1000.0
}

/// Pairs of microseconds and how many frames took so long, as in `page/measure.js`.
pub fn count_times(times: &[f64]) -> Vec<(u64, usize)> {
    let mut counts = BTreeMap::new();
    for time in times {
        *counts.entry((time * 1000.0).round() as u64).or_insert(0) += 1;
    }
    counts.into_iter().collect()
}

/// Not a number if there are none, as in `page/measure.js`.
pub fn median(times: &[f64]) -> f64 {
    if times.is_empty() {
        return f64::NAN;
    }
    let mut times = times.to_vec();
    times.sort_by(f64::total_cmp);
    let middle = times.len() / 2;
    if times.len().is_multiple_of(2) {
        f64::midpoint(times[middle - 1], times[middle])
    } else {
        times[middle]
    }
}

/// Time from the end of each pose update to submission, using the same frames as `changeMs`.
#[cfg(any(feature = "spine", test))]
fn median_draw(times: &[f64], changes: &[f64]) -> f64 {
    assert_eq!(times.len(), changes.len());
    let draws: Vec<_> = times
        .iter()
        .zip(changes)
        .map(|(total, change)| total - change)
        .collect();
    median(&draws)
}

#[test]
fn spine_draw_times_are_paired_before_taking_the_median() {
    let totals = [11.0, 9.0, 18.0];
    let changes = [1.0, 8.0, 9.0];
    assert_eq!(median(&totals) - median(&changes), 3.0);
    assert_eq!(median_draw(&totals, &changes), 9.0);
}

/// Milliseconds that the GPU worked for each frame, see `timesOfFrames` in `page/gpu-time.js`.
///
/// `passes` has nanoseconds, and `ends` how many passes there were after each frame.
fn times_of_frames(passes: &mut [[f64; 2]], ends: &[usize]) -> Result<Vec<f64>, Error> {
    let (mut start, mut covered) = (0, 0.0);
    let mut times = Vec::with_capacity(ends.len());
    for &end in ends {
        let mut time = 0.0;
        // A mipmap pass can be recorded later and submitted first. Sort within each frame by the GPU clock.
        let frame = passes.get_mut(start..end).ok_or("a pass has no times")?;
        frame.sort_unstable_by(|a, b| a[0].total_cmp(&b[0]));
        for &[began, ended] in frame.iter() {
            if ended < began {
                return Err("a pass ended before it began".into());
            }
            let from = f64::max(began, covered);
            if ended > from {
                time += (ended - from) / 1e6;
                covered = ended;
            }
        }
        times.push(time);
        start = end;
    }
    Ok(times)
}

/// How many frames can be with the GPU, see `page/measure.js`.
#[derive(Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Pace {
    /// One while the next one is drawn.
    Together,
    /// None while another one is drawn.
    Alone,
}

/// The frames that the GPU has not finished.
pub struct UnderWay {
    device: wgpu::Device,
    queue: wgpu::Queue,
    /// `None` stands for everything that was submitted.
    frames: VecDeque<Option<wgpu::SubmissionIndex>>,
}

impl UnderWay {
    pub fn new(app: &mut App) -> Result<Self, Error> {
        let cx = app.context();
        let gpu = cx.app.wgpu().ok_or("there is no renderer")?.gpu();
        Ok(Self {
            device: gpu.device().clone(),
            queue: gpu.queue().clone(),
            frames: VecDeque::new(),
        })
    }

    /// Waits until another frame can be drawn.
    pub fn make_room(&mut self, pace: Pace) -> Result<(), Error> {
        if pace == Pace::Together {
            return self.wait(1);
        }
        // Without letting this thread sleep, because a processor that has slept is slower afterwards.
        while !self.device.poll(wgpu::PollType::Poll)?.is_queue_empty() {
            std::hint::spin_loop();
        }
        self.frames.clear();
        Ok(())
    }

    pub fn finish(&mut self) -> Result<(), Error> {
        self.wait(0)
    }

    /// Everything that was submitted so far belongs to frames that are under way.
    pub fn add(&mut self) {
        self.frames.push_back(self.queue.submit([]));
    }

    fn wait(&mut self, left: usize) -> Result<(), Error> {
        while self.frames.len() > left {
            self.device.poll(wgpu::PollType::Wait {
                submission_index: self.frames.pop_front().flatten(),
                timeout: None,
            })?;
        }
        Ok(())
    }
}

/// The frames that were drawn at one pace, in milliseconds.
#[derive(Default)]
pub struct Loop {
    /// What this thread did for each frame.
    pub times: Vec<f64>,
    /// Between two frames.
    pub longest: f64,
    /// Until the GPU was done with the last frame.
    pub ms: f64,
}

/// See `describeLoops` in `page/measure.js`. A loop without frames is missing.
pub fn describe_loops(together: &Loop, alone: &Loop) -> Value {
    let describe = |frames: &Loop| {
        json!({
            "frames": frames.times.len(),
            "frameMs": frames.ms / frames.times.len() as f64,
            "longestMs": frames.longest,
        })
    };
    let mut result = json!({});
    if !together.times.is_empty() {
        result = describe(together);
        result["heldMs"] = json!(median(&together.times));
    }
    if !alone.times.is_empty() {
        result["cpuUs"] = json!(count_times(&alone.times));
        result["alone"] = describe(alone);
    }
    result
}

struct Bench {
    app: App,
    run: Run,
    step: u32,
    delay_ms: f64,
    under_way: UnderWay,
}

impl Bench {
    fn frame(&mut self) -> Result<[f64; 2], Error> {
        self.frame_at(Pace::Together)
    }

    /// Draws one frame, and returns how long the change and all of it took on this thread.
    fn frame_at(&mut self, pace: Pace) -> Result<[f64; 2], Error> {
        self.under_way.make_room(pace)?;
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
        self.under_way.add();
        Ok([changed, all])
    }

    fn frames(&mut self, count: u32) -> Result<(), Error> {
        for _ in 0..count {
            self.frame()?;
        }
        self.finish()
    }

    fn finish(&mut self) -> Result<(), Error> {
        self.under_way.finish()
    }

    /// At least as many `frames`, and for at least so long. Also returns how long changing the scene took in each.
    fn measure(
        &mut self,
        frames: usize,
        min_ms: f64,
        pace: Pace,
    ) -> Result<(Loop, Vec<f64>), Error> {
        let (mut drawn, mut changes) = (Loop::default(), Vec::new());
        let start = Instant::now();
        let mut before = start;
        while drawn.times.len() < frames || milliseconds(start) < min_ms {
            let [changed, all] = self.frame_at(pace)?;
            changes.push(changed);
            drawn.times.push(all);
            drawn.longest = f64::max(drawn.longest, milliseconds(before));
            before = Instant::now();
        }
        self.finish()?;
        drawn.ms = milliseconds(start);
        Ok((drawn, changes))
    }

    fn time(&mut self, job: &Job) -> Result<Value, Error> {
        let warm_up = self.warm_up(&job.warm_up)?;
        let (together, _) = self.measure(job.frames, job.min_ms, Pace::Together)?;
        let (alone, changes) = self.measure(job.alone.frames, job.alone.min_ms, Pace::Alone)?;
        let mut result = describe_loops(&together, &alone);
        result["changeMs"] = json!(median(&changes));
        #[cfg(feature = "spine")]
        if job.options.scene == "spine" {
            result["drawMs"] = json!(median_draw(&alone.times, &changes));
        }
        result["warmUp"] = warm_up;
        Ok(result)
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

    /// See `gpuTime` in `page/measure.js`.
    fn gpu_time(&mut self, job: &Job) -> Result<Value, Error> {
        let warm_up = self.warm_up(&job.warm_up)?;
        let gpu = self.app.context().app.wgpu();
        let gpu = gpu.ok_or("there is no renderer")?.gpu().clone();
        let (mut times, mut count) = (Vec::with_capacity(job.frames), 0);
        while times.len() < job.frames {
            if !gpu.time_passes() {
                return Err("this GPU has no timestamps".into());
            }
            let mut ends = Vec::new();
            while ends.len() < 60
                && times.len() + ends.len() < job.frames
                && gpu.timed_passes() < MOST_PASSES
            {
                self.frame()?;
                ends.push(gpu.timed_passes());
            }
            self.finish()?;
            if gpu.timed_passes() == Gpu::MOST_TIMED_PASSES {
                return Err("a frame has more passes than can be timed".into());
            }
            let mut passes = gpu.take_pass_times()?;
            count += passes.len();
            times.extend(times_of_frames(&mut passes, &ends)?);
        }
        Ok(json!({
            "gpuUs": count_times(&times),
            "passes": count as f64 / times.len() as f64,
            "warmUp": warm_up,
        }))
    }

    /// The draw calls of each frame, as the renderer counts them. In browsers, the page counts as well.
    fn draws(&mut self, frames: usize) -> Result<Value, Error> {
        let mut stats = Vec::new();
        // What was drawn before the first frame does not count.
        draw_calls(&mut self.app.context());
        for _ in 0..frames {
            self.frame()?;
            stats.push(draw_calls(&mut self.app.context()));
        }
        self.finish()?;
        Ok(json!({ "stats": stats }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The same as in `tests/page.test.mjs`.
    #[test]
    fn time_in_which_passes_overlap_counts_once() {
        let mut passes = [[0.0, 4e6], [3e6, 5e6], [4e6, 8e6], [9e6, 10e6]];
        assert_eq!(times_of_frames(&mut passes, &[2, 4]).unwrap(), [5.0, 4.0]);
        // A frame does not have to draw anything.
        assert_eq!(times_of_frames(&mut passes, &[0, 4]).unwrap(), [0.0, 9.0]);
        assert!(times_of_frames(&mut [[2.0, 1.0]], &[1]).is_err());
        assert!(times_of_frames(&mut passes, &[5]).is_err());
    }

    #[test]
    fn passes_can_run_before_others_recorded_earlier() {
        let mut passes = [
            [4e6, 8e6],
            [0.0, 2e6],
            [12e6, 16e6],
            [9e6, 14e6],
            [10e6, 12e6],
            [18e6, 19e6],
            [15e6, 17e6],
        ];
        let times = times_of_frames(&mut passes, &[2, 5, 7]).unwrap();
        assert_eq!(times, [6.0, 7.0, 2.0]);
    }
}

//! Runs a demo of the website without a window. `page/demo.js` does the same in browsers.

use std::future::poll_fn;
use std::path::PathBuf;
use std::pin::pin;
use std::task::Poll;
use std::time::Instant;

use demos::list::List;
use demos::player::input::InputEvent;
use demos::player::{Offscreen, Player, PlayerOptions};
use rpixi::assets::{Assets, NativePlatform};
use rpixi_render::wgpu;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::desktop::{Pace, UnderWay, count_times, median, milliseconds};
use crate::scene::{Error, draw_calls, gpu_errors};

/// Frames are drawn one at a time in every second part, as in `page/demo.js`.
const PARTS: u32 = 6;

/// What stands for the directory `reference` in addresses. Nothing is ever sent there.
const REFERENCE: &str = "https://reference.invalid/";
/// What the demos load from the website, and where it is below `reference`, as on the desktop of `examples/demos`.
const REMOTE: [(&str, &str); 2] = [
    (
        "https://pixijs.com/assets/standard/",
        "pixijs-site/static/assets/standard",
    ),
    ("https://pixijs.com/assets/", "pixijs/examples/assets"),
];

/// What `page/demo.js` gets as well, and where the files are.
#[derive(Deserialize)]
pub struct Job {
    demo: String,
    copies: u32,
    input: Vec<InputEvent>,
    /// Of the page.
    size: [f32; 2],
    /// Otherwise only the draw calls are counted.
    #[serde(rename = "isTimed")]
    is_timed: bool,
    /// The steps that are measured. Those before are for warming up.
    first: u32,
    last: u32,
    /// `tests/demos.toml` as JSON.
    list: PathBuf,
    /// The directory `reference`.
    reference: PathBuf,
}

pub async fn run(job: Job) -> Result<Value, Error> {
    let list: List = serde_json::from_str(&std::fs::read_to_string(&job.list)?)?;
    let unknown = || format!("there is no demo {}", job.demo);
    let entry = list.entry(&job.demo).ok_or_else(unknown)?;
    let demo = demos::all().find(|demo| demo.id == job.demo);
    let mut platform = NativePlatform::new().mount(REFERENCE, &job.reference);
    for (address, directory) in REMOTE {
        platform = platform.mount(address, job.reference.join(directory));
    }
    let fonts = list.fonts_of(entry).into_iter();
    let mut player = Player::open(PlayerOptions {
        demo: demo.ok_or_else(unknown)?,
        screen: None,
        offscreen: Offscreen::Texture,
        backends: wgpu::Backends::PRIMARY,
        size: job.size,
        copies: job.copies,
        input: job.input.clone(),
        has_texts: true,
        assets: Assets::with_platform(platform),
        fonts: fonts
            .map(|(file, descriptor)| (format!("{REFERENCE}{file}"), descriptor))
            .collect(),
    })
    .await?;

    let mut under_way = UnderWay::new(player.app())?;
    let (mut held, mut cpu, mut draws) = (Vec::new(), Vec::new(), Vec::new());
    let (mut waited, mut longest) = (0.0, 0.0);
    let frames = (job.last + 1).saturating_sub(job.first);
    // `None` while warming up.
    let part_of = |step: u32| Some(step.checked_sub(job.first)? * PARTS / frames);
    let mut together = Together::default();
    for step in 1..=job.last {
        let part = part_of(step);
        let pace = match part {
            Some(part) if part % 2 == 1 => Pace::Alone,
            _ => Pace::Together,
        };
        if part.is_some() && part != part_of(step - 1) {
            under_way.finish()?;
            together.end(waited);
            if step == job.first {
                (waited, longest) = (0.0, 0.0);
            }
            if pace == Pace::Together {
                together.part = Some((Instant::now(), waited));
            }
        }
        let before = Instant::now();
        let (prepared, mut idle) = wait_for(player.prepare(step), &mut under_way).await?;
        prepared?;
        under_way.make_room(pace)?;
        if !job.is_timed {
            // What was drawn before, such as textures while loading, does not count.
            draw_calls(&mut player.app().context());
        }
        let drawing = Instant::now();
        player.frame()?;
        let drawn = milliseconds(drawing);
        under_way.add();
        if part.is_some() {
            let times = match pace {
                Pace::Together => &mut held,
                Pace::Alone => &mut cpu,
            };
            times.push(drawn);
            if !job.is_timed {
                draws.push(draw_calls(&mut player.app().context()));
            }
        }
        idle += wait_for(player.settled(), &mut under_way).await?.1;
        waited += idle;
        longest = f64::max(longest, milliseconds(before) - idle);
    }
    under_way.finish()?;
    together.end(waited);
    let errors = gpu_errors(&mut player.app().context());
    if !errors.is_empty() {
        return Err(errors.join("; ").into());
    }
    if !job.is_timed {
        return Ok(json!({ "stats": draws }));
    }
    Ok(json!({
        "frames": frames,
        "frameMs": together.ms / held.len() as f64,
        "heldMs": median(&held),
        "waitedMs": waited / f64::from(frames),
        "longestMs": longest,
        "cpuUs": count_times(&cpu),
        "backend": "metal",
    }))
}

/// The parts in which a frame starts while another one is with the GPU.
#[derive(Default)]
struct Together {
    /// How long all of them took, without waiting.
    ms: f64,
    /// When the current one began, and how long everything had waited before.
    part: Option<(Instant, f64)>,
}

impl Together {
    fn end(&mut self, waited: f64) {
        if let Some((start, before)) = self.part.take() {
            self.ms += milliseconds(start) - (waited - before);
        }
    }
}

/// Waits for what does not belong to the time: input, loading, and seeking in videos. Returns how long it took without the
/// time in which the GPU still had work.
async fn wait_for<T>(
    ready: impl Future<Output = T>,
    under_way: &mut UnderWay,
) -> Result<(T, f64), Error> {
    let start = Instant::now();
    let mut ready = pin!(ready);
    let first = poll_fn(|cx| Poll::Ready(ready.as_mut().poll(cx))).await;
    if let Poll::Ready(output) = first {
        return Ok((output, milliseconds(start)));
    }
    let working = Instant::now();
    under_way.finish()?;
    let worked = milliseconds(working);
    Ok((ready.await, milliseconds(start) - worked))
}

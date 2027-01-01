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

use crate::desktop::{UnderWay, count_times, milliseconds};
use crate::scene::{Error, draw_calls, gpu_errors};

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
    let (mut cpu, mut draws) = (Vec::new(), Vec::new());
    let (mut start, mut waited, mut longest) = (Instant::now(), 0.0, 0.0);
    for step in 1..=job.last {
        if step == job.first {
            under_way.finish()?;
            (start, waited, longest) = (Instant::now(), 0.0, 0.0);
        }
        let before = Instant::now();
        let (prepared, mut idle) = wait_for(player.prepare(step), &mut under_way).await?;
        prepared?;
        under_way.make_room()?;
        if !job.is_timed {
            // What was drawn before, such as textures while loading, does not count.
            draw_calls(&mut player.app().context());
        }
        let drawing = Instant::now();
        player.frame()?;
        let drawn = milliseconds(drawing);
        under_way.add();
        if step >= job.first {
            cpu.push(drawn);
            if !job.is_timed {
                draws.push(draw_calls(&mut player.app().context()));
            }
        }
        idle += wait_for(player.settled(), &mut under_way).await?.1;
        waited += idle;
        longest = f64::max(longest, milliseconds(before) - idle);
    }
    under_way.finish()?;
    let frames = cpu.len();
    let frame_ms = (milliseconds(start) - waited) / frames as f64;
    let errors = gpu_errors(&mut player.app().context());
    if !errors.is_empty() {
        return Err(errors.join("; ").into());
    }
    if !job.is_timed {
        return Ok(json!({ "stats": draws }));
    }
    Ok(json!({
        "frames": frames,
        "frameMs": frame_ms,
        "waitedMs": waited / frames as f64,
        "longestMs": longest,
        "cpuUs": count_times(&cpu),
        "backend": "metal",
    }))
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

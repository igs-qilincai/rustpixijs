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

use crate::desktop::{Loop, Pace, UnderWay, describe_loops, milliseconds};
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
    /// The steps are divided into as many parts.
    paces: Vec<Pace>,
    /// How many steps at the beginning of each part do not count.
    #[serde(default)]
    skip: u32,
    /// `tests/demos.toml` as JSON.
    list: PathBuf,
    /// The directory `reference`.
    reference: PathBuf,
}

pub async fn run(job: Job) -> Result<Value, Error> {
    let (steps, parts) = (job.last + 1 - job.first, u32::try_from(job.paces.len())?);
    let first_pace = *job.paces.first().ok_or("there is no pace")?;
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

    let scheduled_gc = crate::scene::configure_gc(&mut player.app().context(), false)?;
    let mut under_way = UnderWay::new(player.app())?;
    let mut draws = Vec::new();
    let mut waited = 0.0;
    let mut loops = Loops::default();
    for step in 1..=job.last {
        let place = place_of(step, job.first, steps, parts);
        let pace = place.map_or(first_pace, |(part, _)| job.paces[part as usize]);
        if let Some((_, since)) = place
            && (since == 0 || since == job.skip)
        {
            under_way.finish()?;
            loops.end_part(waited);
            if step == job.first {
                waited = 0.0;
            }
            if since == job.skip {
                loops.part = Some((pace, Instant::now(), waited));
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
        if !job.is_timed && step >= job.first {
            draws.push(draw_calls(&mut player.app().context()));
        }
        idle += wait_for(player.settled(), &mut under_way).await?.1;
        waited += idle;
        if loops.part.is_some() {
            let frames = loops.of(pace);
            frames.times.push(drawn);
            frames.longest = f64::max(frames.longest, milliseconds(before) - idle);
        }
    }
    under_way.finish()?;
    loops.end_part(waited);
    let errors = gpu_errors(&mut player.app().context());
    if !errors.is_empty() {
        return Err(errors.join("; ").into());
    }
    if !job.is_timed {
        return Ok(json!({ "stats": draws, "scheduledGc": scheduled_gc }));
    }
    let mut result = describe_loops(&loops.together, &loops.alone);
    result["waitedMs"] = json!(waited / f64::from(steps));
    result["scheduledGc"] = json!(scheduled_gc);
    result["backend"] = json!("metal");
    Ok(result)
}

/// In which part a step is, and how many steps of that part came before. `None` while warming up.
fn place_of(step: u32, first: u32, steps: u32, parts: u32) -> Option<(u32, u32)> {
    let at = step.checked_sub(first)?;
    let part = at * parts / steps;
    Some((part, at - (part * steps).div_ceil(parts)))
}

#[derive(Default)]
struct Loops {
    together: Loop,
    alone: Loop,
    /// What counts at the moment: its pace, when it began, and how long everything had waited before.
    part: Option<(Pace, Instant, f64)>,
}

impl Loops {
    fn of(&mut self, pace: Pace) -> &mut Loop {
        match pace {
            Pace::Together => &mut self.together,
            Pace::Alone => &mut self.alone,
        }
    }

    fn end_part(&mut self, waited: f64) {
        if let Some((pace, start, before)) = self.part.take() {
            self.of(pace).ms += milliseconds(start) - (waited - before);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parts_follow_each_other_without_gaps() {
        for (steps, parts) in [(300, 6), (12, 6), (90, 1), (31, 6)] {
            assert_eq!(place_of(30, 31, steps, parts), None);
            let places: Vec<_> = (31..31 + steps)
                .map(|step| place_of(step, 31, steps, parts).unwrap())
                .collect();
            assert_eq!((places[0], places.len()), ((0, 0), steps as usize));
            for pair in places.windows(2) {
                let [(part, since), next] = [pair[0], pair[1]];
                assert!(next == (part, since + 1) || next == (part + 1, 0));
            }
            assert_eq!(places.last().unwrap().0, parts - 1);
        }
    }
}

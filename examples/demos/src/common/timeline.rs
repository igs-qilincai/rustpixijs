//! Schedules for the demos, measured in seconds. The animated state belongs
//! to the demo. It can hold arbitrary numbers, for example the position of
//! a sprite, a camera zoom and a filter parameter.
//!
//! ```
//! use demos::common::{At, Ease, Timeline, Tween};
//! type Pan = Tween<[f64; 2]>;
//! let mut camera = [0.0, 1.0];
//! let mut pan = Timeline::<[f64; 2]>::default();
//! pan.defaults(1.0, Ease::None);
//! pan.add(At::End, Pan::to(|v| &mut v[0], 100.0));
//! pan.add(At::Together, Pan::to(|v| &mut v[1], 2.0));
//! pan.advance(&mut camera, 0.25);
//! assert_eq!(camera, [25.0, 1.25]);
//! ```

use std::collections::HashMap;

use super::timing::round_time;
use super::{Ease, Position, Repeat, Timing};

mod tween;
pub use tween::{Sample, Tween};

/// Where a child goes, before its own delay.
#[derive(Clone, Copy, Debug)]
pub enum At<'a> {
    End,
    Seconds(f64),
    /// Relative to the end. May be negative.
    After(f64),
    /// The start of the most recently added child, including its delay.
    Together,
    Label(&'a str, f64),
}

type Callback<T> = Box<dyn FnMut(&mut T)>;

type Render<T> = Box<dyn FnMut(&mut T, Sample)>;

enum Action<T> {
    Render(Render<T>),
    Call(Callback<T>),
    Nested(Box<Timeline<T>>),
}

struct Entry<T> {
    start: f64,
    timing: Timing,
    ease: Ease,
    action: Action<T>,
    complete: Option<Callback<T>>,
    last: Option<Position>,
}

impl<T> Entry<T> {
    fn visit(&mut self, state: &mut T, from: Option<f64>, time: f64, events: bool) {
        if let Action::Call(f) = &mut self.action {
            let crossed = match from {
                None => time >= self.start,
                Some(t) if t > time => t > self.start && time <= self.start,
                Some(t) => t < self.start && time >= self.start,
            };
            if events && crossed {
                f(state);
            }
            return;
        }
        let elapsed = round_time(time - self.start);
        let next = self.timing.at(elapsed);
        if self.last == next {
            return;
        }
        let before = self.last;
        self.last = next;
        match &mut self.action {
            Action::Call(_) => unreachable!(),
            Action::Nested(timeline) => timeline.render(state, elapsed, events),
            Action::Render(render) => render(
                state,
                Sample {
                    position: next,
                    ease: self.ease,
                },
            ),
        }
        if events
            && next.is_some_and(|p| p.complete)
            && !before.is_some_and(|p| p.complete)
            && let Some(done) = self.complete.as_mut()
        {
            done(state);
        }
    }
}

/// Children are ordered by their start time, then by insertion order.
/// Nested timelines share their parent's clock and animated state.
pub struct Timeline<T> {
    defaults: (f64, Ease),
    labels: HashMap<String, f64>,
    entries: Vec<Entry<T>>,
    recent: f64,
    timing: Timing,
    last: Option<Position>,
    elapsed: f64,
    speed: f64,
    paused: bool,
    killed: bool,
    update: Option<Callback<T>>,
    complete: Option<Callback<T>>,
}

impl<T> Default for Timeline<T> {
    fn default() -> Self {
        Self {
            defaults: (0.5, Ease::default()),
            labels: HashMap::new(),
            entries: Vec::new(),
            recent: 0.0,
            timing: Timing::new(0.0),
            last: None,
            elapsed: 0.0,
            speed: 1.0,
            paused: false,
            killed: false,
            update: None,
            complete: None,
        }
    }
}

impl<T> Timeline<T> {
    /// Duration before repeats, excluding the delay.
    pub fn duration(&self) -> f64 {
        self.timing.duration
    }

    pub fn defaults(&mut self, duration: f64, ease: Ease) -> &mut Self {
        self.defaults = (duration, ease);
        self
    }

    pub fn delay(&mut self, seconds: f64) -> &mut Self {
        self.timing.delay = seconds;
        self
    }

    pub fn repeat(&mut self, repeat: Repeat, yoyo: bool, delay: f64) -> &mut Self {
        self.timing.repeat = repeat;
        self.timing.yoyo = yoyo;
        self.timing.repeat_delay = delay;
        self
    }

    pub fn on_update(&mut self, update: impl FnMut(&mut T) + 'static) -> &mut Self {
        self.update = Some(Box::new(update));
        self
    }

    pub fn on_complete(&mut self, done: impl FnMut(&mut T) + 'static) -> &mut Self {
        self.complete = Some(Box::new(done));
        self
    }

    pub fn label(&mut self, name: &str, at: At<'_>) -> &mut Self {
        let time = self.resolve(at);
        self.labels.insert(name.to_owned(), time);
        self
    }

    fn resolve(&mut self, at: At<'_>) -> f64 {
        round_time(match at {
            At::End => self.duration(),
            At::Seconds(t) => t,
            At::After(offset) => self.duration() + offset,
            At::Together => self.recent,
            At::Label(name, offset) => {
                // A first reference creates the label at the current end.
                let end = self.duration();
                *self.labels.entry(name.to_owned()).or_insert(end) + offset
            }
        })
    }

    pub fn add(&mut self, at: At<'_>, tween: Tween<T>) -> &mut Self {
        let start = round_time(self.resolve(at) + tween.delay);
        let timing = Timing {
            duration: tween.duration.unwrap_or(self.defaults.0),
            repeat: tween.repeat,
            repeat_delay: tween.repeat_delay,
            yoyo: tween.yoyo,
            delay: 0.0,
        };
        self.recent = start;
        let end = round_time(start + timing.total_duration());
        self.timing.duration = self.duration().max(end);
        let index = self.entries.partition_point(|entry| entry.start <= start);
        self.entries.insert(
            index,
            Entry {
                start,
                timing,
                ease: tween.ease.unwrap_or(self.defaults.1),
                action: tween.action,
                complete: tween.complete,
                last: None,
            },
        );
        self
    }

    pub fn call(&mut self, at: At<'_>, callback: impl FnMut(&mut T) + 'static) -> &mut Self {
        self.add(
            at,
            Tween::action(Action::Call(Box::new(callback))).duration(0.0),
        )
    }

    pub fn nested(&mut self, at: At<'_>, child: Self) -> &mut Self {
        let duration = child.timing.delay + child.timing.total_duration();
        self.add(
            at,
            Tween::action(Action::Nested(Box::new(child))).duration(duration),
        )
    }

    pub fn pause(&mut self) {
        self.paused = true;
    }

    pub fn play(&mut self) {
        self.paused = false;
    }

    pub fn set_time_scale(&mut self, factor: f64) {
        self.speed = factor;
    }

    pub fn kill(&mut self) {
        self.killed = true;
        self.entries.clear();
        self.complete = None;
        self.update = None;
    }

    /// Return to the start, skip the initial delay, and keep the values
    /// captured on the first play. Do not call any callbacks while rewinding.
    pub fn restart(&mut self, state: &mut T) {
        self.paused = false;
        self.elapsed = self.timing.delay;
        self.render(state, self.elapsed, false);
    }

    /// Advance once before drawing, by delta_ms / 1000 on the application ticker.
    pub fn advance(&mut self, state: &mut T, seconds: f64) {
        if self.killed || self.paused || self.speed == 0.0 || self.last.is_some_and(|p| p.complete)
        {
            return;
        }
        self.elapsed += seconds * self.speed;
        self.render(state, self.elapsed, true);
    }

    fn render(&mut self, state: &mut T, elapsed: f64, events: bool) {
        let next = self.timing.at(elapsed);
        let old = self.last;
        self.last = next;
        let Some(at) = next else {
            if old.is_some() {
                self.rewind(state);
            }
            return;
        };
        let mut origin = old.map(|p| p.time);
        // A frame can cross the turn without landing on it. Visit the end
        // before going back so callbacks there run exactly once.
        if let Some(previous) = old
            && previous.iteration != at.iteration
            && events
        {
            let backwards = self.timing.yoyo && previous.iteration % 2 == 1;
            let end = if backwards { 0.0 } else { self.duration() };
            if previous.time != end {
                self.visit(state, origin, end, true);
                if let Some(update) = &mut self.update {
                    update(state);
                }
            }
            origin = Some(end);
            if !self.timing.yoyo {
                self.rewind(state);
                origin = None;
            }
        }
        self.visit(state, origin, at.time, events);
        if events {
            if let Some(update) = &mut self.update {
                update(state);
            }
            if at.complete
                && !old.is_some_and(|p| p.complete)
                && let Some(done) = &mut self.complete
            {
                done(state);
            }
        }
    }

    fn visit(&mut self, state: &mut T, from: Option<f64>, to: f64, events: bool) {
        if from.is_some_and(|t| t > to) {
            for entry in self.entries.iter_mut().rev() {
                entry.visit(state, from, to, events);
            }
        } else {
            for entry in &mut self.entries {
                if entry.start > to {
                    break;
                }
                entry.visit(state, from, to, events);
            }
        }
    }

    fn rewind(&mut self, state: &mut T) {
        for entry in self.entries.iter_mut().rev() {
            entry.visit(state, None, entry.start - 1.0, false);
        }
    }
}

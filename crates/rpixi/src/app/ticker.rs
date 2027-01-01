// Ported from PixiJS v8.24.0 src/ticker/Ticker.ts, TickerListener.ts and const.ts (MIT, see THIRD_PARTY_NOTICES.md).

use std::rc::Rc;

use rpixi_render::registry::Clock;

use super::Context;

/// Where a callback runs among the others. Higher ones come first.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct UpdatePriority(pub i32);

impl UpdatePriority {
    pub const INTERACTION: Self = Self(50);
    pub const HIGH: Self = Self(25);
    pub const NORMAL: Self = Self(0);
    /// The application draws the stage with this priority. Callbacks that share it run after that.
    pub const LOW: Self = Self(-25);
    pub const UTILITY: Self = Self(-50);
}

/// How much time has passed since the last update.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct Tick {
    /// In frames of 1/60 s: 1 if the screen has 60 Hz. Limited and scaled like `delta_ms`.
    pub delta_time: f64,
    /// Not more than [`Ticker::min_fps`] allows, and multiplied by [`Ticker::speed`].
    pub delta_ms: f64,
    /// The real time.
    pub elapsed_ms: f64,
}

/// Runs in every update of a [`Ticker`]. It gets the same context as an event handler.
pub type TickerCallback = Box<dyn FnMut(&mut Context<'_>, &Tick)>;

/// Identifies a callback. Never used twice by a ticker.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TickerId(u64);

enum Action {
    Call(TickerCallback),
    /// Of [`Action::Call`], while it runs.
    Running,
    Animate,
    Draw,
}

struct Listener {
    id: TickerId,
    priority: UpdatePriority,
    once: bool,
    action: Action,
}

/// What the application has to do next.
pub(super) enum Step {
    /// The callback has to be returned with [`Ticker::put_back`].
    Call(TickerId, TickerCallback),
    Animate,
    Draw,
}

/// Calls functions once per frame and tells them how much time has passed.
///
/// The application runs it, and a callback finds it in [`Services::ticker`](super::Services::ticker).
pub struct Ticker {
    clock: Rc<dyn Clock>,
    /// Those with the highest priority first.
    listeners: Vec<Listener>,
    last_id: u64,
    /// Whether an update is going on.
    is_updating: bool,
    /// The next of the listeners in the present update.
    next: usize,
    /// The callback that runs.
    running: Option<TickerId>,
    /// Whether it was removed. What is then added in its place has to wait, as in PixiJS.
    is_orphaned: bool,
    tick: Tick,
    last_time_ms: f64,
    speed: f64,
    is_started: bool,
    max_elapsed_ms: f64,
    /// 0 if there is no limit.
    min_elapsed_ms: f64,
    /// Keeps a steady distance between the updates if there is a limit.
    last_frame_ms: f64,
}

impl Ticker {
    /// How many frames there are in a millisecond if `delta_time` is 1.
    pub const TARGET_FPMS: f64 = 0.06;

    /// For an application that should go on with another ticker. It has to be started. The clock must be that of the
    /// application.
    ///
    /// An application has one ticker, which always draws the stage. An update that is going on ends when a callback
    /// replaces its ticker.
    pub fn new(clock: Rc<dyn Clock>) -> Self {
        let frame = 1.0 / Self::TARGET_FPMS;
        Self {
            clock,
            listeners: vec![
                Listener {
                    id: TickerId(1),
                    priority: UpdatePriority::HIGH,
                    once: false,
                    action: Action::Animate,
                },
                Listener {
                    id: TickerId(0),
                    priority: UpdatePriority::LOW,
                    once: false,
                    action: Action::Draw,
                },
            ],
            last_id: 1,
            is_updating: false,
            next: 0,
            running: None,
            is_orphaned: false,
            tick: Tick {
                delta_time: 1.0,
                delta_ms: frame,
                elapsed_ms: frame,
            },
            last_time_ms: -1.0,
            speed: 1.0,
            is_started: false,
            max_elapsed_ms: 100.0,
            min_elapsed_ms: 0.0,
            last_frame_ms: -1.0,
        }
    }

    /// Calls a function in every update, before the stage is drawn.
    pub fn add(&mut self, callback: impl FnMut(&mut Context<'_>, &Tick) + 'static) -> TickerId {
        self.add_with(UpdatePriority::NORMAL, callback)
    }

    /// Runs after the callbacks that have the same priority already. One that is added during an update still runs in
    /// it if its turn has not passed.
    pub fn add_with(
        &mut self,
        priority: UpdatePriority,
        callback: impl FnMut(&mut Context<'_>, &Tick) + 'static,
    ) -> TickerId {
        self.insert(priority, false, Box::new(callback))
    }

    /// Calls a function in the next update only.
    pub fn add_once(
        &mut self,
        priority: UpdatePriority,
        callback: impl FnMut(&mut Context<'_>, &Tick) + 'static,
    ) -> TickerId {
        self.insert(priority, true, Box::new(callback))
    }

    fn insert(
        &mut self,
        priority: UpdatePriority,
        once: bool,
        callback: TickerCallback,
    ) -> TickerId {
        self.last_id += 1;
        let id = TickerId(self.last_id);
        let index = self
            .listeners
            .partition_point(|other| other.priority >= priority);
        self.listeners.insert(
            index,
            Listener {
                id,
                priority,
                once,
                action: Action::Call(callback),
            },
        );
        let is_late = index < self.next || (index == self.next && self.is_orphaned);
        self.next += usize::from(is_late);
        id
    }

    /// The callback does not run any more, not even in the present update. Returns whether it was there.
    pub fn remove(&mut self, id: TickerId) -> bool {
        // Drawing and animation use reserved IDs.
        let index = self.listeners.iter().position(|other| other.id == id);
        let Some(index) = index.filter(|_| id.0 > 1) else {
            return false;
        };
        self.listeners.remove(index);
        self.next -= usize::from(index < self.next);
        self.is_orphaned |= self.running == Some(id);
        true
    }

    /// How many callbacks there are.
    pub fn count(&self) -> usize {
        self.listeners.len() - 2
    }

    /// Goes on. The time until now does not count, so the first update comes with the next frame.
    pub fn start(&mut self) {
        if !self.is_started {
            self.is_started = true;
            self.last_time_ms = self.clock.now_ms();
            self.last_frame_ms = self.last_time_ms;
        }
    }

    /// No callback runs any more, and the stage is not drawn. An update that is going on is completed.
    pub const fn stop(&mut self) {
        self.is_started = false;
    }

    pub const fn is_started(&self) -> bool {
        self.is_started
    }

    /// The times of the last update.
    pub const fn tick(&self) -> &Tick {
        &self.tick
    }

    /// When the last update was, on the clock of the application.
    pub const fn last_time_ms(&self) -> f64 {
        self.last_time_ms
    }

    pub const fn speed(&self) -> f64 {
        self.speed
    }

    /// Makes time go faster or slower for the callbacks.
    pub const fn set_speed(&mut self, speed: f64) {
        self.speed = speed;
    }

    /// Updates per second, going by the last one.
    pub fn fps(&self) -> f64 {
        1000.0 / self.tick.elapsed_ms
    }

    pub fn min_fps(&self) -> f64 {
        1000.0 / self.max_elapsed_ms
    }

    /// Limits the time that callbacks are told, for frames that took too long. From 0 to 60, and 10 at first.
    pub fn set_min_fps(&mut self, fps: f64) {
        self.max_elapsed_ms = 1.0 / (fps.max(0.0) / 1000.0).min(Self::TARGET_FPMS);
        // Not with `set_max_fps`: through rounding, both can call each other for ever, as they do in PixiJS.
        if self.min_elapsed_ms != 0.0 && fps > self.max_fps() {
            self.min_elapsed_ms = 1000.0 / fps;
        }
    }

    /// 0 if there is no limit.
    pub fn max_fps(&self) -> f64 {
        if self.min_elapsed_ms == 0.0 {
            0.0
        } else {
            (1000.0 / self.min_elapsed_ms).round()
        }
    }

    /// Leaves out frames, so that there are not more updates per second. 0 for no limit.
    pub fn set_max_fps(&mut self, fps: f64) {
        if fps > 0.0 {
            if fps < self.min_fps() {
                self.max_elapsed_ms = 1.0 / (fps / 1000.0);
            }
            self.min_elapsed_ms = 1000.0 / fps;
        } else {
            self.min_elapsed_ms = 0.0;
        }
    }

    /// Begins an update. `None` if no time has passed or the limit does not allow it yet.
    pub(super) fn begin(&mut self, now_ms: f64) -> Option<Tick> {
        if now_ms.is_nan() || now_ms <= self.last_time_ms {
            // After `start`, a frame can begin with an earlier time.
            self.tick = Tick {
                delta_time: 0.0,
                delta_ms: 0.0,
                elapsed_ms: 0.0,
            };
            self.last_time_ms = now_ms;
            return None;
        }
        let elapsed = now_ms - self.last_time_ms;
        self.tick.elapsed_ms = elapsed;
        if self.min_elapsed_ms > 0.0 {
            let delta = (now_ms - self.last_frame_ms).trunc();
            if delta < self.min_elapsed_ms {
                return None;
            }
            self.last_frame_ms = now_ms - delta % self.min_elapsed_ms;
        }
        self.tick.delta_ms = elapsed.min(self.max_elapsed_ms) * self.speed;
        self.tick.delta_time = self.tick.delta_ms * Self::TARGET_FPMS;
        self.is_updating = true;
        self.next = 0;
        Some(self.tick)
    }

    /// How long [`Ticker::begin`] leaves out updates from now on because of [`Ticker::set_max_fps`]. Browsers call for
    /// frames themselves.
    #[cfg(any(test, not(target_arch = "wasm32")))]
    pub(super) fn wait_ms(&self) -> f64 {
        if self.min_elapsed_ms == 0.0 {
            return 0.0;
        }
        // Only whole milliseconds count.
        let due = self.last_frame_ms + self.min_elapsed_ms.ceil();
        (due - self.clock.now_ms()).max(0.0)
    }

    /// What comes next in an update that [`Ticker::begin`] has begun.
    pub(super) fn next_step(&mut self) -> Option<Step> {
        while self.is_updating {
            let listener = self.listeners.get_mut(self.next)?;
            self.next += 1;
            self.is_orphaned = false;
            match std::mem::replace(&mut listener.action, Action::Running) {
                Action::Animate => {
                    listener.action = Action::Animate;
                    return Some(Step::Animate);
                }
                Action::Draw => {
                    listener.action = Action::Draw;
                    return Some(Step::Draw);
                }
                Action::Call(callback) => {
                    self.running = Some(listener.id);
                    return Some(Step::Call(listener.id, callback));
                }
                Action::Running => {}
            }
        }
        None
    }

    pub(super) fn put_back(&mut self, id: TickerId, callback: TickerCallback) {
        if self.running.take() != Some(id) {
            // It belongs to the ticker that this one has replaced.
            return;
        }
        let mut listeners = self.listeners.iter_mut();
        if let Some(listener) = listeners.find(|listener| listener.id == id) {
            if listener.once {
                self.remove(id);
            } else {
                listener.action = Action::Call(callback);
            }
        }
    }

    pub(super) const fn end(&mut self, now_ms: f64) {
        self.is_updating = false;
        self.is_orphaned = false;
        self.last_time_ms = now_ms;
    }
}

#[cfg(test)]
mod tests {
    use rpixi_render::registry::ManualClock;
    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test as test;

    use super::*;

    /// Whoever sleeps that long misses nothing, and does not wake for nothing.
    #[test]
    fn the_wait_ends_when_the_limit_allows_an_update() {
        let clock = ManualClock::default();
        let mut ticker = Ticker::new(Rc::new(clock.clone()));
        ticker.start();
        assert_eq!(ticker.wait_ms(), 0.0);
        for fps in [10.0, 48.0, 60.0, 100.0, 1000.0] {
            ticker.set_max_fps(fps);
            for early in [0.25, 0.5, 0.75] {
                let wait = ticker.wait_ms();
                assert!((0.0..=1000.0 / fps + 1.0).contains(&wait), "{fps}: {wait}");
                if wait > early {
                    clock.advance(wait - early);
                    assert!(ticker.begin(clock.now_ms()).is_none(), "{fps}");
                    assert_eq!(ticker.wait_ms(), early);
                }
                clock.advance(ticker.wait_ms() + early);
                assert!(ticker.begin(clock.now_ms()).is_some(), "{fps}");
                ticker.end(clock.now_ms());
            }
        }
    }
}

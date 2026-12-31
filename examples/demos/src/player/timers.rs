use rpixi::app::Context;

use crate::demo::DemoResult;

pub type TimerCallback = Box<dyn FnMut(&mut Context<'_>) -> DemoResult>;

/// Identifies a timer. Never used twice by a demo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TimerId(u64);

struct Timer {
    id: TimerId,
    due_ms: f64,
    interval_ms: Option<f64>,
    /// `None` while it runs.
    callback: Option<TimerCallback>,
}

/// The timers of a page.
#[derive(Default)]
pub struct Timers {
    timers: Vec<Timer>,
    last_id: u64,
}

impl Timers {
    pub fn add(
        &mut self,
        due_ms: f64,
        interval_ms: Option<f64>,
        callback: TimerCallback,
    ) -> TimerId {
        self.last_id += 1;
        let id = TimerId(self.last_id);
        self.timers.push(Timer {
            id,
            due_ms,
            interval_ms,
            callback: Some(callback),
        });
        id
    }

    pub fn remove(&mut self, id: TimerId) {
        self.timers.retain(|timer| timer.id != id);
    }

    /// The next timer that is due until `end_ms`, and when it was. Whoever runs it has to return the callback with
    /// [`Timers::put_back`].
    pub fn take_next(&mut self, end_ms: f64) -> Option<(TimerId, f64, TimerCallback)> {
        let timers = self.timers.iter_mut();
        let due = timers.filter(|timer| timer.due_ms <= end_ms);
        // The first one of those that are due at the same time.
        let timer = due.min_by(|a, b| a.due_ms.total_cmp(&b.due_ms))?;
        let (id, due_ms) = (timer.id, timer.due_ms);
        let callback = timer.callback.take()?;
        match timer.interval_ms {
            Some(interval) => timer.due_ms += interval,
            None => self.remove(id),
        }
        Some((id, due_ms, callback))
    }

    /// Does nothing if the timer was removed.
    pub fn put_back(&mut self, id: TimerId, callback: TimerCallback) {
        if let Some(timer) = self.timers.iter_mut().find(|timer| timer.id == id) {
            timer.callback = Some(callback);
        }
    }
}

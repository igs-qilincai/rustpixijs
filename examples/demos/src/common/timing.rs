//! Seconds on the clock of a demo. Each tween has its own schedule, which
//! may be nested inside another, e.g. to repeat a whole staggered sequence.

#[derive(Clone, Copy, Debug)]
pub enum Stagger {
    Each(f64),
    Amount(f64),
}

impl Stagger {
    pub fn offset(self, index: usize, count: usize) -> f64 {
        match self {
            Self::Each(seconds) => round_time(seconds * index as f64),
            Self::Amount(total) if count > 1 => {
                round_time(total * index as f64 / (count - 1) as f64)
            }
            Self::Amount(_) => 0.0,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub enum Repeat {
    /// Number of extra plays. Zero plays the animation once.
    Times(u32),
    Forever,
}

#[derive(Clone, Copy, Debug)]
pub struct Timing {
    pub duration: f64,
    pub delay: f64,
    pub repeat: Repeat,
    pub repeat_delay: f64,
    pub yoyo: bool,
}

impl Default for Timing {
    fn default() -> Self {
        Self::new(0.5)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Position {
    /// Seconds since the start of the current play, counting down on the way back.
    pub time: f64,
    pub progress: f64,
    /// Starting at zero.
    pub iteration: u64,
    pub complete: bool,
}

// Tween times are observable to seven decimal places. Count those units to
// keep exact repeat boundaries on the preceding play, even after a long jump.
const UNITS: f64 = 1e7;

fn ticks(seconds: f64) -> u64 {
    (seconds * UNITS).round() as u64
}

pub(super) fn round_time(seconds: f64) -> f64 {
    (seconds * UNITS + 0.5).floor() / UNITS
}

impl Timing {
    pub const fn new(duration: f64) -> Self {
        Self {
            duration,
            delay: 0.0,
            repeat: Repeat::Times(0),
            repeat_delay: 0.0,
            yoyo: false,
        }
    }

    /// Includes all repeats but excludes the initial delay.
    pub fn total_duration(self) -> f64 {
        match self.repeat {
            Repeat::Times(n) => {
                let duration = round_time(self.duration);
                round_time(duration + f64::from(n) * (duration + self.repeat_delay))
            }
            Repeat::Forever => f64::INFINITY,
        }
    }

    /// `None` during the initial delay. A negative delay starts partway through.
    pub fn at(self, elapsed: f64) -> Option<Position> {
        let age = round_time(elapsed - self.delay);
        if age < 0.0 {
            return None;
        }
        let duration = ticks(self.duration);
        let period = duration.saturating_add(ticks(self.repeat_delay));
        let complete = age >= self.total_duration();
        let age = ticks(age);
        let (iteration, mut time) = match self.repeat {
            Repeat::Times(n) if complete => (u64::from(n), duration),
            _ if period == 0 => (0, 0),
            _ => {
                let play = age.saturating_sub(1) / period;
                (play, (age - play * period).min(duration))
            }
        };
        let reverse = self.yoyo && iteration % 2 == 1;
        if reverse {
            time = duration - time;
        }
        let progress = if duration == 0 {
            if reverse { 0.0 } else { 1.0 }
        } else {
            time as f64 / duration as f64
        };
        Some(Position {
            time: time as f64 / UNITS,
            progress,
            iteration,
            complete,
        })
    }
}

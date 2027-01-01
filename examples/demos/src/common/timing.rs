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
        let seconds = elapsed - self.delay;
        let age = round_time(seconds);
        if age < 0.0 {
            return None;
        }
        let duration = ticks(self.duration);
        let period = round_time(self.duration) + self.repeat_delay;
        let complete = age >= self.total_duration();
        let (iteration, mut time) = match self.repeat {
            Repeat::Times(n) if complete => (u64::from(n), duration),
            _ if period == 0.0 => (0, 0),
            Repeat::Times(0) => (0, ticks(age).min(duration)),
            _ => {
                // The repeat boundary uses the cycle count rounded to seven
                // places, independently of the rounding of the local clock.
                let cycles = round_time(seconds / period);
                if cycles >= 1.0 && cycles.fract() == 0.0 {
                    (cycles as u64 - 1, duration)
                } else {
                    (cycles as u64, ticks(seconds % period).min(duration))
                }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_repeat_boundaries_follow_the_rounded_cycle_fraction() {
        // Observed with GSAP 3.14.2 totalTime(), iteration() and time().
        let repeating = Timing {
            repeat: Repeat::Forever,
            ..Timing::new(5.6)
        };
        for t in [5.5999998, 5.5999999, 5.6, 5.6000001, 5.6000002] {
            let position = repeating.at(t).unwrap();
            assert_eq!((position.iteration, position.time), (0, 5.6), "{t}");
        }
        let next = repeating.at(5.6000003).unwrap();
        assert_eq!((next.iteration, next.time), (1, 0.0000003));
        assert_eq!(repeating.at(0.0000001).unwrap().time, 0.0000001);
        let twice = Timing {
            duration: 2.0,
            ..repeating
        };
        assert_eq!(twice.at(1.9999999).unwrap().time, 2.0);
        assert_eq!(twice.at(2.0000001).unwrap().time, 0.0000001);
        // The elapsed time may still round to 0.4 while the fraction has
        // advanced to the start of the next cycle.
        let short = Timing {
            duration: 0.4,
            ..repeating
        };
        let just_after = short.at(0.40000004).unwrap();
        assert_eq!((just_after.iteration, just_after.time), (1, 0.0));
        let just_before = short.at(0.39999996).unwrap();
        assert_eq!((just_before.iteration, just_before.time), (0, 0.4));
        let yoyo = Timing {
            duration: 1.,
            repeat_delay: 1.2,
            yoyo: true,
            ..repeating
        };
        let turn = yoyo.at(4.4000001).unwrap();
        assert_eq!((turn.iteration, turn.time), (1, 0.));
        // Ordinary one-shot tweens do not use this rounding.
        assert_eq!(Timing::new(5.6).at(5.5999999).unwrap().time, 5.5999999);
    }
}

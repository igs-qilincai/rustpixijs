// Timing follows PixiJS v8.24.0 src/scene/sprite-animated/AnimatedSprite.ts (MIT, see THIRD_PARTY_NOTICES.md).

use std::rc::Rc;

use crate::interface::Texture;

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum AnimationError {
    #[error("an animated sprite needs at least one frame")]
    Empty,
    #[error("frame {0} needs a positive duration with a distinct finite end time")]
    InvalidDuration(usize),
    #[error("frame {frame} is outside 0..{total}")]
    InvalidFrame { frame: usize, total: usize },
}

/// A texture with its own duration, in milliseconds at normal speed.
#[derive(Clone, Debug)]
pub struct FrameObject {
    pub texture: Texture,
    pub time_ms: f64,
}

/// A sequence of textures. Clones share the textures and timing, so many sprites can play the same sequence.
#[derive(Clone, Debug)]
pub struct AnimationFrames {
    textures: Rc<[Texture]>,
    timing: Option<Timing>,
}

#[derive(Clone, Debug)]
struct Timing {
    durations: Rc<[f64]>,
    /// End of each frame in thousandths of a tick. Strictly increasing.
    /// A millisecond is 60 of these units, so integer milliseconds and quarter ticks
    /// both have exact representations without division by 60.
    ends: Rc<[f64]>,
}

impl AnimationFrames {
    /// Each frame takes 1/60 s at normal speed. Accepts a spritesheet animation directly.
    pub fn new(textures: impl Into<Rc<[Texture]>>) -> Result<Self, AnimationError> {
        let textures = textures.into();
        if textures.is_empty() {
            return Err(AnimationError::Empty);
        }
        Ok(Self {
            textures,
            timing: None,
        })
    }

    pub fn timed(frames: impl IntoIterator<Item = FrameObject>) -> Result<Self, AnimationError> {
        let mut textures = Vec::new();
        let mut durations = Vec::new();
        let mut cycle_ms = 0.0;
        let mut ends = Vec::new();
        for (index, frame) in frames.into_iter().enumerate() {
            cycle_ms += frame.time_ms;
            let end = cycle_ms * 60.0;
            // Leave room for the playhead plus one more cycle before wrapping.
            if !(end > ends.last().copied().unwrap_or(0.0) && end <= f64::MAX / 2.0) {
                return Err(AnimationError::InvalidDuration(index));
            }
            ends.push(end);
            textures.push(frame.texture);
            durations.push(frame.time_ms);
        }
        let mut frames = Self::new(textures)?;
        frames.timing = Some(Timing {
            durations: durations.into(),
            ends: ends.into(),
        });
        Ok(frames)
    }

    pub fn textures(&self) -> &[Texture] {
        &self.textures
    }

    pub fn durations_ms(&self) -> Option<&[f64]> {
        self.timing.as_ref().map(|timing| &*timing.durations)
    }

    pub(super) fn start(&self, frame: usize) -> Playhead {
        let origin = match &self.timing {
            None => frame as f64,
            Some(_) if frame == 0 => 0.0,
            Some(timing) => timing.ends[frame - 1],
        };
        Playhead::at(origin)
    }

    pub(super) fn index(&self, time: &Playhead) -> usize {
        match &self.timing {
            Some(timing) => timing.ends.partition_point(|&end| end <= time.position()),
            None => time
                .position()
                .floor()
                .rem_euclid(self.textures.len() as f64) as usize,
        }
    }

    /// Returns the final frame if playback ends.
    pub(super) fn advance(&self, time: &mut Playhead, step: f64, looping: bool) -> Option<usize> {
        let total = self.textures.len();
        let cycle = match &self.timing {
            Some(timing) => {
                let cycle = timing.ends[total - 1];
                let step = step * 1000.0;
                if !step.is_finite() {
                    return None;
                }
                let step = if looping && step.abs() >= cycle {
                    step % cycle
                } else {
                    step
                };
                time.add(step);
                cycle
            }
            None => {
                // Match the rounding of PixiJS for ordinary sprites, including across loops.
                time.origin += step;
                total as f64
            }
        };
        let next = time.position();
        if !looping && !(0.0..cycle).contains(&next) {
            let last = if next < 0.0 { 0 } else { total - 1 };
            *time = self.start(last);
            return Some(last);
        }
        if self.timing.is_some() {
            // At most one wrap after removing whole cycles. A tiny reverse step can
            // round up to the end of the cycle, which still belongs to its last frame.
            if next < 0.0 {
                *time = Playhead::at((cycle + next).min(cycle.next_down()));
            } else if next >= cycle {
                *time = Playhead::at((next - cycle) % cycle);
            }
        } else if next.abs() > (1_u64 << 40) as f64 {
            // A huge jump should not leave the playhead too large to advance next time.
            *time = Playhead::at(next % cycle);
        }
        None
    }
}

/// Count time since the last seek or wrap. Never recover elapsed time from a fraction of
/// a frame. Doing so introduces a new rounding error for every frame crossed in reverse.
#[derive(Default)]
pub(super) struct Playhead {
    origin: f64,
    elapsed: f64,
    correction: f64,
}

impl Playhead {
    fn at(origin: f64) -> Self {
        Self {
            origin,
            ..Self::default()
        }
    }

    pub(super) fn position(&self) -> f64 {
        self.origin + self.elapsed
    }

    /// Kahan summation keeps small steps when adding them to a long interval.
    fn add(&mut self, step: f64) {
        let adjusted = step - self.correction;
        let sum = self.elapsed + adjusted;
        self.correction = (sum - self.elapsed) - adjusted;
        self.elapsed = sum;
    }
}

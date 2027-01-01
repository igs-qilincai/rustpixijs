// Timing follows PixiJS v8.24.0 src/scene/sprite-animated/AnimatedSprite.ts (MIT, see THIRD_PARTY_NOTICES.md).

use std::rc::Rc;

use crate::interface::Texture;

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum AnimationError {
    #[error("an animated sprite needs at least one frame")]
    Empty,
    #[error("frame {0} needs a positive finite duration and the total must be finite")]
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
    cycle_ms: f64,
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
        for (index, frame) in frames.into_iter().enumerate() {
            cycle_ms += frame.time_ms;
            if frame.time_ms <= 0.0 || !cycle_ms.is_finite() {
                return Err(AnimationError::InvalidDuration(index));
            }
            textures.push(frame.texture);
            durations.push(frame.time_ms);
        }
        let mut frames = Self::new(textures)?;
        frames.timing = Some(Timing {
            durations: durations.into(),
            cycle_ms,
        });
        Ok(frames)
    }

    pub fn textures(&self) -> &[Texture] {
        &self.textures
    }

    pub fn durations_ms(&self) -> Option<&[f64]> {
        self.timing.as_ref().map(|timing| &*timing.durations)
    }

    pub(super) fn index(&self, time: f64) -> usize {
        time.floor().rem_euclid(self.textures.len() as f64) as usize
    }

    pub(super) fn advance(&self, time: f64, elapsed: f64, looping: bool) -> f64 {
        let Some(timing) = &self.timing else {
            return time + elapsed;
        };
        let mut ms = elapsed / 60.0 * 1000.0;
        if !ms.is_finite() {
            return time;
        }
        // Skip whole cycles on long jumps, without losing the fractional frame already played.
        if ms.abs() >= timing.cycle_ms {
            if !looping {
                return if ms < 0.0 {
                    -1.0
                } else {
                    self.textures.len() as f64
                };
            }
            ms %= timing.cycle_ms;
        }
        let mut frame = time.floor();
        // Measure from the beginning of the frame even on reverse playback.
        let duration = timing.durations[self.index(frame)];
        let mut remaining = (time - frame) * duration + ms;
        // Include rounding of the ticker conversion and, for a partial frame, the stored
        // fraction. The error can surface several frames later when durations cancel out.
        let mut rounding = ms.abs() * (2.0 * f64::EPSILON);
        if time != frame {
            rounding += time.abs().max(1.0) * f64::EPSILON * duration;
        }
        // At most one trip around the sequence. Bound the work even when subtracting one of the
        // durations would leave exactly the same floating-point value.
        for _ in 0..=self.textures.len() {
            if remaining < 0.0 {
                if -remaining <= rounding {
                    return frame;
                }
                frame -= 1.0;
                let duration = timing.durations[self.index(frame)];
                remaining += duration;
                if remaining >= 0.0 {
                    // A real step back can be smaller than one ULP of this frame's duration.
                    return (frame + remaining / duration).min((frame + 1.0).next_down());
                }
                rounding += remaining.abs() * f64::EPSILON;
            } else {
                let duration = timing.durations[self.index(frame)];
                if remaining < duration {
                    return frame + remaining / duration;
                }
                remaining -= duration;
                frame += 1.0;
            }
        }
        frame
    }
}

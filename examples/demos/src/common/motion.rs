//! Movements used by the interactive examples. Numeric tests drive GSAP,
//! Physics2DPlugin, PixiPlugin and InertiaPlugin through their public APIs.

use rpixi_core::interface::{NodeId, SceneError};
use rpixi_core::scene::Scene;

use super::timing::round_time;
use super::{Ease, Tween};

/// A demo can keep these properties in double precision between frames.
/// Read an animated property directly here, for example the angle of a
/// cannon when launching a projectile.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PixiProperties {
    pub x: f64,
    pub y: f64,
    pub scale_x: f64,
    pub scale_y: f64,
    pub angle: f64,
    pub alpha: f64,
}

impl Default for PixiProperties {
    fn default() -> Self {
        Self {
            x: 0.,
            y: 0.,
            scale_x: 1.,
            scale_y: 1.,
            angle: 0.,
            alpha: 1.,
        }
    }
}

impl PixiProperties {
    /// Initialize once from a node. Further tweens should start with the
    /// previous values here, to avoid rounding to f32 on every change.
    pub fn read(scene: &Scene, node: NodeId) -> Self {
        let position = scene.position(node);
        let scale = scene.scale(node);
        Self {
            x: position.x.into(),
            y: position.y.into(),
            scale_x: scale.x.into(),
            scale_y: scale.y.into(),
            angle: scene.angle(node).into(),
            alpha: scene.alpha(node).into(),
        }
    }

    /// Write all six properties. Leave the pivot, origin and skew alone.
    pub fn apply(&self, scene: &mut Scene, node: NodeId) -> Result<(), SceneError> {
        scene.set_position(node, [self.x as f32, self.y as f32])?;
        scene.set_scale(node, [self.scale_x as f32, self.scale_y as f32])?;
        scene.set_angle(node, self.angle as f32)?;
        scene.set_alpha(node, self.alpha as f32)
    }
}

/// A reusable tween of a scalar property. Changing the target starts a new
/// movement from the current, unrounded value.
pub struct QuickTo {
    duration: f64,
    ease: Ease,
    from: f64,
    to: f64,
    elapsed: f64,
    start: f64,
}

impl QuickTo {
    pub fn new(initial: f64, duration: f64, ease: Ease) -> Self {
        Self {
            duration,
            ease,
            from: initial,
            to: initial,
            elapsed: 0.,
            start: 0.,
        }
    }

    pub fn target(&mut self, value: f64) {
        self.from = self.current();
        self.to = value;
        self.start = round_time(self.elapsed);
    }

    fn current(&self) -> f64 {
        let age = round_time(self.elapsed) - self.start;
        if age >= self.duration {
            return self.to;
        }
        self.from + (self.to - self.from) * self.ease.sample(age / self.duration)
    }

    /// Call once per frame, including frames with no new input.
    pub fn advance(&mut self, seconds: f64) -> f64 {
        self.elapsed += seconds;
        (self.current() * 1e6 + 0.5).floor() / 1e6
    }
}

/// The two motion plugins expose coordinates with four decimal places.
fn coordinate(value: f64) -> f64 {
    (value * 1e4 + 0.5).floor() / 1e4
}

/// A projectile on a screen whose positive y axis points down.
#[derive(Clone, Copy, Debug)]
pub struct Physics2D {
    velocity: [f64; 2],
    gravity: f64,
}

impl Physics2D {
    /// Pixels per second, clockwise degrees from the right, and pixels per second squared.
    pub fn new(speed: f64, angle: f64, gravity: f64) -> Self {
        let (sin, cos) = angle.to_radians().sin_cos();
        Self {
            velocity: [speed * cos, speed * sin],
            gravity,
        }
    }

    pub fn at(&self, [x, y]: [f64; 2], seconds: f64) -> [f64; 2] {
        [
            coordinate(x + self.velocity[0] * seconds),
            coordinate(y + self.velocity[1] * seconds + 0.5 * self.gravity * seconds * seconds),
        ]
    }
}

impl<T> Tween<T> {
    /// Read launch parameters on the first active frame. Physics uses the
    /// local time even when other properties have easing.
    pub fn physics_2d(
        body: impl Fn(&mut T) -> &mut PixiProperties + 'static,
        mut launch: impl FnMut(&T) -> Physics2D + 'static,
    ) -> Self {
        let mut shot = None;
        Self::new(move |state, sample| {
            let (start, motion) = *shot.get_or_insert_with(|| {
                let p = body(state);
                ([p.x, p.y], launch(state))
            });
            let p = body(state);
            [p.x, p.y] = sample
                .position
                .map_or(start, |at| motion.at(start, at.time));
        })
    }
}

/// The pointer-over effect flings a sprite and brings it back to (0, 0).
/// Both axes finish together, even when one of them barely moves.
#[derive(Clone, Copy, Debug)]
pub struct Inertia {
    start: [f64; 2],
    velocity: [f64; 2],
    duration: f64,
}

// Match the distance of uniform motion over the first 5% of a quartic ease-out.
fn travel(velocity: f64, seconds: f64) -> f64 {
    velocity * seconds * 0.05 / Ease::Power3Out.sample(0.05)
}

impl Inertia {
    /// Positions in pixels, velocities in pixels per second. Only the default
    /// resistance and the fixed destination used in the demo are supported.
    pub fn return_to_origin(start: [f64; 2], velocity: [f64; 2]) -> Self {
        // Observations from duration() after the first render. Each axis
        // requests a stopping time at 100 px/s². The first axis to reach its
        // destination allows one more second for the other to settle.
        let mut stop: f64 = 0.2;
        let mut limit: f64 = 10.;
        for (x, v) in start.into_iter().zip(velocity) {
            let speed = v.abs();
            let duration = (speed / 100.).max(0.2);
            let projected = x + travel(v, duration);
            stop = stop.max(duration);
            if projected == 0. {
                continue;
            }
            // Very slow motion, or a slow throw away from the destination,
            // uses a fixed settling time.
            let arrival = if speed < 15. || (speed < 45. && projected * v > 0.) {
                1.18
            } else {
                (x / travel(v, 1.)).abs()
            };
            stop = stop.max(arrival);
            limit = limit.min(arrival + 1.);
        }
        Self {
            start,
            velocity,
            duration: stop.min(limit),
        }
    }

    /// The public clock rounds the duration to seven places. The
    /// distance of the throw uses the original time.
    pub fn duration(&self) -> f64 {
        round_time(self.duration)
    }

    pub fn at(&self, progress: f64) -> [f64; 2] {
        let p = Ease::Power3Out.sample(progress);
        std::array::from_fn(|i| {
            let distance = travel(self.velocity[i], self.duration);
            coordinate(self.start[i] * (1. - p * p) + distance * p * (1. - p))
        })
    }

    pub fn tween<T>(self, body: impl Fn(&mut T) -> &mut PixiProperties + 'static) -> Tween<T> {
        Tween::new(move |state, sample| {
            let p = body(state);
            [p.x, p.y] = sample
                .position
                .map_or(self.start, |at| self.at(at.progress));
        })
        .duration(self.duration())
    }
}

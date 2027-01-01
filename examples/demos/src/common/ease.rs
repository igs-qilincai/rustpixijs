//! Curves used by the demos. The names and numerical behavior are checked
//! against the public GSAP API in tests/gsap.mjs.

use std::f64::consts::{FRAC_PI_2, PI, TAU};

#[derive(Clone, Copy, Debug, Default)]
pub enum Ease {
    None,
    #[default]
    Power1Out,
    Power2Out,
    Power3Out,
    Power4Out,
    Power1InOut,
    Power2InOut,
    Power3InOut,
    SineOut,
    SineInOut,
    BackOut(f64),
    BackInOut(f64),
    ElasticOut,
    ExpoOut,
}

impl Ease {
    pub const BACK: Self = Self::BackOut(1.70158);

    /// The input is between zero and one. Some curves overshoot.
    pub fn sample(self, progress: f64) -> f64 {
        let p = progress;
        let q = 1.0 - p;
        let symmetric = |f: fn(f64) -> f64| {
            let half = 0.5 * f(2.0 * p.min(q));
            if p < 0.5 { half } else { 1.0 - half }
        };
        match self {
            Self::None => p,
            Self::Power1Out => 1.0 - q * q,
            Self::Power2Out => 1.0 - q.powi(3),
            Self::Power3Out => 1.0 - q.powi(4),
            Self::Power4Out => 1.0 - q.powi(5),
            Self::Power1InOut => symmetric(|t| t * t),
            Self::Power2InOut => symmetric(|t| t.powi(3)),
            Self::Power3InOut => symmetric(|t| t.powi(4)),
            Self::SineOut => (p * FRAC_PI_2).sin(),
            Self::SineInOut => 0.5 - 0.5 * (p * PI).cos(),
            Self::BackOut(s) => 1.0 + q * q * (s - (1.0 + s) * q),
            Self::BackInOut(s) => {
                let t = 2.0 * p.min(q);
                let half = 0.5 * t * t * ((1.0 + s) * t - s);
                if p < 0.5 { half } else { 1.0 - half }
            }
            Self::ElasticOut if p == 1.0 => 1.0,
            Self::ElasticOut => 1.0 - (-10.0 * p).exp2() * (TAU * p / 0.3).cos(),
            Self::ExpoOut => 1.0 - (q * (-10.0 * p).exp2() + p * q.powi(6)),
        }
    }

    /// The demos read the rounded property, including when the next tween starts.
    pub fn value(self, from: f64, to: f64, progress: f64) -> f64 {
        let value = from + (to - from) * self.sample(progress);
        (value * 1e6 + 0.5).floor() / 1e6
    }
}

/// An array of equally spaced values. The ease of the whole array is
/// independent of the ease of its segments and of any other properties.
#[derive(Clone, Debug)]
pub struct Keyframes {
    values: Vec<f64>,
    pub ease: Ease,
    pub ease_each: Ease,
}

impl Keyframes {
    pub fn new(values: impl Into<Vec<f64>>) -> Self {
        let values = values.into();
        assert!(!values.is_empty());
        Self {
            values,
            ease: Ease::None,
            ease_each: Ease::Power1InOut,
        }
    }

    pub fn value(&self, progress: f64) -> f64 {
        let last = self.values.len() - 1;
        let time = self.ease.sample(progress).clamp(0.0, 1.0) * last as f64;
        let index = time as usize;
        if index == last {
            return self.values[last];
        }
        self.ease_each.value(
            self.values[index],
            self.values[index + 1],
            time - index as f64,
        )
    }
}

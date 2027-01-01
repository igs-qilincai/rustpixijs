//! What several demos share: easing functions, timelines, the drop shadow, and the scenery of the demos
//! that use `shared/setup.ts` upstream.

mod ease;
pub mod random;
mod timing;

pub use ease::{Ease, Keyframes};
pub use timing::{Position, Repeat, Stagger, Timing};

mod timeline;
pub use timeline::{At, Sample, Timeline, Tween};

mod motion;
pub use motion::{Inertia, Physics2D, PixiProperties, QuickTo};

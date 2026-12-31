// Ported from PixiJS v8.24.0 src/maths/misc/const.ts (MIT, see THIRD_PARTY_NOTICES.md).

use std::f64::consts::{PI, TAU};

/// Two pi, one full turn in radians.
pub const PI_2: f32 = TAU as f32;

/// Multiplier that converts radians to degrees.
pub const RAD_TO_DEG: f32 = (180.0 / PI) as f32;

/// Multiplier that converts degrees to radians.
pub const DEG_TO_RAD: f32 = (PI / 180.0) as f32;

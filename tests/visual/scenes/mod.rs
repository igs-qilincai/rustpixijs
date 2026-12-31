//! The scenes of every milestone.
//!
//! This file is complete and stays as it is. A work line only touches the directory of its own
//! milestone: it adds one file per scene and lists it in the `mod.rs` of that directory. The README
//! describes the steps.

pub mod m0;
pub mod m1;
pub mod m2;
pub mod m3;
pub mod m4;
pub mod m5;
pub mod m6a;
pub mod m6b;
pub mod m8;
pub mod m9;

use crate::manifest::Milestone;
use crate::scene::Scene;

pub fn of(milestone: Milestone) -> &'static [Scene] {
    match milestone {
        Milestone::M0 => m0::SCENES,
        Milestone::M1 => m1::SCENES,
        Milestone::M2 => m2::SCENES,
        Milestone::M3 => m3::SCENES,
        Milestone::M4 => m4::SCENES,
        Milestone::M5 => m5::SCENES,
        Milestone::M6a => m6a::SCENES,
        Milestone::M6b => m6b::SCENES,
        Milestone::M8 => m8::SCENES,
        Milestone::M9 => m9::SCENES,
    }
}

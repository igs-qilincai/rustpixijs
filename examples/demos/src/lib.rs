//! The demos of the PixiJS website, written with rpixi. `tests/demos.toml` lists them, and the README of
//! this directory explains how to port one.
//!
//! Every demo has its module already, in the directory of the work line that ports it. The `mod.rs`
//! files of these directories are complete and stay as they are.

pub mod common;
pub mod content;
pub mod demo;
pub mod effects;
pub mod list;
pub mod objects;
pub mod player;

use demo::Demo;

/// All demos by group. The names of the groups are those in `tests/demos.toml`.
pub const GROUPS: &[(&str, &[Demo])] = &[
    ("objects", objects::DEMOS),
    ("content", content::DEMOS),
    ("effects", effects::DEMOS),
];

/// All demos in the order of their groups.
pub fn all() -> impl Iterator<Item = &'static Demo> {
    GROUPS.iter().flat_map(|(_, demos)| demos.iter())
}

/// Those that can be shown.
pub fn ported() -> impl Iterator<Item = &'static Demo> {
    all().filter(|demo| demo.is_ported())
}

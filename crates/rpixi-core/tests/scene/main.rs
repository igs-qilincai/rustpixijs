//! Tests of the scene graph through its public interface.
//!
//! Names in quotes above a test are those of ported cases of the PixiJS unit tests.

#![cfg(not(target_arch = "wasm32"))]

mod bounds;
mod changes;
mod children;
mod coordinates;
mod events;
mod fast_bounds;
mod frames;
mod hit_test;
mod labels;
mod layers;
mod masks;
mod points;
mod preload;
mod properties;
mod random;
mod random_graphics;
mod random_sprites;
mod random_transforms;
mod render_groups;
mod sorting;
mod sprites;
mod support;
mod views;

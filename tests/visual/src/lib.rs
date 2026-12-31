//! Visual regression harness: runs scenes on Metal, Chrome WebGPU and Chrome WebGL2, and compares
//! the pictures with reference images. See the README next to this crate.

pub mod compare;
pub mod double;
pub mod engine;
pub mod fault;
pub mod frame;
pub mod manifest;
pub mod parts;
pub mod pixelmatch;
mod platform;
pub mod rpixi;
pub mod runner;
pub mod scene;
#[cfg(target_arch = "wasm32")]
pub mod web;

#[cfg(not(target_arch = "wasm32"))]
pub mod judge;
#[cfg(not(target_arch = "wasm32"))]
pub mod output;
#[cfg(not(target_arch = "wasm32"))]
pub mod paths;
#[cfg(not(target_arch = "wasm32"))]
pub mod upstream;

#[path = "../scenes/mod.rs"]
pub mod scenes;

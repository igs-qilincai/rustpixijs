//! The scenes of the performance comparison, written with rpixi. The README says how they are measured, and each
//! directory in `scenes` has the same scene written with PixiJS.

mod random;
mod scene;
mod scenes;
mod textures;

#[cfg(not(target_arch = "wasm32"))]
mod demo;
#[cfg(not(target_arch = "wasm32"))]
mod desktop;
#[cfg(target_arch = "wasm32")]
mod web;

#[cfg(not(target_arch = "wasm32"))]
fn main() -> Result<(), scene::Error> {
    desktop::main()
}

#[cfg(target_arch = "wasm32")]
fn main() {
    web::init();
}

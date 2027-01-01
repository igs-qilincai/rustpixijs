//! Sprite spike used to check the desktop, WebGPU and WebGL2 backends.

mod bench;
mod run;
mod scene;

#[cfg(not(target_arch = "wasm32"))]
mod desktop;
#[cfg(target_arch = "wasm32")]
mod live;
#[cfg(target_arch = "wasm32")]
mod web;

#[cfg(not(target_arch = "wasm32"))]
fn main() -> Result<(), run::Error> {
    desktop::main()
}

#[cfg(target_arch = "wasm32")]
fn main() {
    web::init();
}

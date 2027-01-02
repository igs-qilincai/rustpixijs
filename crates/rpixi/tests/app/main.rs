//! Tests of `rpixi::app`, on the desktop with `cargo test` and in Chrome with
//! `node tests/visual/run.mjs test -p rpixi --test app`.

#[cfg(target_arch = "wasm32")]
wasm_bindgen_test::wasm_bindgen_test_configure!(run_in_browser);

mod accessibility;
mod animation;
mod application;
#[cfg(target_arch = "wasm32")]
mod canvas;
mod culling;
mod device;
#[cfg(target_arch = "wasm32")]
mod dom;
mod drawing;
mod events;
mod extract;
mod frames;
#[cfg(feature = "gif")]
mod gif;
#[cfg(feature = "gif")]
#[path = "../shared/gif_fixture.rs"]
mod gif_fixture;
mod prepare;
mod reuse;
mod support;
mod tasks;
#[cfg(feature = "text")]
mod texts;
mod ticker;
#[cfg(feature = "video")]
mod video;

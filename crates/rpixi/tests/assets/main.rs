//! Tests of `rpixi::assets`, on the desktop with `cargo test` and in Chrome with
//! `node tests/visual/run.mjs test -p rpixi --test assets`.

#[cfg(target_arch = "wasm32")]
wasm_bindgen_test::wasm_bindgen_test_configure!(run_in_browser);

#[cfg(feature = "basis")]
mod basis;
mod bundles;
mod cache;
mod compressed;
mod damaged;
mod facade;
mod files;
#[cfg(any(feature = "text", feature = "bitmap-text"))]
mod fonts;
#[cfg(feature = "gif")]
mod gif;
#[cfg(feature = "gif")]
#[path = "../shared/gif_fixture.rs"]
mod gif_fixture;
mod images;
mod loader;
mod path;
mod platform;
mod resolver;
mod shapes;
mod shared;
mod speed;
mod spritesheets;
mod support;
mod svg;
#[cfg(feature = "video")]
mod video;

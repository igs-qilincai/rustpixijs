//! A test that runs on the desktop with `cargo test` and in Chrome with
//! `node tests/visual/run.mjs test -p rpixi-visual --test both`.

#[cfg(target_arch = "wasm32")]
wasm_bindgen_test::wasm_bindgen_test_configure!(run_in_browser);

use rpixi_visual::frame::Frame;

#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn png_keeps_translucent_pixels() {
    let frame = Frame::filled(5, 3, [0; 4])
        .unwrap()
        .map(|x, y, _| [x as u8 * 50, y as u8 * 100, 255, x as u8 * 60]);
    assert_eq!(Frame::from_png(&frame.to_png().unwrap()).unwrap(), frame);
}

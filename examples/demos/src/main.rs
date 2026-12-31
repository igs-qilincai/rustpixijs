//! Draws demos for the comparison with PixiJS: on the desktop as a command, and as the web build that the page in `web`
//! drives. Both are parts of the binary, because the linker drops exports of a library that nothing in it uses.

#[cfg(not(target_arch = "wasm32"))]
mod desktop;
#[cfg(target_arch = "wasm32")]
mod web;

#[cfg(not(target_arch = "wasm32"))]
fn main() -> std::process::ExitCode {
    desktop::main()
}

#[cfg(target_arch = "wasm32")]
fn main() {
    console_error_panic_hook::set_once();
    _ = console_log::init_with_level(log::Level::Warn);
}

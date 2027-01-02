//! Draws on real GPUs and looks at the pixels: natively, and in Chrome with WebGPU and WebGL2.

#[cfg(target_arch = "wasm32")]
wasm_bindgen_test::wasm_bindgen_test_configure!(run_in_browser);

mod attachments;
mod batches;
mod blends;
mod broken;
#[cfg(target_arch = "wasm32")]
mod browser;
mod buffers;
mod caches;
mod calls;
mod clears;
mod compressed;
mod depth;
mod filters;
mod frames;
mod gc;
mod graphics;
mod groups;
mod harness;
mod html_text;
mod integer_textures;
#[cfg(target_os = "macos")]
mod layers;
mod loss;
mod masks;
mod mesh_views;
mod meshes;
mod nine_slice;
mod owners;
mod particles;
mod pass_state;
mod passes;
mod pipes;
mod random;
mod random_graphics;
mod random_masks;
mod scenes;
mod shader_views;
mod shaders;
mod targets;
mod text;
mod texture_views;
mod textures;
mod tiling;
#[cfg(not(target_arch = "wasm32"))]
mod timing;
mod uniform_lifetime;
#[cfg(target_arch = "wasm32")]
mod webgl;
mod world;

//! wgpu renderer of rpixi for desktop, WebGPU and WebGL2.
//!
//! [`WgpuRenderer`] implements the [`Renderer`](rpixi_core::interface::Renderer) of `rpixi-core`. Meshes, filters and
//! other special drawing are added through its [`Extensions`](registry::Extensions).

pub mod batch;
mod buffer;
mod extract;
pub mod filter;
pub mod gpu;
pub mod graphics;
mod hash;
pub mod mask;
mod mesh;
mod owner;
mod particles;
pub mod prepare;
pub mod registry;
mod render_group;
mod renderer;
pub mod shader;
pub mod stats;
mod target;
pub mod text;
pub mod texture;
mod tiling;
#[cfg(target_arch = "wasm32")]
mod web;

pub use extract::{EncodeError, encode_png, png_data_url};
pub use renderer::{GenerateTextureOptions, NewDevice, RendererOptions, Reopening, WgpuRenderer};
pub use wgpu;

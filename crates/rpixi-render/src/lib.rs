//! wgpu renderer of rpixi for desktop, WebGPU and WebGL2.

pub mod batch;
pub mod extract;
pub mod filter;
pub mod gpu;
pub mod graphics;
pub mod mask;
pub mod registry;
pub mod render_group;
pub mod shader;
pub mod stats;
pub mod text;
pub mod texture;

pub use wgpu;

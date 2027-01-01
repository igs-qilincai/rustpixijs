//! Application facade of rpixi: window and canvas integration, ticker, events and assets.

pub mod app;
pub mod assets;
pub mod events;

pub use rpixi_core::interface::{
    Attribute, Buffer, BufferUsage, Geometry, Shader, ShaderOverrides, ShaderResource,
    ShaderSource, State, StepMode, Topology, UniformGroup, UniformValue, VertexFormat,
};
pub use rpixi_core::objects::{Mesh, MeshBatchMode, mesh_geometry};
pub use rpixi_render::shader::{GLOBAL_UNIFORMS_WGSL, LOCAL_UNIFORMS_WGSL};

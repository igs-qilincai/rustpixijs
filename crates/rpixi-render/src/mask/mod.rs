//! Masks: what is only visible inside or outside of something else.
//!
//! - Masks that are rectangles parallel to the edges of the target become a scissor, which costs nothing ([`scissor`]).
//! - Other shapes are drawn into the stencil ([`stencil`]).
//! - Alpha masks multiply the content with a texture ([`alpha`]).
//!
//! Which of them is used when is up to the planner, see `render_group/masks.rs`.

pub(crate) mod alpha;
pub(crate) mod scissor;
pub(crate) mod stencil;

pub use stencil::StencilUse;

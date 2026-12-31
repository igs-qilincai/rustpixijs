//! Tools for testing one side of the interface without the other.
//!
//! [`RecordingRenderer`] stands in for the GPU when testing scenes and views. [`FrameBuilder`] stands in for the
//! scene when testing renderers.

mod builder;
mod recorder;

pub use builder::FrameBuilder;
pub use recorder::{DrawnElement, Recording, RecordingRenderer, Step, Upload};

//! Textures: pixels on the CPU side, and the parts of them that are shown.

mod attachments;
mod format;
mod frame;
mod library;
mod matrix;
mod region;

pub use attachments::{AttachmentSet, AttachmentSetId, ColorAttachment, DepthStencilAttachment};
pub use format::{
    AlphaMode, AstcBlock, BlockSize, CompareFunction, SamplerStyle, ScaleMode, TextureCompression,
    TextureFormat, TextureShape, WrapMode,
};
pub use frame::{Texture, TextureBorders, TextureFrame, TextureLayout};
#[cfg(target_arch = "wasm32")]
pub use library::ExternalImage;
pub use library::{
    TextureContent, TextureDescriptor, TextureError, TextureLibrary, TextureRegion, TextureSource,
};
pub use matrix::TextureMatrix;
pub use region::texel_range_regions;

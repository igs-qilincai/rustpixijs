//! The types that connect scene, graphics, text, assets and renderer.
//!
//! `docs/INTERFACES.md` gives an overview.

mod blend;
mod buffer;
#[cfg(test)]
mod contract;
mod effect;
mod error;
mod frame;
mod geometry;
mod group;
mod instruction;
mod interaction;
mod material;
mod node;
mod notify;
mod renderer;
mod resources;
mod revision;
mod shader;
mod style;
pub mod testing;
mod texture;
mod view;

pub use blend::BlendMode;
pub use buffer::{Buffer, BufferError, BufferUsage, ContentId, WeakBuffer};
pub use effect::{
    Effects, Filter, FilterAntialias, FilterProgram, FilterResolution, Mask, MaskChannel,
    MaskMethod,
};
pub use error::{ContractError, FrameError, FrameErrorKind, SceneError};
pub use frame::{Counters, FrameInput, FrameReport, OnRender, OnRenderContext, Preload};
pub use geometry::{Attribute, Geometry, State, StepMode, Topology};
pub use group::{CacheOptions, RenderGroup, RenderGroups};
pub use instruction::{
    Changes, Custom, ElementColor, ElementDesc, ElementKey, ElementRef, GeometryRef, Instruction,
    InstructionSet, InstructionWriter, NodeSlot, NodeState, Payload, PendingChanges, PipeId,
    Section, SectionIndex, SectionKind,
};
pub use interaction::{EventMode, HitArea};
pub use material::{BatchMaterial, BatchPlacement, MaterialId, VertexFormat, VertexLayout};
pub use node::{NodeId, NodeKind, RenderGroupId, TextureId};
pub use notify::{ChangeNotifier, ChangeQueue, Observers};
pub use renderer::{
    Backend, CaptureOptions, CapturedImage, LocalFuture, RenderError, RenderFrame, RenderOptions,
    RenderTarget, Renderer, RendererInfo,
};
pub use resources::{
    MaintainContext, ResourceError, ResourceKey, ResourceVersion, Resources, SharedResource,
    TrackedResources,
};
pub use revision::{Pending, Revision};
pub use shader::{
    Shader, ShaderOverrides, ShaderResource, ShaderSource, TextureAspect, TextureViewDescriptor,
    TextureViewDimension, UniformError, UniformGroup, UniformValue, WeakUniformGroup,
};
pub use style::{
    ColorStop, FillStyle, Gradient, GradientKind, GradientOptions, LineCap, LineJoin, Paint,
    Pattern, Repetition, StrokeStyle, TextureSpace,
};
#[cfg(target_arch = "wasm32")]
pub use texture::ExternalImage;
pub use texture::TextureMatrix;
pub use texture::{
    AlphaMode, AstcBlock, AttachmentSet, AttachmentSetId, BlockSize, ColorAttachment,
    CompareFunction, DepthStencilAttachment, SamplerStyle, ScaleMode, Texture, TextureBorders,
    TextureCompression, TextureContent, TextureDescriptor, TextureError, TextureFormat,
    TextureFrame, TextureLayout, TextureLibrary, TextureRegion, TextureShape, TextureSource,
    WrapMode, texel_range_regions,
};
pub(crate) use view::{ChildEmitter, ViewInputs, ViewServices};
pub use view::{
    EmitContext, Placement, PrepareContext, RemoveContext, Structure, UpdateContext,
    ValidateContext, View, ViewContext,
};

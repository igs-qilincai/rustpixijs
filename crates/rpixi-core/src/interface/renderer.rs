use std::future::Future;
use std::pin::Pin;
use std::time::Duration;

use super::{
    AttachmentSetId, Counters, RenderGroupId, RenderGroups, Texture, TextureCompression, TextureId,
    TextureLibrary,
};
use crate::math::Matrix;
use crate::shapes::Rectangle;

/// The graphics API that a renderer ended up with.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Backend {
    Metal,
    Vulkan,
    Dx12,
    Gl,
    WebGpu,
    WebGl2,
    /// Draws nothing, for tests.
    None,
}

/// What a renderer actually runs on. Changes with the device, which can be another one after a loss.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct RendererInfo {
    pub backend: Backend,
    /// Name of the GPU and its driver, as far as known.
    pub adapter: String,
    /// Backends that were tried before, each with the reason why it failed.
    pub skipped: Vec<String>,
    /// Longest side of a texture in pixels.
    pub max_texture_size: u32,
    /// The compressed textures that the device can show. Others are not drawn.
    pub texture_compressions: Vec<TextureCompression>,
}

impl RendererInfo {
    /// Nothing but what every renderer has to tell. No textures are compressed.
    pub const fn new(backend: Backend, adapter: String, max_texture_size: u32) -> Self {
        Self {
            backend,
            adapter,
            skipped: Vec::new(),
            max_texture_size,
            texture_compressions: Vec::new(),
        }
    }
}

/// What a renderer draws: the state of a scene after [`Scene::update`](crate::scene::Scene::update).
///
/// Any number of renderers can draw the same frame. None of them changes the instructions.
pub struct RenderFrame<'a> {
    pub root: RenderGroupId,
    pub groups: &'a RenderGroups,
    /// Mutable so that renderers can add targets, such as the textures of filters.
    pub textures: &'a mut TextureLibrary,
    /// Pixels per logical unit of the target.
    pub resolution: f32,
    /// Work of the views, for the statistics.
    pub counters: Counters,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[non_exhaustive]
pub enum RenderTarget {
    /// The window or canvas.
    #[default]
    Screen,
    /// A texture from [`TextureLibrary::create_target`].
    Texture {
        id: TextureId,
        mip_level: u32,
        /// An array layer, a cube face or a volume slice. At level `n` the depth of a volume
        /// is the original depth shifted right by `n`, with a minimum of one.
        layer: u32,
        /// The part to draw into, in logical units of the first mipmap level. `None` for all of it.
        ///
        /// The scene begins in its top left corner, and what does not fit into it is cut off. It is rounded to pixels
        /// and limited to the texture, but always has at least one pixel. Clearing concerns the whole texture as in
        /// PixiJS.
        frame: Option<Rectangle>,
    },
    /// A set of textures drawn into together. Each target is checked when drawing.
    Attachments {
        id: AttachmentSetId,
        /// The same mipmap level for all color attachments.
        mip_level: u32,
        /// The same array layer, cube face or volume slice for all colors.
        layer: u32,
        /// The same coordinates and clipping as [`Self::Texture`].
        frame: Option<Rectangle>,
        /// Flip the projection vertically and reverse the front face for this draw.
        flip_y: bool,
        /// Whether to clear depth. By default follows [`RenderOptions::clear`].
        clear_depth: Option<bool>,
        /// Whether to clear stencil. By default follows [`RenderOptions::clear`].
        clear_stencil: Option<bool>,
    },
}

impl RenderTarget {
    /// The full size of the first mipmap level of an attachment set.
    pub const fn attachments(id: AttachmentSetId) -> Self {
        Self::Attachments {
            id,
            mip_level: 0,
            layer: 0,
            frame: None,
            flip_y: false,
            clear_depth: None,
            clear_stencil: None,
        }
    }

    /// All of the first mipmap level.
    pub const fn texture(id: TextureId) -> Self {
        Self::Texture {
            id,
            mip_level: 0,
            layer: 0,
            frame: None,
        }
    }
}

/// Draws into the present frame of the texture.
impl From<&Texture> for RenderTarget {
    fn from(texture: &Texture) -> Self {
        Self::Texture {
            id: texture.source(),
            mip_level: 0,
            layer: 0,
            frame: texture.frame().frame,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RenderOptions {
    pub target: RenderTarget,
    /// Straight red, green, blue and alpha. `None` draws on top of what is there. That is transparent in a target
    /// that nothing was drawn into yet, also after it got another size.
    pub clear: Option<[f32; 4]>,
    /// Replaces the transform of the root, for drawing only a part of the scene. `None` keeps it. Views still
    /// see the one of the root in their world transform.
    pub transform: Option<Matrix>,
}

impl Default for RenderOptions {
    fn default() -> Self {
        Self {
            target: RenderTarget::Screen,
            clear: Some([0.0; 4]),
            transform: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CaptureOptions {
    /// In pixels.
    pub width: u32,
    /// In pixels.
    pub height: u32,
    /// Straight red, green, blue and alpha.
    pub clear: [f32; 4],
    /// See [`RenderOptions::transform`].
    pub transform: Option<Matrix>,
    pub antialias: bool,
    /// How long to wait for the GPU.
    pub timeout: Duration,
}

/// 8-bit RGBA with straight alpha, rows from top to bottom without gaps. Colors are divided by alpha, rounded and
/// limited to 255. Fully transparent pixels are 0.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CapturedImage {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum RenderError {
    /// Everything on the GPU is gone. A new renderer can draw the same scene, because the texture library and
    /// the instructions are still there.
    #[error("the GPU device was lost: {0}")]
    Lost(String),
    #[error("the renderer was destroyed")]
    Destroyed,
    #[error("the renderer has no window or canvas")]
    NoScreen,
    /// Only for results that need a picture, which a node has as long as it exists, even while it is hidden. A target
    /// simply stays as it is.
    #[error("there is nothing to draw because the node was deleted")]
    Hidden,
    #[error("{0:?} is no texture that can be drawn into")]
    Target(TextureId),
    #[error("invalid render attachment: {0}")]
    Attachment(String),
    #[error("an image of {width}x{height} pixels is not possible")]
    Size { width: u32, height: u32 },
    #[error("the GPU did not answer within {0:?}")]
    Timeout(Duration),
    #[error("the GPU reported: {0}")]
    Gpu(String),
}

/// A future that stays on its thread, because browsers have no other.
pub type LocalFuture<'a, T> = Pin<Box<dyn Future<Output = T> + 'a>>;

/// Draws scenes.
///
/// One displayed frame can take any number of calls of [`Renderer::render`] and [`Renderer::capture`], with other
/// roots and targets each time, also from event handlers. They take effect in the order of the calls.
///
/// The frames can belong to different scenes. What a renderer keeps for the groups and textures of one does not suffer
/// from drawing another, although their ids can be the same: [`RenderGroups::id`] and [`TextureLibrary::id`] differ.
pub trait Renderer {
    fn info(&self) -> &RendererInfo;

    /// Why the device was lost, if it was. From then on the other methods fail.
    fn lost(&self) -> Option<String>;

    fn render(
        &mut self,
        frame: &mut RenderFrame<'_>,
        options: &RenderOptions,
    ) -> Result<(), RenderError>;

    /// Uploads the textures and buffers that a frame needs without drawing it. Nothing else about the frame is
    /// kept, because its groups can be temporary.
    fn upload(&mut self, frame: &mut RenderFrame<'_>) -> Result<(), RenderError>;

    /// Draws into an image instead of a target.
    ///
    /// Everything is sent to the GPU before this returns, so the image shows the frame as it is now. The future only
    /// waits for the pixels. It borrows nothing: until it is ready, the scene can change and the renderer can go on
    /// drawing. If the device is lost or the renderer is destroyed in the meantime, it ends with an error.
    fn capture(
        &mut self,
        frame: &mut RenderFrame<'_>,
        options: &CaptureOptions,
    ) -> LocalFuture<'static, Result<CapturedImage, RenderError>>;

    /// Frees everything on the GPU. Calling it again does nothing, the other methods fail afterwards, and so do
    /// captures that are not ready yet.
    fn destroy(&mut self);
}

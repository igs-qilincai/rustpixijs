// Ported from PixiJS v8.24.0 src/prepare/PrepareUpload.ts (MIT, see THIRD_PARTY_NOTICES.md).

//! Uploads before the first draw. The application's prepare queue calls
//! [`PrepareItem::upload`] for a few items at a time.

use std::rc::Rc;

use rpixi_core::graphics::{Graphics, WeakGraphicsContext};
use rpixi_core::interface::{FrameError, NodeId, RenderError, Renderer, SceneError, TextureId};
use rpixi_core::scene::{Scene, Sprite};

/// One unit of work. A drawing or a view may use more than one texture.
#[derive(Debug, Clone)]
pub enum PrepareItem {
    /// An entire source, shared by all frames in an atlas.
    Texture(TextureId),
    /// The context shared by any number of graphics.
    Graphics(WeakGraphicsContext),
    /// A text object or another view with its own work to do.
    View(NodeId),
}

/// Why a queue stopped before uploading all its items.
#[derive(Debug, Clone, thiserror::Error)]
#[non_exhaustive]
pub enum PrepareError {
    #[error(transparent)]
    Scene(#[from] SceneError),
    #[error(transparent)]
    View(Rc<FrameError>),
    #[error(transparent)]
    Render(#[from] RenderError),
    #[error("the GPU could not allocate texture {0:?}")]
    Texture(TextureId),
    #[error("the pending uploads were cancelled")]
    Cancelled,
}

impl PrepareItem {
    /// Does nothing if the item is gone. The resolution should be that of
    /// the first draw, so that text can reuse the same glyphs there.
    pub fn upload(
        &self,
        renderer: &mut dyn Renderer,
        scene: &mut Scene,
        resolution: f32,
    ) -> Result<(), PrepareError> {
        // A detached sprite or drawing can use the regular view and pipe
        // code even before the application has any nodes showing it.
        let node = match self {
            Self::Texture(id) if scene.textures.contains(*id) => scene.create(Sprite::new(*id)),
            Self::Graphics(context) => {
                let Some(context) = context.upgrade() else {
                    return Ok(());
                };
                scene.create(Graphics::from_context(context))
            }
            Self::View(id) if scene.contains(*id) => *id,
            _ => return Ok(()),
        };
        let preload = scene.preload_view(node, resolution);
        if !matches!(self, Self::View(_)) {
            scene.destroy(node)?;
        }
        let mut preload = preload?;
        if let Some(error) = preload.report.errors.drain(..).next() {
            return Err(PrepareError::View(Rc::new(error)));
        }
        renderer.upload(&mut preload.frame(&mut scene.textures))?;
        Ok(())
    }
}

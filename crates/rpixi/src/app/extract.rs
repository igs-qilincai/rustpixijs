//! Ported from PixiJS v8.24.0 src/rendering/renderers/shared/extract/ExtractSystem.ts (MIT, see THIRD_PARTY_NOTICES.md).

use std::time::Duration;

use rpixi_core::interface::{
    CapturedImage, LocalFuture, NodeId, RenderError, Texture, TextureId, TextureRegion,
};
use rpixi_core::shapes::Rectangle;
use rpixi_render::GenerateTextureOptions;

use super::Context;

/// What [`Context::extract`] takes a picture of.
#[derive(Clone, Debug)]
pub enum ExtractTarget {
    /// With everything below it. It does not have to be part of the stage.
    Node(NodeId),
    /// The part that it shows.
    Texture(Texture),
}

impl From<NodeId> for ExtractTarget {
    fn from(node: NodeId) -> Self {
        Self::Node(node)
    }
}

impl From<Texture> for ExtractTarget {
    fn from(texture: Texture) -> Self {
        Self::Texture(texture)
    }
}

/// How to take a picture. Only the timeout matters for textures.
#[derive(Clone, Debug, PartialEq)]
pub struct ExtractOptions {
    /// What to show, in the coordinates of the node. `None` takes its local bounds.
    pub region: Option<Rectangle>,
    /// Pixels per logical unit. `None` takes that of the screen.
    pub resolution: Option<f32>,
    /// `None` takes the setting of the renderer.
    pub antialias: Option<bool>,
    /// What is behind the node: straight red, green, blue and alpha.
    pub clear: [f32; 4],
    /// How long to wait for the GPU.
    pub timeout: Duration,
}

impl Default for ExtractOptions {
    fn default() -> Self {
        Self {
            region: None,
            resolution: None,
            antialias: None,
            clear: [0.0; 4],
            timeout: Duration::from_secs(10),
        }
    }
}

impl Context<'_> {
    /// Takes a picture of a node or texture as it is now, like `extract.pixels` of PixiJS. The future only waits for
    /// the pixels, so [`Context::spawn`] can take it.
    ///
    /// The picture of a hidden node is transparent. A node that does not exist is an error.
    pub fn extract(
        &mut self,
        target: impl Into<ExtractTarget>,
        options: &ExtractOptions,
    ) -> LocalFuture<'static, Result<CapturedImage, RenderError>> {
        let (id, region, is_generated) = match target.into() {
            ExtractTarget::Node(node) => match self.extract_texture(node, options) {
                Ok(id) => (id, None, true),
                Err(error) => return Box::pin(std::future::ready(Err(error))),
            },
            ExtractTarget::Texture(texture) => {
                let id = texture.source();
                (id, self.region_of(&texture), false)
            }
        };
        let textures = &mut self.scene.textures;
        let image = self
            .app
            .renderer
            .read_texture(textures, id, region, options.timeout);
        if is_generated {
            textures.destroy(id);
        }
        image
    }

    /// Draws a node into a new texture, like `extract.texture` of PixiJS. Unlike with [`Context::generate_texture`], its
    /// bounds can decide about the size.
    pub fn extract_texture(
        &mut self,
        node: NodeId,
        options: &ExtractOptions,
    ) -> Result<TextureId, RenderError> {
        let region = match options.region {
            Some(region) => region,
            None => {
                let bounds = self.scene.local_bounds(node);
                bounds.map_err(|_| RenderError::Hidden)?.rectangle()
            }
        };
        let options = GenerateTextureOptions {
            resolution: options.resolution,
            antialias: options.antialias,
            clear: options.clear,
            ..GenerateTextureOptions::new(region)
        };
        self.generate_texture(node, &options)
    }

    /// The pixels that a texture shows, at least one. `None` for the whole source.
    fn region_of(&self, texture: &Texture) -> Option<TextureRegion> {
        let source = self.scene.textures.get(texture.source())?;
        let resolution = source.descriptor().resolution;
        let pixels = |length: f32| (length * resolution).round() as u32;
        let frame = texture.frame().frame?;
        Some(TextureRegion {
            x: pixels(frame.x),
            y: pixels(frame.y),
            width: pixels(frame.width).max(1),
            height: pixels(frame.height).max(1),
            ..TextureRegion::default()
        })
    }
}

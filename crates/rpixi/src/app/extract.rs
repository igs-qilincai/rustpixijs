//! Ported from PixiJS v8.24.0 src/rendering/renderers/shared/extract/ExtractSystem.ts (MIT, see THIRD_PARTY_NOTICES.md).

use std::time::Duration;

use rpixi_core::interface::{
    CapturedImage, LocalFuture, NodeId, RenderError, Texture, TextureId, TextureRegion,
};
use rpixi_core::shapes::Rectangle;
use rpixi_render::{EncodeError, GenerateTextureOptions, png_data_url};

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

/// The image returned by [`Context::extract_image`]. A PNG file on the desktop.
#[cfg(not(target_arch = "wasm32"))]
pub type ExtractedImage = Vec<u8>;
/// The decoded image returned by [`Context::extract_image`].
#[cfg(target_arch = "wasm32")]
pub type ExtractedImage = web_sys::HtmlImageElement;

/// The drawing surface returned by [`Context::extract_canvas`]. Straight RGBA on the desktop.
#[cfg(not(target_arch = "wasm32"))]
pub type ExtractedCanvas = CapturedImage;
/// The detached canvas returned by [`Context::extract_canvas`].
#[cfg(target_arch = "wasm32")]
pub type ExtractedCanvas = web_sys::HtmlCanvasElement;

/// A problem capturing pixels, converting them or saving the picture.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum ExtractError {
    #[error(transparent)]
    Render(#[from] RenderError),
    #[error(transparent)]
    Encode(#[from] EncodeError),
    #[cfg(not(target_arch = "wasm32"))]
    #[error(transparent)]
    Save(#[from] std::io::Error),
    #[cfg(target_arch = "wasm32")]
    #[error("the browser could not prepare the picture: {0}")]
    Browser(String),
}

impl Context<'_> {
    /// Takes the picture now, like [`Context::extract`], and returns a PNG data URL.
    pub fn extract_base64(
        &mut self,
        target: impl Into<ExtractTarget>,
        options: &ExtractOptions,
    ) -> LocalFuture<'static, Result<String, ExtractError>> {
        let capture = self.extract(target, options);
        Box::pin(async move { Ok(png_data_url(&capture.await?)?) })
    }

    /// Takes a picture as a PNG file on the desktop or a decoded image element on the web.
    pub fn extract_image(
        &mut self,
        target: impl Into<ExtractTarget>,
        options: &ExtractOptions,
    ) -> LocalFuture<'static, Result<ExtractedImage, ExtractError>> {
        let capture = self.extract(target, options);
        Box::pin(async move {
            let pixels = capture.await?;
            #[cfg(not(target_arch = "wasm32"))]
            return Ok(rpixi_render::encode_png(&pixels)?);
            #[cfg(target_arch = "wasm32")]
            browser::image(&pixels).await
        })
    }

    /// Takes a picture as a new, independent canvas. On the desktop the pixels can be edited directly.
    pub fn extract_canvas(
        &mut self,
        target: impl Into<ExtractTarget>,
        options: &ExtractOptions,
    ) -> LocalFuture<'static, Result<ExtractedCanvas, ExtractError>> {
        let capture = self.extract(target, options);
        Box::pin(async move {
            let pixels = capture.await?;
            #[cfg(not(target_arch = "wasm32"))]
            return Ok(pixels);
            #[cfg(target_arch = "wasm32")]
            browser::canvas(&pixels)
        })
    }

    /// Writes a new PNG file on the desktop or asks the browser to download it.
    ///
    /// The default name is `image.png`. An existing file on the desktop is an error. Browsers choose
    /// where to put the file and may block a download, for instance without a user gesture.
    pub fn extract_download(
        &mut self,
        target: impl Into<ExtractTarget>,
        options: &ExtractOptions,
        filename: Option<&str>,
    ) -> LocalFuture<'static, Result<(), ExtractError>> {
        let capture = self.extract(target, options);
        let name = filename.unwrap_or("image.png").to_owned();
        Box::pin(async move {
            let pixels = capture.await?;
            #[cfg(not(target_arch = "wasm32"))]
            {
                use std::io::Write;
                let png = rpixi_render::encode_png(&pixels)?;
                let mut file = std::fs::File::create_new(name)?;
                file.write_all(&png)?;
                Ok(())
            }
            #[cfg(target_arch = "wasm32")]
            browser::download(&pixels, &name)
        })
    }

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

#[cfg(target_arch = "wasm32")]
mod browser {
    use wasm_bindgen::{Clamped, JsCast, JsValue};
    use wasm_bindgen_futures::JsFuture;
    use web_sys::{CanvasRenderingContext2d, Document, HtmlAnchorElement, ImageData};

    use super::*;

    impl From<JsValue> for ExtractError {
        fn from(value: JsValue) -> Self {
            Self::Browser(format!("{value:?}"))
        }
    }

    fn document() -> Result<Document, ExtractError> {
        web_sys::window()
            .and_then(|window| window.document())
            .ok_or_else(|| ExtractError::Browser("no document".to_owned()))
    }

    pub(super) async fn image(pixels: &CapturedImage) -> Result<ExtractedImage, ExtractError> {
        let image = ExtractedImage::new()?;
        image.set_src(&png_data_url(pixels)?);
        JsFuture::from(image.decode()).await?;
        Ok(image)
    }

    pub(super) fn canvas(pixels: &CapturedImage) -> Result<ExtractedCanvas, ExtractError> {
        let canvas: ExtractedCanvas = document()?.create_element("canvas")?.unchecked_into();
        canvas.set_width(pixels.width);
        canvas.set_height(pixels.height);
        let context: CanvasRenderingContext2d = canvas
            .get_context("2d")?
            .ok_or_else(|| ExtractError::Browser("no 2D context".to_owned()))?
            .unchecked_into();
        let data = ImageData::new_with_u8_clamped_array_and_sh(
            Clamped(&pixels.pixels),
            pixels.width,
            pixels.height,
        )?;
        context.put_image_data(&data, 0.0, 0.0)?;
        Ok(canvas)
    }

    pub(super) fn download(pixels: &CapturedImage, name: &str) -> Result<(), ExtractError> {
        let document = document()?;
        let body = document
            .body()
            .ok_or_else(|| ExtractError::Browser("no document body".to_owned()))?;
        let link: HtmlAnchorElement = document.create_element("a")?.unchecked_into();
        link.set_download(name);
        link.set_href(&png_data_url(pixels)?);
        body.append_child(&link)?;
        link.click();
        link.remove();
        Ok(())
    }
}

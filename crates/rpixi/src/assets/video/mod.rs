// VideoSource corresponds to PixiJS v8.24.0 src/rendering/renderers/shared/texture/sources/VideoSource.ts
// (MIT, see THIRD_PARTY_NOTICES.md).

#[cfg(target_arch = "wasm32")]
mod wait;
#[cfg(target_arch = "wasm32")]
mod web;
#[cfg(target_arch = "wasm32")]
pub(super) use web::LoadVideo;

use std::cell::Cell;

use rpixi_core::interface::{ContentId, Texture, TextureDescriptor, TextureLibrary};

#[cfg(target_arch = "wasm32")]
use rpixi_core::interface::Payload;

use super::{AssetError, AssetLimits, FormatDetection, LocalFuture, Platform};

/// A sequence of video frames sharing one texture. On the desktop the caller
/// supplies decoded RGBA frames. A decoder is not required by the engine.
pub struct VideoSource {
    library: ContentId,
    texture: Texture,
    resolution: f32,
    dimensions: Cell<(u32, u32)>,
    limits: AssetLimits,
    destroyed: Cell<bool>,
    #[cfg(target_arch = "wasm32")]
    media: Option<std::rc::Rc<web::Media>>,
    #[cfg(target_arch = "wasm32")]
    external: Option<Payload>,
}

impl VideoSource {
    /// Creates the texture with a first frame of tightly packed straight-alpha RGBA8.
    pub fn from_rgba(
        textures: &mut TextureLibrary,
        width: u32,
        height: u32,
        pixels: Vec<u8>,
    ) -> Result<Self, AssetError> {
        Self::create(
            textures,
            TextureDescriptor::new(width, height),
            pixels,
            AssetLimits::default(),
        )
    }

    fn create(
        textures: &mut TextureLibrary,
        descriptor: TextureDescriptor,
        pixels: Vec<u8>,
        limits: AssetLimits,
    ) -> Result<Self, AssetError> {
        let (width, height) = (descriptor.width, descriptor.height);
        limits.check_image(width, height)?;
        let resolution = descriptor.resolution;
        let texture = textures.create(descriptor, pixels)?.into();
        Ok(Self::new(
            textures,
            texture,
            resolution,
            (width, height),
            limits,
        ))
    }

    fn new(
        textures: &TextureLibrary,
        texture: Texture,
        resolution: f32,
        dimensions: (u32, u32),
        limits: AssetLimits,
    ) -> Self {
        Self {
            library: textures.id(),
            texture,
            resolution,
            dimensions: Cell::new(dimensions),
            limits,
            destroyed: Cell::new(false),
            #[cfg(target_arch = "wasm32")]
            media: None,
            #[cfg(target_arch = "wasm32")]
            external: None,
        }
    }

    /// All sprites using this texture see subsequent frames.
    pub fn texture(&self) -> Texture {
        self.texture.clone()
    }

    /// Width of the last frame in logical pixels.
    pub fn width(&self) -> f32 {
        self.dimensions.get().0 as f32 / self.resolution
    }

    /// Height of the last frame in logical pixels.
    pub fn height(&self) -> f32 {
        self.dimensions.get().1 as f32 / self.resolution
    }

    pub fn is_valid(&self) -> bool {
        self.dimensions.get().0 != 0
    }

    fn check_library(&self, textures: &TextureLibrary) -> Result<(), AssetError> {
        if self.destroyed.get() || textures.id() != self.library {
            return Err(AssetError::invalid(
                "video",
                "no source in this texture library",
            ));
        }
        Ok(())
    }

    /// Replaces the current frame on the same texture, even when playback changes size.
    /// A bad frame leaves the previous image intact.
    pub fn upload(
        &self,
        textures: &mut TextureLibrary,
        width: u32,
        height: u32,
        pixels: Vec<u8>,
    ) -> Result<(), AssetError> {
        self.check_library(textures)?;
        self.limits.check_image(width, height)?;
        textures.replace(self.texture.source(), width, height, pixels)?;
        self.dimensions.set((width, height));
        Ok(())
    }

    /// Releases the shared texture. Use the same library that created it.
    pub fn destroy(&self, textures: &mut TextureLibrary) {
        if self.library == textures.id() && !self.destroyed.replace(true) {
            #[cfg(target_arch = "wasm32")]
            if let Some(media) = &self.media {
                media.close();
            }
            self.dimensions.set((0, 0));
            textures.destroy(self.texture.source());
        }
    }
}

// Formats are ordered like src/assets/detections/parsers/detect{Mp4,Webm,Ogv}.ts.
pub(super) struct DetectVideo(&'static str, &'static [&'static str]);

pub(super) const FORMATS: [DetectVideo; 3] = [
    DetectVideo("video/mp4", &["mp4", "m4v"]),
    DetectVideo("video/webm", &["webm"]),
    DetectVideo("video/ogg", &["ogv"]),
];

impl FormatDetection for DetectVideo {
    fn test(&self, platform: &dyn Platform) -> LocalFuture<bool> {
        Box::pin(std::future::ready(platform.supports_video(self.0)))
    }

    fn add(&self, mut formats: Vec<String>) -> Vec<String> {
        formats.extend(self.1.iter().map(|extension| (*extension).to_owned()));
        formats
    }

    fn remove(&self, mut formats: Vec<String>) -> Vec<String> {
        formats.retain(|format| !self.1.contains(&format.as_str()));
        formats
    }
}

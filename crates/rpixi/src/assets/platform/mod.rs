//! Everything that differs between desktop and web.

use std::sync::Arc;
use std::time::Duration;

use super::image::ImageData;
use super::{AssetError, ImageFormat, LocalFuture, SvgOptions, woff};

#[cfg(not(target_arch = "wasm32"))]
mod native;
#[cfg(not(target_arch = "wasm32"))]
mod pool;
#[cfg(target_arch = "wasm32")]
mod web;

#[cfg(not(target_arch = "wasm32"))]
pub use native::NativePlatform;
#[cfg(target_arch = "wasm32")]
pub use web::WebPlatform;

/// The content of a file. Clones share it.
#[derive(Clone, Debug)]
pub struct Bytes(Storage);

#[derive(Clone, Debug)]
enum Storage {
    Shared(Arc<Vec<u8>>),
    /// Compiled into the application.
    Static(&'static [u8]),
}

impl Bytes {
    /// Copies only if someone else uses the bytes, too.
    pub fn into_vec(self) -> Vec<u8> {
        match self.0 {
            Storage::Shared(bytes) => Arc::unwrap_or_clone(bytes),
            Storage::Static(bytes) => bytes.to_vec(),
        }
    }
}

impl std::ops::Deref for Bytes {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        match &self.0 {
            Storage::Shared(bytes) => bytes,
            Storage::Static(bytes) => bytes,
        }
    }
}

impl From<Vec<u8>> for Bytes {
    fn from(bytes: Vec<u8>) -> Self {
        Self(Storage::Shared(Arc::new(bytes)))
    }
}

impl From<&'static [u8]> for Bytes {
    fn from(bytes: &'static [u8]) -> Self {
        Self(Storage::Static(bytes))
    }
}

impl<const N: usize> From<&'static [u8; N]> for Bytes {
    fn from(bytes: &'static [u8; N]) -> Self {
        Self(Storage::Static(bytes))
    }
}

/// Bounds for files that nobody has checked. Larger ones are refused before memory is allocated.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AssetLimits {
    /// Size of a file.
    pub file_bytes: u64,
    /// Width and height of an image.
    pub image_side: u32,
    /// Width times height of an image. A pixel takes 4 bytes.
    pub image_pixels: u64,
}

impl Default for AssetLimits {
    /// Files of 256 MiB, and images of 16384 pixels on each side that take 256 MiB.
    fn default() -> Self {
        Self {
            file_bytes: 256 << 20,
            image_side: 16_384,
            image_pixels: 64 << 20,
        }
    }
}

impl AssetLimits {
    pub(super) fn check_file(&self, bytes: u64) -> Result<(), AssetError> {
        if bytes <= self.file_bytes {
            return Ok(());
        }
        Err(AssetError::TooLarge {
            what: "the file".to_owned(),
            limit: self.file_bytes,
        })
    }

    pub(super) fn check_image(&self, width: u32, height: u32) -> Result<(), AssetError> {
        let what = || format!("the image with {width}x{height} pixels");
        if width.max(height) > self.image_side {
            return Err(AssetError::TooLarge {
                what: what(),
                limit: self.image_side.into(),
            });
        }
        if u64::from(width) * u64::from(height) > self.image_pixels {
            return Err(AssetError::TooLarge {
                what: what(),
                limit: self.image_pixels,
            });
        }
        if width == 0 || height == 0 {
            return Err(AssetError::invalid("image", "it has no pixels"));
        }
        Ok(())
    }
}

/// How to decode an image.
#[derive(Clone, Copy, Debug, Default)]
pub struct DecodeOptions {
    /// Whether the colors in the file are multiplied by alpha already. They are returned as they are in
    /// the file either way, but a browser needs to know in order not to lose any.
    pub is_premultiplied: bool,
    pub limits: AssetLimits,
}

/// Access to files, decoders and timers.
///
/// The futures run on the thread of the application, which draws frames in the meantime. They should
/// leave long work to other threads.
pub trait Platform {
    /// Reads a file. Its URL is absolute, see [`Platform::base_url`].
    fn fetch(&self, url: &str, limits: AssetLimits) -> LocalFuture<Result<Bytes, AssetError>>;

    /// Decodes an image to sRGB with straight alpha.
    fn decode_image(
        &self,
        bytes: Bytes,
        options: DecodeOptions,
    ) -> LocalFuture<Result<ImageData, AssetError>>;

    /// Draws an SVG file like a browser, with `viewBox` and the transforms of groups. Returns sRGB with
    /// straight alpha, rounded to the nearest so that multiplying by alpha gives the drawn colors again.
    fn draw_svg(
        &self,
        source: String,
        options: SvgOptions,
    ) -> LocalFuture<Result<ImageData, AssetError>> {
        let _ = (source, options);
        let message = "this platform cannot draw SVG files";
        Box::pin(std::future::ready(Err(AssetError::Unsupported(
            message.to_owned(),
        ))))
    }

    /// Returns the TTF or OTF file inside of a WOFF or WOFF2 file.
    fn decompress_font(&self, bytes: Bytes) -> LocalFuture<Result<Bytes, AssetError>> {
        let font = woff::decompress(&bytes).map(Bytes::from);
        Box::pin(std::future::ready(font))
    }

    /// Whether images of a format can be decoded.
    fn supports(&self, format: ImageFormat) -> LocalFuture<bool>;

    /// Whether the platform has a video decoder for this MIME type.
    #[cfg(feature = "video")]
    fn supports_video(&self, _mime: &str) -> bool {
        false
    }

    fn sleep(&self, duration: Duration) -> LocalFuture<()>;

    /// What relative URLs refer to if there is no base path.
    fn base_url(&self) -> String;
}

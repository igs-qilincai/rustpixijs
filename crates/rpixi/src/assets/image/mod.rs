//! Reading and decoding images.
//!
//! On the web the browser decodes them, which costs no download size and gives the colors of PixiJS by
//! definition. On the desktop Rust decoders do, with the color rules measured in Chrome 159: ICC profiles, `cICP`
//! and `gAMA` are converted to sRGB, and the EXIF orientation is applied to JPEG and PNG, but not to WebP.

#[cfg(all(
    any(feature = "png", feature = "jpeg", feature = "webp"),
    not(target_arch = "wasm32")
))]
mod color;
mod header;
#[cfg(all(feature = "jpeg", not(target_arch = "wasm32")))]
mod jpeg;
#[cfg(all(any(feature = "png", feature = "jpeg"), not(target_arch = "wasm32")))]
mod orientation;
#[cfg(all(feature = "png", not(target_arch = "wasm32")))]
mod png;
#[cfg(all(feature = "webp", not(target_arch = "wasm32")))]
mod webp;

use super::{AssetError, AssetLimits};
#[cfg(all(feature = "svg", not(target_arch = "wasm32")))]
pub(super) use header::gif_size;

/// Formats that can be recognized by their content.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ImageFormat {
    Png,
    Jpeg,
    Webp,
    /// Only decoded on the web.
    Avif,
}

impl ImageFormat {
    /// Finds the format from the first bytes of a file, whatever its name says.
    pub fn detect(bytes: &[u8]) -> Option<Self> {
        if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            Some(Self::Png)
        } else if bytes.starts_with(b"\xff\xd8\xff") {
            Some(Self::Jpeg)
        } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
            Some(Self::Webp)
        } else if is_avif(bytes) {
            Some(Self::Avif)
        } else {
            None
        }
    }

    #[cfg(target_arch = "wasm32")]
    pub(super) const fn mime(self) -> &'static str {
        match self {
            Self::Png => "image/png",
            Self::Jpeg => "image/jpeg",
            Self::Webp => "image/webp",
            Self::Avif => "image/avif",
        }
    }
}

/// Whether one of the brands of a file stands for AVIF. Encoders may name a more general one first.
fn is_avif(bytes: &[u8]) -> bool {
    let size = bytes
        .first_chunk()
        .map_or(0, |size| u32::from_be_bytes(*size) as usize);
    let content = match bytes.get(4..size.min(bytes.len())) {
        Some([b'f', b't', b'y', b'p', content @ ..]) => content.as_chunks::<4>().0,
        _ => return false,
    };
    // The second one is a version number.
    let mut brands = content.iter().take(1).chain(content.iter().skip(2));
    brands.any(|brand| matches!(brand, b"avif" | b"avis"))
}

/// A decoded image: 8-bit RGBA in sRGB, with straight alpha.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ImageData {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

/// Finds the format and refuses images that are too large, without decoding anything.
pub(super) fn inspect(bytes: &[u8], limits: AssetLimits) -> Result<ImageFormat, AssetError> {
    let format = ImageFormat::detect(bytes)
        .ok_or_else(|| AssetError::invalid("image", "the format is unknown"))?;
    let (width, height) = header::size(bytes, format)
        .ok_or_else(|| AssetError::invalid("image", "the header is damaged"))?;
    limits.check_image(width, height)?;
    Ok(format)
}

/// Whether this build has a decoder for the format.
#[cfg(not(target_arch = "wasm32"))]
pub(super) const fn can_decode(format: ImageFormat) -> bool {
    match format {
        ImageFormat::Png => cfg!(feature = "png"),
        ImageFormat::Jpeg => cfg!(feature = "jpeg"),
        ImageFormat::Webp => cfg!(feature = "webp"),
        ImageFormat::Avif => false,
    }
}

/// Decodes the first picture of a file.
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn decode(bytes: &[u8], limits: AssetLimits) -> Result<ImageData, AssetError> {
    match inspect(bytes, limits)? {
        #[cfg(feature = "png")]
        ImageFormat::Png => png::decode(bytes, limits),
        #[cfg(feature = "jpeg")]
        ImageFormat::Jpeg => jpeg::decode(bytes, limits),
        #[cfg(feature = "webp")]
        ImageFormat::Webp => webp::decode(bytes, limits),
        #[allow(unreachable_patterns, reason = "depends on the features")]
        format => Err(AssetError::Unsupported(format!(
            "this build cannot decode {format:?} images"
        ))),
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;

    #[test]
    fn images_need_their_feature() {
        for (format, bytes) in [
            (
                ImageFormat::Png,
                &include_bytes!("../../../tests/fixtures/swatch.png")[..],
            ),
            (
                ImageFormat::Jpeg,
                include_bytes!("../../../tests/fixtures/photo.jpg"),
            ),
            (
                ImageFormat::Webp,
                include_bytes!("../../../tests/fixtures/photo.webp"),
            ),
            (ImageFormat::Avif, include_bytes!("../platform/tiny.avif")),
        ] {
            let result = decode(bytes, AssetLimits::default());
            assert_eq!(result.is_ok(), can_decode(format), "{format:?}");
            if let Err(error) = result {
                assert!(matches!(error, AssetError::Unsupported(_)), "{error}");
            }
        }
    }
}

use std::io::Cursor;

use image_webp::WebPDecoder;
use moxcms::DataColorSpace;

use super::color::Conversion;
use super::{AssetError, AssetLimits, ImageData};

pub(super) fn decode(bytes: &[u8], limits: AssetLimits) -> Result<ImageData, AssetError> {
    let invalid = |error: image_webp::DecodingError| AssetError::invalid("WebP image", error);
    // Browsers refuse files that are cut off, even if only the last pixels are missing.
    let size = bytes.get(4..).and_then(<[u8]>::first_chunk);
    if size.is_some_and(|size| u32::from_le_bytes(*size) as usize > bytes.len() - 8) {
        return Err(AssetError::invalid("WebP image", "it is cut off"));
    }
    let mut decoder = WebPDecoder::new(Cursor::new(bytes)).map_err(invalid)?;
    let (width, height) = decoder.dimensions();
    limits.check_image(width, height)?;
    let length = decoder
        .output_buffer_size()
        .ok_or_else(|| AssetError::invalid("WebP image", "it is too large"))?;
    let mut pixels = vec![0; length];
    if decoder.is_animated() {
        decoder.read_frame(&mut pixels).map_err(invalid)?;
    } else {
        decoder.read_image(&mut pixels).map_err(invalid)?;
    }
    if !decoder.has_alpha() {
        pixels = pixels
            .as_chunks::<3>()
            .0
            .iter()
            .flat_map(|pixel| [pixel[0], pixel[1], pixel[2], 255])
            .collect();
    }
    if let Ok(Some(profile)) = decoder.icc_profile()
        && let Some(conversion) = Conversion::from_icc(&profile, DataColorSpace::Rgb)
    {
        conversion.apply(&mut pixels, width);
    }
    // The EXIF orientation is ignored, because browsers do so for WebP.
    Ok(ImageData {
        width,
        height,
        pixels,
    })
}

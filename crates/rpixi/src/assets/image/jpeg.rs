use moxcms::DataColorSpace;
use zune_core::bytestream::ZCursor;
use zune_core::colorspace::ColorSpace;
use zune_core::options::DecoderOptions;
use zune_jpeg::JpegDecoder;

use super::color::Conversion;
use super::orientation::Orientation;
use super::{AssetError, AssetLimits, ImageData};

pub(super) fn decode(bytes: &[u8], limits: AssetLimits) -> Result<ImageData, AssetError> {
    match read(bytes, limits, true) {
        // Browsers accept many mistakes, but not files that end too early.
        Err(AssetError::Invalid { .. }) if is_complete(bytes) => read(bytes, limits, false),
        result => result,
    }
}

/// Whether the end marker comes after the last scan.
fn is_complete(bytes: &[u8]) -> bool {
    let find = |marker| bytes.windows(2).rposition(|pair| pair == [0xff, marker]);
    match (find(0xda), find(0xd9)) {
        (Some(scan), Some(end)) => scan < end,
        _ => false,
    }
}

fn read(bytes: &[u8], limits: AssetLimits, is_strict: bool) -> Result<ImageData, AssetError> {
    let invalid = |error| AssetError::invalid("JPEG image", format!("{error:?}"));
    let options = DecoderOptions::default()
        .jpeg_set_out_colorspace(ColorSpace::RGBA)
        .set_max_width(limits.image_side as usize)
        .set_max_height(limits.image_side as usize)
        .set_strict_mode(is_strict);
    let mut decoder = JpegDecoder::new_with_options(ZCursor::new(bytes), options);
    decoder.decode_headers().map_err(invalid)?;
    let (width, height) = decoder.dimensions().unwrap_or_default();
    let (width, height) = (width as u32, height as u32);
    limits.check_image(width, height)?;
    let stored = decoder.input_colorspace();
    let model = match stored {
        Some(ColorSpace::CMYK | ColorSpace::YCCK) => DataColorSpace::Cmyk,
        Some(ColorSpace::Luma) => DataColorSpace::Gray,
        _ => DataColorSpace::Rgb,
    };
    let profile = decoder.icc_profile();
    let conversion = profile.and_then(|profile| Conversion::from_icc(&profile, model));
    // The decoder turns everything else into RGBA itself.
    let output = match stored {
        Some(ColorSpace::RGB) => ColorSpace::RGB,
        _ if model == DataColorSpace::Cmyk && conversion.is_some() => ColorSpace::CMYK,
        _ => ColorSpace::RGBA,
    };
    decoder.set_options(options.jpeg_set_out_colorspace(output));
    let mut pixels = decoder.decode().map_err(invalid)?;
    match output {
        ColorSpace::RGB => {
            let colors = pixels.as_chunks::<3>().0;
            pixels = colors
                .iter()
                .flat_map(|[r, g, b]| [*r, *g, *b, 255])
                .collect();
        }
        // JPEG files say how much ink is missing, whether or not they come from Adobe.
        ColorSpace::CMYK => pixels.iter_mut().for_each(|value| *value = 255 - *value),
        _ => {}
    }
    if pixels.len() as u64 != u64::from(width) * u64::from(height) * 4 {
        return Err(AssetError::invalid("JPEG image", "unknown color space"));
    }
    if let Some(conversion) = conversion {
        conversion.apply(&mut pixels, width);
    }
    let exif = decoder.exif().map(|exif| exif.to_vec()).unwrap_or_default();
    Ok(Orientation::from_exif(&exif).apply(ImageData {
        width,
        height,
        pixels,
    }))
}

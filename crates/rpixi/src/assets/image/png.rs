use std::io::Cursor;

use moxcms::{
    Chromaticity, CicpColorPrimaries, CicpProfile, ColorPrimaries, ColorProfile, DataColorSpace,
    MatrixCoefficients, ToneReprCurve, TransferCharacteristics, XyY,
};
use png::{ColorType, Decoder, Info, ScaledFloat, Transformations};

use super::color::{Conversion, apply_table, gamma_table};
use super::orientation::Orientation;
use super::{AssetError, AssetLimits, ImageData};

pub(super) fn decode(bytes: &[u8], limits: AssetLimits) -> Result<ImageData, AssetError> {
    let invalid = |error: png::DecodingError| AssetError::invalid("PNG image", error);
    let mut decoder = Decoder::new(Cursor::new(bytes));
    decoder.set_transformations(
        Transformations::EXPAND | Transformations::ALPHA | Transformations::STRIP_16,
    );
    let mut reader = decoder.read_info().map_err(invalid)?;
    let size = reader.info().size();
    limits.check_image(size.0, size.1)?;
    let length = reader
        .output_buffer_size()
        .ok_or_else(|| AssetError::invalid("PNG image", "it is too large"))?;
    let mut pixels = vec![0; length];
    let frame = reader.next_frame(&mut pixels).map_err(invalid)?;
    pixels.truncate(frame.buffer_size());
    if frame.color_type == ColorType::GrayscaleAlpha {
        pixels = pixels
            .as_chunks::<2>()
            .0
            .iter()
            .flat_map(|pixel| [pixel[0], pixel[0], pixel[0], pixel[1]])
            .collect();
    }
    // Chrome only looks at what comes before the pixels. The rest of the file is not read, either.
    let info = reader.info();
    correct_colors(&mut pixels, frame.width, info);
    let exif = info.exif_metadata.as_deref().unwrap_or_default();
    let orientation = Orientation::from_exif(exif);
    Ok(orientation.apply(ImageData {
        width: frame.width,
        height: frame.height,
        pixels,
    }))
}

/// Exponents this close to that of sRGB, 1 / 2.2, are taken for sRGB.
const GAMMA_TOLERANCE: f64 = 0.05;

fn correct_colors(pixels: &mut [u8], width: u32, info: &Info<'_>) {
    let model = match info.color_type {
        ColorType::Grayscale | ColorType::GrayscaleAlpha => DataColorSpace::Gray,
        _ => DataColorSpace::Rgb,
    };
    let convert = |pixels: &mut [u8], profile: &ColorProfile| {
        if let Some(conversion) = Conversion::new(profile, model) {
            conversion.apply(pixels, width);
        }
    };
    if let Some(space) = info.coding_independent_code_points {
        match (space.color_primaries, space.transfer_function) {
            // Plain sRGB
            (1, 13) => return,
            (primaries, transfer) => {
                if let Some(profile) = cicp_profile(primaries, transfer) {
                    return convert(pixels, &profile);
                }
                log::warn!("[Assets] cICP {primaries}/{transfer} of a PNG image is ignored");
            }
        }
    }
    if let Some(profile) = &info.icc_profile {
        match ColorProfile::new_from_slice(profile) {
            Ok(profile) => return convert(pixels, &profile),
            Err(error) => log::warn!("[Assets] a damaged color profile is ignored: {error}"),
        }
    }
    if info.srgb.is_some() {
        return;
    }
    let Some(exponent) = info.gama_chunk.map(|gamma| f64::from(gamma.into_value())) else {
        return;
    };
    if exponent <= 0.0 {
        return;
    }
    if let Some(colors) = info.chrm_chunk {
        let white = xy(colors.white);
        let mut profile = ColorProfile::new_srgb();
        profile.update_rgb_colorimetry(
            XyY {
                x: white.x.into(),
                y: white.y.into(),
                yb: 1.0,
            },
            ColorPrimaries {
                red: xy(colors.red),
                green: xy(colors.green),
                blue: xy(colors.blue),
            },
        );
        set_gamma(&mut profile, (1.0 / exponent) as f32);
        convert(pixels, &profile);
    } else if (exponent * 2.2 - 1.0).abs() >= GAMMA_TOLERANCE {
        apply_table(pixels, &gamma_table(exponent));
    }
}

fn xy((x, y): (ScaledFloat, ScaledFloat)) -> Chromaticity {
    Chromaticity {
        x: x.into_value(),
        y: y.into_value(),
    }
}

fn set_gamma(profile: &mut ColorProfile, exponent: f32) {
    let curve = ToneReprCurve::Parametric(vec![exponent]);
    profile.cicp = None;
    profile.red_trc = Some(curve.clone());
    profile.green_trc = Some(curve.clone());
    profile.blue_trc = Some(curve);
}

/// `None` for spaces with a high dynamic range, which need tone mapping, and for unknown ones.
fn cicp_profile(primaries: u8, transfer: u8) -> Option<ColorProfile> {
    // Chrome shows the curves for television as a screen in a dark room does.
    let (transfer, gamma) = match transfer {
        1 | 6 | 11 | 14 | 15 => (TransferCharacteristics::Srgb, Some(2.4)),
        4 | 5 | 7 | 8 | 13 | 17 => (transfer.try_into().ok()?, None),
        _ => return None,
    };
    let mut profile = ColorProfile::new_from_cicp(CicpProfile {
        color_primaries: match primaries.try_into().ok()? {
            CicpColorPrimaries::Unspecified => return None,
            primaries => primaries,
        },
        transfer_characteristics: transfer,
        matrix_coefficients: MatrixCoefficients::Identity,
        full_range: true,
    });
    if let Some(gamma) = gamma {
        set_gamma(&mut profile, gamma);
    }
    Some(profile)
}

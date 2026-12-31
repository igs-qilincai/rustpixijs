//! Conversion to sRGB with the rules of Chrome 159.

use std::sync::Arc;

use moxcms::{ColorProfile, DataColorSpace, Layout, Transform8BitExecutor, TransformOptions};

/// From the colors of a profile to sRGB.
pub(super) struct Conversion {
    from: DataColorSpace,
    transform: Arc<Transform8BitExecutor>,
}

impl Conversion {
    /// `model` says what the numbers in the file mean. Profiles for other ones are ignored, as in browsers.
    pub fn new(profile: &ColorProfile, model: DataColorSpace) -> Option<Self> {
        let from = profile.color_space;
        if from != model && (from, model) != (DataColorSpace::Rgb, DataColorSpace::Gray) {
            log::warn!("[Assets] a color profile for {from:?} is ignored, the image is {model:?}");
            return None;
        }
        let layout = match from {
            DataColorSpace::Gray => Layout::Gray,
            _ => Layout::Rgba,
        };
        let srgb = ColorProfile::new_srgb();
        let options = TransformOptions::default();
        match profile.create_transform_8bit(layout, &srgb, Layout::Rgba, options) {
            Ok(transform) => Some(Self { from, transform }),
            Err(error) => {
                log::warn!("[Assets] a color profile is ignored: {error}");
                None
            }
        }
    }

    pub fn from_icc(profile: &[u8], model: DataColorSpace) -> Option<Self> {
        match ColorProfile::new_from_slice(profile) {
            Ok(profile) => Self::new(&profile, model),
            Err(error) => {
                log::warn!("[Assets] a damaged color profile is ignored: {error}");
                None
            }
        }
    }

    /// Converts straight RGBA in place, or turns the inks of CMYK into opaque RGBA.
    pub fn apply(&self, pixels: &mut [u8], width: u32) {
        let mut source = Vec::new();
        let mut gray = Vec::new();
        for row in pixels.chunks_exact_mut(width as usize * 4) {
            source.clear();
            source.extend_from_slice(row);
            let input = if self.from == DataColorSpace::Gray {
                gray.clear();
                gray.extend(source.iter().step_by(4));
                &gray
            } else {
                &source
            };
            if self.transform.transform(input, row).is_err() {
                return;
            }
            let source = source.as_chunks::<4>().0;
            for (pixel, source) in row.as_chunks_mut::<4>().0.iter_mut().zip(source) {
                pixel[3] = match self.from {
                    DataColorSpace::Cmyk => 255,
                    _ => source[3],
                };
            }
        }
    }
}

/// Converts straight RGBA in place with a table for the three colors.
#[cfg(feature = "png")]
pub(super) fn apply_table(pixels: &mut [u8], table: &[u8; 256]) {
    for pixel in pixels.as_chunks_mut::<4>().0 {
        for color in &mut pixel[..3] {
            *color = table[usize::from(*color)];
        }
    }
}

/// From a color that was stored with `exponent` to sRGB.
#[cfg(feature = "png")]
pub(super) fn gamma_table(exponent: f64) -> [u8; 256] {
    std::array::from_fn(|value| {
        let linear = (value as f64 / 255.0).powf(1.0 / exponent);
        let encoded = if linear <= 0.003_130_8 {
            linear * 12.92
        } else {
            1.055 * linear.powf(1.0 / 2.4) - 0.055
        };
        (encoded * 255.0).round() as u8
    })
}

// Ported from PixiJS v8.24.0 src/color/Color.ts (MIT, see THIRD_PARTY_NOTICES.md).

use super::ColorError;

/// RGB channels. As a color source they range from 0 to 255; [`Color::to_rgb`](super::Color::to_rgb)
/// returns 0 to 1.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RgbColor {
    pub r: f32,
    pub g: f32,
    pub b: f32,
}

/// RGB channels as in [`RgbColor`], with an alpha from 0 to 1.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RgbaColor {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

/// Hue in degrees, saturation and lightness from 0 to 100.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct HslColor {
    pub h: f32,
    pub s: f32,
    pub l: f32,
}

/// Channels as in [`HslColor`], with an alpha from 0 to 1.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct HslaColor {
    pub h: f32,
    pub s: f32,
    pub l: f32,
    pub a: f32,
}

/// Hue in degrees, saturation and value from 0 to 100.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct HsvColor {
    pub h: f32,
    pub s: f32,
    pub v: f32,
}

/// Channels as in [`HsvColor`], with an alpha from 0 to 1.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct HsvaColor {
    pub h: f32,
    pub s: f32,
    pub v: f32,
    pub a: f32,
}

/// Anything a [`Color`](super::Color) can be created from.
///
/// Array literals pick the variant by their type: `[1.0, 0.0, 0.0]` is a list of floats from 0 to 1
/// and `[255, 0, 0]` is a list of bytes. Slices convert with `TryFrom`.
#[derive(Clone, Debug, PartialEq)]
pub enum ColorSource {
    /// `0xRRGGBB`
    Number(i64),
    /// A CSS color: name, hex with or without `#` or `0x`, `rgb()`, `rgba()`, `hsl()` or `hsla()`.
    Text(String),
    /// Red, green and blue from 0 to 1.
    RgbFloats([f32; 3]),
    /// Red, green, blue and alpha from 0 to 1.
    RgbaFloats([f32; 4]),
    /// Red, green and blue from 0 to 255.
    RgbBytes([u8; 3]),
    /// Red, green, blue and alpha from 0 to 255.
    RgbaBytes([u8; 4]),
    Rgb(RgbColor),
    Rgba(RgbaColor),
    Hsl(HslColor),
    Hsla(HslaColor),
    Hsv(HsvColor),
    Hsva(HsvaColor),
}

macro_rules! impl_from {
    ($($source:ty => $variant:ident),* $(,)?) => {$(
        impl From<$source> for ColorSource {
            fn from(value: $source) -> Self {
                Self::$variant(value.into())
            }
        }
    )*};
}

impl_from!(
    i32 => Number,
    u32 => Number,
    i64 => Number,
    &str => Text,
    String => Text,
    [f32; 3] => RgbFloats,
    [f32; 4] => RgbaFloats,
    [u8; 3] => RgbBytes,
    [u8; 4] => RgbaBytes,
    RgbColor => Rgb,
    RgbaColor => Rgba,
    HslColor => Hsl,
    HslaColor => Hsla,
    HsvColor => Hsv,
    HsvaColor => Hsva,
);

impl TryFrom<&[f32]> for ColorSource {
    type Error = ColorError;

    fn try_from(values: &[f32]) -> Result<Self, ColorError> {
        match *values {
            [r, g, b] => Ok([r, g, b].into()),
            [r, g, b, a] => Ok([r, g, b, a].into()),
            _ => Err(ColorError::ComponentCount(values.len())),
        }
    }
}

impl TryFrom<&[u8]> for ColorSource {
    type Error = ColorError;

    fn try_from(values: &[u8]) -> Result<Self, ColorError> {
        match *values {
            [r, g, b] => Ok([r, g, b].into()),
            [r, g, b, a] => Ok([r, g, b, a].into()),
            _ => Err(ColorError::ComponentCount(values.len())),
        }
    }
}

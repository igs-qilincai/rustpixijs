// Ported from PixiJS v8.24.0 src/color/Color.ts (MIT, see THIRD_PARTY_NOTICES.md).

//! Color parsing and conversion.

mod names;
mod parse;
mod source;

pub use source::{ColorSource, HslColor, HslaColor, HsvColor, HsvaColor, RgbColor, RgbaColor};

/// Why a [`ColorSource`] is not a color.
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
#[non_exhaustive]
pub enum ColorError {
    #[error("unable to convert {0:?} to a color")]
    Invalid(ColorSource),
    #[error("a color has 3 or 4 components, got {0}")]
    ComponentCount(usize),
}

/// A color with red, green, blue and alpha from 0 to 1, not premultiplied.
#[derive(Clone, Debug)]
pub struct Color {
    source: Option<ColorSource>,
    components: [f32; 4],
    /// `0xRRGGBB`, rounded from `components`.
    int: u32,
}

impl Default for Color {
    /// Opaque white.
    fn default() -> Self {
        Self {
            source: Some(ColorSource::Number(0xff_ffff)),
            components: [1.0; 4],
            int: 0xff_ffff,
        }
    }
}

impl Color {
    pub fn new(source: impl Into<ColorSource>) -> Result<Self, ColorError> {
        let mut color = Self::default();
        color.set_value(source)?;
        Ok(color)
    }

    pub const fn red(&self) -> f32 {
        self.components[0]
    }

    pub const fn green(&self) -> f32 {
        self.components[1]
    }

    pub const fn blue(&self) -> f32 {
        self.components[2]
    }

    pub const fn alpha(&self) -> f32 {
        self.components[3]
    }

    /// Replaces the color. An invalid source leaves it unchanged.
    pub fn set_value(&mut self, source: impl Into<ColorSource>) -> Result<&mut Self, ColorError> {
        let source = source.into();
        if self.source.as_ref() != Some(&source) {
            let (components, source) = normalize(source)?;
            self.components = components;
            self.source = Some(source);
            self.refresh_int();
        }
        Ok(self)
    }

    /// The source the color was last set from, with float lists clamped to 0 to 1. `None` if the
    /// color was modified since.
    pub const fn value(&self) -> Option<&ColorSource> {
        self.source.as_ref()
    }

    /// Red, green, blue and alpha from 0 to 1.
    pub const fn to_rgba(&self) -> RgbaColor {
        let [r, g, b, a] = self.components;
        RgbaColor { r, g, b, a }
    }

    /// Red, green and blue from 0 to 1.
    pub const fn to_rgb(&self) -> RgbColor {
        let [r, g, b, _] = self.components;
        RgbColor { r, g, b }
    }

    /// A CSS color such as `rgba(255,0,0,0.5)`.
    pub fn to_rgba_string(&self) -> String {
        let [r, g, b] = self.to_uint8_rgb_array();
        let alpha = f64::from(self.alpha());
        // JavaScript switches to exponent notation below 1e-6.
        if alpha > 0.0 && alpha < 1e-6 {
            format!("rgba({r},{g},{b},{alpha:e})")
        } else {
            format!("rgba({r},{g},{b},{alpha})")
        }
    }

    /// Red, green and blue rounded to bytes.
    pub fn to_uint8_rgb_array(&self) -> [u8; 3] {
        let [r, g, b, _] = self.components.map(to_byte);
        [r, g, b]
    }

    /// Red, green, blue and alpha from 0 to 1.
    pub const fn to_array(&self) -> [f32; 4] {
        self.components
    }

    /// Red, green and blue from 0 to 1.
    pub const fn to_rgb_array(&self) -> [f32; 3] {
        let [r, g, b, _] = self.components;
        [r, g, b]
    }

    /// `0xRRGGBB`
    pub const fn to_number(&self) -> u32 {
        self.int
    }

    /// `0xBBGGRR`
    pub fn to_bgr_number(&self) -> u32 {
        let [r, g, b] = self.to_uint8_rgb_array();
        u32::from_be_bytes([0, b, g, r])
    }

    /// `0xBBGGRR`, the bytes red, green and blue when stored in little-endian order.
    pub const fn to_little_endian_number(&self) -> u32 {
        (self.int >> 16) + (self.int & 0xff00) + ((self.int & 0xff) << 16)
    }

    /// `#rrggbb`
    pub fn to_hex(&self) -> String {
        format!("#{:06x}", self.int)
    }

    /// `#rrggbbaa`
    pub fn to_hexa(&self) -> String {
        format!("#{:06x}{:02x}", self.int, to_byte(self.alpha()))
    }

    /// Multiplies every component, including alpha.
    pub fn multiply(&mut self, source: impl Into<ColorSource>) -> Result<&mut Self, ColorError> {
        let color = Self::new(source)?;
        Ok(self.multiply_color(&color))
    }

    /// Multiplies every component, including alpha.
    pub fn multiply_color(&mut self, color: &Self) -> &mut Self {
        for (component, factor) in self.components.iter_mut().zip(color.components) {
            *component *= factor;
        }
        self.source = None;
        self.refresh_int();
        self
    }

    /// Replaces alpha and, if `apply_to_rgb` is set, multiplies the other components by it.
    pub fn premultiply(&mut self, alpha: f32, apply_to_rgb: bool) -> &mut Self {
        if apply_to_rgb {
            for component in &mut self.components[..3] {
                *component *= alpha;
            }
        }
        self.components[3] = alpha;
        self.source = None;
        self.refresh_int();
        self
    }

    /// Packs the color with `alpha`, which replaces its own, as `0xAARRGGBB`.
    ///
    /// Upstream returns the same bits as a signed number. The alpha byte is truncated, not rounded.
    pub fn to_premultiplied(&self, alpha: f32, apply_to_rgb: bool) -> u32 {
        if alpha == 1.0 {
            return 0xff00_0000 | self.int;
        }
        if alpha == 0.0 {
            return if apply_to_rgb { 0 } else { self.int };
        }

        // The casts wrap like the bit operations of JavaScript, which only matters for an alpha
        // outside 0 to 1.
        let alpha = f64::from(alpha);
        let [_, r, g, b] = self.int.to_be_bytes().map(|channel| {
            if apply_to_rgb {
                (f64::from(channel) * alpha + 0.5) as i64 as u32
            } else {
                u32::from(channel)
            }
        });
        (((alpha * 255.0) as i64 as u32) << 24)
            .wrapping_add(r << 16)
            .wrapping_add(g << 8)
            .wrapping_add(b)
    }

    pub fn set_alpha(&mut self, alpha: f32) -> &mut Self {
        self.components[3] = clamp_unit(alpha);
        self.source = None;
        self
    }

    fn refresh_int(&mut self) {
        self.components = self.components.map(clamp_unit);
        let [r, g, b] = self.to_uint8_rgb_array();
        self.int = u32::from_be_bytes([0, r, g, b]);
    }
}

/// Returns the components and the source to remember.
fn normalize(source: ColorSource) -> Result<([f32; 4], ColorSource), ColorError> {
    let from_bytes = |rgba: [f64; 4]| {
        let [r, g, b, a] = rgba;
        [r / 255.0, g / 255.0, b / 255.0, a].map(|component| component as f32)
    };

    let components = match source {
        ColorSource::Number(value @ 0..=0xff_ffff) => {
            let [.., r, g, b] = value.to_be_bytes().map(f64::from);
            from_bytes([r, g, b, 1.0])
        }
        ColorSource::Number(_) => return Err(ColorError::Invalid(source)),
        ColorSource::Text(ref text) => match parse::parse(text) {
            Some(rgba) => from_bytes(rgba),
            None => return Err(ColorError::Invalid(source)),
        },
        ColorSource::RgbFloats(values) => {
            let values = values.map(clamp_unit);
            let [r, g, b] = values;
            return Ok(([r, g, b, 1.0], ColorSource::RgbFloats(values)));
        }
        ColorSource::RgbaFloats(values) => {
            let values = values.map(clamp_unit);
            return Ok((values, ColorSource::RgbaFloats(values)));
        }
        ColorSource::RgbBytes(values) => {
            let [r, g, b] = values.map(f64::from);
            from_bytes([r, g, b, 1.0])
        }
        ColorSource::RgbaBytes(values) => {
            let [r, g, b, a] = values.map(f64::from);
            from_bytes([r, g, b, a / 255.0])
        }
        ColorSource::Rgb(RgbColor { r, g, b }) => {
            from_bytes(parse::clamp_rgba([r, g, b, 1.0].map(f64::from)))
        }
        ColorSource::Rgba(RgbaColor { r, g, b, a }) => {
            from_bytes(parse::clamp_rgba([r, g, b, a].map(f64::from)))
        }
        ColorSource::Hsl(HslColor { h, s, l }) => {
            from_bytes(parse::from_hsla([h, s, l, 1.0].map(f64::from)))
        }
        ColorSource::Hsla(HslaColor { h, s, l, a }) => {
            from_bytes(parse::from_hsla([h, s, l, a].map(f64::from)))
        }
        ColorSource::Hsv(HsvColor { h, s, v }) => {
            from_bytes(parse::from_hsva([h, s, v, 1.0].map(f64::from)))
        }
        ColorSource::Hsva(HsvaColor { h, s, v, a }) => {
            from_bytes(parse::from_hsva([h, s, v, a].map(f64::from)))
        }
    };
    Ok((components, source))
}

/// Clamps to 0 to 1 and keeps NaN. The addition turns a negative zero into zero.
fn clamp_unit(value: f32) -> f32 {
    value.clamp(0.0, 1.0) + 0.0
}

fn to_byte(component: f32) -> u8 {
    (f64::from(component) * 255.0).round() as u8
}

#[cfg(test)]
mod tests;

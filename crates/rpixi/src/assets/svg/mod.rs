//! Drawing SVG files into images.
//!
//! On the web the browser does it, as for PixiJS. On the desktop resvg does, in the size of Chrome 159.

#[cfg(all(feature = "svg", not(target_arch = "wasm32")))]
mod circle;
#[cfg(all(feature = "svg", not(target_arch = "wasm32")))]
mod colors;
#[cfg(all(feature = "svg", not(target_arch = "wasm32")))]
mod depth;
#[cfg(all(feature = "svg", not(target_arch = "wasm32")))]
mod fonts;
#[cfg(all(feature = "svg", not(target_arch = "wasm32")))]
mod guard;
#[cfg(all(feature = "svg", not(target_arch = "wasm32")))]
mod renderer;
#[cfg(all(feature = "svg", not(target_arch = "wasm32")))]
mod size;

#[cfg(any(feature = "svg", target_arch = "wasm32"))]
use super::AssetError;
use super::AssetLimits;
#[cfg(all(feature = "svg", not(target_arch = "wasm32")))]
pub(super) use renderer::draw;

/// How large to draw an SVG file.
#[derive(Clone, Copy, Debug)]
pub struct SvgOptions {
    /// Size in CSS pixels. Without it, that of the file counts.
    pub width: Option<f64>,
    pub height: Option<f64>,
    /// Pixels per CSS pixel.
    pub resolution: f64,
    pub limits: AssetLimits,
}

/// How many pixels an image has, and how much of it the document fills.
#[cfg(any(feature = "svg", target_arch = "wasm32"))]
pub(super) struct Canvas {
    pub width: u32,
    pub height: u32,
    /// Can end within the last pixel.
    pub drawn_width: f64,
    pub drawn_height: f64,
}

#[cfg(any(feature = "svg", target_arch = "wasm32"))]
impl SvgOptions {
    /// Needs the size in the file.
    pub(super) fn canvas(&self, (width, height): (f64, f64)) -> Result<Canvas, AssetError> {
        let drawn_width = self.width.unwrap_or(width) * self.resolution;
        let drawn_height = self.height.unwrap_or(height) * self.resolution;
        // Too large numbers are clamped and then refused.
        let (width, height) = (drawn_width.ceil() as u32, drawn_height.ceil() as u32);
        self.limits.check_image(width, height)?;
        Ok(Canvas {
            width,
            height,
            drawn_width,
            drawn_height,
        })
    }
}

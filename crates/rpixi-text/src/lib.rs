//! Fonts, text layout, glyph rasterization and bitmap font parsing.
//!
//! A [`layout::TextLayout`] turns a string and a [`style::TextStyle`] into lines and glyphs, following PixiJS. `paint`
//! tells how to draw them, and `raster` makes their images. `bitmap_font` reads every format PixiJS reads.
//! `EVALUATION.md` has the measurements behind the choice of libraries.
//!
//! The Cargo feature `bitmap-text` has `bitmap_font`, `text` everything else but the types in `style`. Both
//! are on by default. A game that only uses bitmap fonts saves most of the download without `text`.

#[cfg(feature = "bitmap-text")]
pub mod bitmap_font;
#[cfg(feature = "bitmap-text")]
pub mod bitmap_layout;
#[cfg(any(feature = "bitmap-text", feature = "text"))]
mod chars;
#[cfg(all(feature = "bitmap-text", feature = "text"))]
pub mod dynamic_font;
#[cfg(feature = "text")]
pub mod font;
#[cfg(feature = "text")]
pub mod layout;
#[cfg(feature = "text")]
pub mod paint;
#[cfg(feature = "text")]
pub mod raster;
#[cfg(any(feature = "bitmap-text", feature = "text"))]
pub mod split;
pub mod style;
#[cfg(feature = "text")]
pub mod tagged;
#[cfg(feature = "text")]
pub mod wrap;

#[cfg(feature = "text")]
mod color_bitmap;
#[cfg(feature = "text")]
mod color_layers;
#[cfg(all(feature = "bitmap-text", feature = "text"))]
mod distance_field;
mod error;

pub use error::TextError;

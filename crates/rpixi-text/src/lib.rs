//! Fonts, text layout, glyph rasterization and bitmap font parsing.
//!
//! `bitmap_font` reads every format PixiJS reads. The other modules are the working prototype behind
//! `EVALUATION.md`; they cover untagged text and are meant to be extended, not wrapped.
//!
//! The Cargo feature `bitmap-text` has `bitmap_font`, `text` everything else but the types in `style`. Both
//! are on by default. A game that only uses bitmap fonts saves most of the download without `text`.

#[cfg(feature = "bitmap-text")]
pub mod bitmap_font;
#[cfg(feature = "text")]
pub mod font;
#[cfg(feature = "text")]
pub mod layout;
#[cfg(feature = "text")]
pub mod raster;
pub mod style;
#[cfg(feature = "text")]
pub mod wrap;

#[cfg(feature = "text")]
mod color_bitmap;
#[cfg(feature = "text")]
mod color_layers;
mod error;

pub use error::TextError;

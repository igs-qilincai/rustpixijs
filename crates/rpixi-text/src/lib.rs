//! Fonts, text layout, glyph rasterization and bitmap font parsing.
//!
//! `bitmap_font` reads every format PixiJS reads. The other modules are the working prototype behind
//! `EVALUATION.md`; they cover untagged text and are meant to be extended, not wrapped.

pub mod bitmap_font;
pub mod font;
pub mod layout;
pub mod raster;
pub mod style;
pub mod wrap;

mod color_bitmap;
mod error;

pub use error::TextError;

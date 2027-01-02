//! Fonts, text layout, glyph rasterization and bitmap font parsing.
//!
//! A `TextLayout` turns a string and a [`style::TextStyle`] into lines and glyphs, following PixiJS. `paint` tells how to
//! draw them, and `raster` makes their images. `bitmap_font` reads every format PixiJS reads, `bitmap_layout` lays out
//! text with it, and `dynamic_font` makes such fonts from vector fonts. `split` cuts both kinds of text into lines, words
//! and characters. Everything that is laid out can be updated in place, which reuses its memory. Words that were not used
//! lately still have to be shaped, which allocates.
//!
//! `EVALUATION.md` has the measurements behind the choice of libraries, and comparisons with PixiJS.
//!
//! The Cargo feature `bitmap-text` has `bitmap_font`, `bitmap_layout` and its part of `split`, `text` everything else but
//! the types in `style`. `dynamic_font` needs both. Both are on by default. A game that only uses bitmap fonts saves most of the
//! download without `text`. `distance-fields`, which is off by default, lets `dynamic_font` make fonts with distance
//! fields.

#[cfg(feature = "text")]
pub mod atlas;
#[cfg(feature = "bitmap-text")]
pub mod bitmap_font;
#[cfg(feature = "bitmap-text")]
pub mod bitmap_layout;
#[cfg(feature = "bitmap-text")]
pub mod bitmap_library;
#[cfg(feature = "bitmap-text")]
pub mod bitmap_text;
#[cfg(feature = "text")]
mod blur;
#[cfg(any(feature = "bitmap-text", feature = "text"))]
mod chars;
#[cfg(all(feature = "bitmap-text", feature = "text"))]
pub mod dynamic_font;
#[cfg(feature = "text")]
pub mod font;
#[cfg(feature = "text")]
pub mod html_text;
#[cfg(feature = "text")]
pub mod layout;
#[cfg(any(feature = "bitmap-text", feature = "text"))]
mod mesh;
#[cfg(feature = "text")]
mod optical;
#[cfg(feature = "text")]
pub mod paint;
#[cfg(feature = "text")]
mod picture;
#[cfg(feature = "text")]
pub mod raster;
#[cfg(any(feature = "bitmap-text", feature = "text"))]
pub mod split;
#[cfg(any(feature = "bitmap-text", feature = "text"))]
pub mod split_text;
pub mod style;
#[cfg(feature = "text")]
pub mod tagged;
#[cfg(feature = "text")]
pub mod text;
#[cfg(feature = "text")]
mod variations;
#[cfg(feature = "text")]
pub mod wrap;

#[cfg(feature = "text")]
mod color_bitmap;
#[cfg(feature = "text")]
mod color_layers;
#[cfg(feature = "distance-fields")]
mod distance_field;
mod error;

pub use error::TextError;

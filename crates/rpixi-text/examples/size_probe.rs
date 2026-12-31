//! Measures what each part of the crate adds to a WASM build. Built by `eval/size.sh`.
#![cfg(target_arch = "wasm32")]
#![allow(unexpected_cfgs)]

use wasm_bindgen::prelude::*;

/// Baseline: glue code, strings and a part of rpixi-core.
#[wasm_bindgen]
pub fn base(text: &str) -> String {
    format!("{:?}", rpixi_core::color::Color::new(text).is_ok())
}

#[cfg(any(probe = "bitmap_font", probe = "all"))]
#[wasm_bindgen]
pub fn bitmap_font(data: &str) -> usize {
    rpixi_text::bitmap_font::BitmapFontData::parse(data).map_or(0, |font| font.chars.len())
}

#[cfg(any(probe = "layout", probe = "raster", probe = "all"))]
mod text {
    use rpixi_text::font::{FontDescriptor, FontLibrary};
    use rpixi_text::layout::layout_text;
    use rpixi_text::style::TextStyle;
    use wasm_bindgen::prelude::*;

    #[wasm_bindgen]
    pub fn layout(font: Vec<u8>, text: &str) -> f32 {
        let mut fonts = FontLibrary::new();
        if fonts.add(font, &FontDescriptor::default()).is_err() {
            return -1.0;
        }
        let style = TextStyle {
            word_wrap: true,
            ..TextStyle::default()
        };
        let Ok(layout) = layout_text(&mut fonts, text, &style) else {
            return -1.0;
        };
        #[cfg(any(probe = "raster", probe = "all"))]
        for glyph in &layout.glyphs {
            let stroke = rpixi_text::style::StrokeShape {
                width: 2.0,
                join: rpixi_text::style::LineJoin::Round,
                miter_limit: 10.0,
            };
            for stroke in [None, Some(stroke)] {
                let key = glyph.raster(style.font_size, 1.0, stroke).0;
                if let Some(image) = rpixi_text::raster::rasterize(&mut fonts, &key) {
                    std::hint::black_box(image);
                }
            }
        }
        layout.width
    }
}

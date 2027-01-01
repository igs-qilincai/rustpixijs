//! Measures what each part of the crate adds to a WASM build. Built by `eval/size.sh`, which sets `probe`.
#![cfg(target_arch = "wasm32")]
#![allow(unexpected_cfgs)]

use wasm_bindgen::prelude::*;

/// Baseline: glue code, strings and a part of rpixi-core.
#[wasm_bindgen]
pub fn base(text: &str) -> String {
    format!("{:?}", rpixi_core::color::Color::new(text).is_ok())
}

/// The parser alone.
#[cfg(all(feature = "bitmap-text", probe = "bitmap_font"))]
#[wasm_bindgen]
pub fn bitmap_font(data: &str) -> usize {
    rpixi_text::bitmap_font::BitmapFontData::parse(data).map_or(0, |font| font.chars.len())
}

/// Everything that bitmap text needs.
#[cfg(all(
    feature = "bitmap-text",
    any(probe = "bitmap_text", probe = "both", probe = "fields")
))]
#[wasm_bindgen]
pub fn bitmap_text(data: &str, text: &str) -> f32 {
    use rpixi_text::bitmap_font::{BitmapFace, BitmapFontData};
    use rpixi_text::bitmap_layout::BitmapTextLayout;
    use rpixi_text::split::TextSplit;
    use rpixi_text::style::TextStyle;

    let Ok(font) = BitmapFontData::parse(data) else {
        return -1.0;
    };
    let face = BitmapFace::from(&font);
    let style = TextStyle::default();
    let mut layout = BitmapTextLayout::default();
    layout.update(&face, text, &style);
    let mut split = TextSplit::default();
    split.update_bitmap(&face, &layout, &style);
    let drawn: f32 = layout.draws(&face).map(|draw| draw.x + draw.y).sum();
    drawn + split.chars.len() as f32
}

#[cfg(all(
    feature = "text",
    any(probe = "layout", probe = "text", probe = "both", probe = "fields")
))]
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
            stroke: Some(rpixi_text::style::StrokeStyle::default()),
            ..TextStyle::default()
        };
        let Ok(layout) = layout_text(&mut fonts, text, &style) else {
            return -1.0;
        };
        #[cfg(not(probe = "layout"))]
        {
            let mut split = rpixi_text::split::TextSplit::default();
            std::hint::black_box(split.update(&mut fonts, &layout)).ok();
            std::hint::black_box(layout.compositing(&mut fonts));
            for draw in layout.draws(1.0) {
                std::hint::black_box(rpixi_text::raster::rasterize(&mut fonts, &draw.key));
            }
        }
        #[cfg(any(probe = "both", probe = "fields"))]
        dynamic_font(&mut fonts, text, &style);
        layout.width
    }

    #[cfg(any(probe = "both", probe = "fields"))]
    fn dynamic_font(fonts: &mut FontLibrary, text: &str, style: &TextStyle) {
        use rpixi_text::dynamic_font::{DynamicBitmapFont, DynamicFontOptions};

        let options = DynamicFontOptions::default();
        let Ok(mut font) = DynamicBitmapFont::for_all_sizes(fonts, style, options) else {
            return;
        };
        for cell in font.ensure_characters(fonts, text).into_iter().flatten() {
            std::hint::black_box(cell.draws().count());
            #[cfg(all(feature = "distance-fields", probe = "fields"))]
            if let Some(field) = font.face().metrics().distance_field {
                std::hint::black_box(cell.distance_field(fonts, field));
            }
        }
    }
}

/// A scene with the views that draw texts. The probe `scene` has none of them, to compare with.
#[cfg(any(
    probe = "scene",
    probe = "bitmap_view",
    probe = "text_view",
    probe = "views"
))]
#[wasm_bindgen]
pub fn scene(font: Vec<u8>, text: &str) -> usize {
    use rpixi_core::interface::{FrameInput, NodeKind};
    use rpixi_core::scene::Scene;

    let mut scene = Scene::new();
    let root = scene.create(NodeKind::Container);
    #[cfg(feature = "bitmap-text")]
    {
        use rpixi_text::bitmap_font::BitmapFontData;
        use rpixi_text::bitmap_library::BitmapFontLibrary;

        let mut fonts = BitmapFontLibrary::new();
        if let Ok(data) = BitmapFontData::parse(text) {
            std::hint::black_box(data.chars.len());
        }
        std::hint::black_box(&mut fonts);
        scene.resources.insert(fonts);
        let view = rpixi_text::bitmap_text::BitmapText::new(text, Default::default());
        let node = scene.create_view(view);
        scene.add_child(root, node).ok();
    }
    #[cfg(feature = "text")]
    {
        use rpixi_text::font::{FontDescriptor, FontLibrary};

        let mut fonts = FontLibrary::new();
        fonts.add(font, &FontDescriptor::default()).ok();
        scene.resources.insert(fonts);
        scene.resources.insert(rpixi_text::atlas::GlyphAtlas::new());
        let node = scene.create_view(rpixi_text::text::Text::new(text, Default::default()));
        scene.add_child(root, node).ok();
    }
    #[cfg(not(feature = "text"))]
    std::hint::black_box((font, text));
    let input = FrameInput {
        root,
        resolution: 1.0,
        delta_ms: 16.0,
    };
    std::hint::black_box(scene.update(&input));
    std::mem::size_of_val(&scene)
}

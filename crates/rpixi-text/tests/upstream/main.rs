//! Unit tests of PixiJS v8.24.0 for texts, bitmap fonts, text styles, tagged text and measuring, with the same names where possible. Widths
//! come from the fonts in `tests/fonts` instead of system fonts.

#[cfg(feature = "bitmap-text")]
mod bitmap_font;
#[cfg(feature = "bitmap-text")]
mod bitmap_font_manager;
#[cfg(feature = "bitmap-text")]
mod bitmap_text;
mod canvas_text_metrics;
#[path = "../common/mod.rs"]
mod common;
mod parse_tagged_text;
#[cfg(feature = "bitmap-text")]
mod segmented_text;
mod tagged;
#[cfg(feature = "bitmap-text")]
mod text;
mod text_metrics;
mod text_style;

use std::rc::Rc;

use rpixi_text::font::{FontDescriptor, FontLibrary};
use rpixi_text::layout::{TextLayout, layout_text};
use rpixi_text::style::{FillStyle, StrokeStyle, TagStyle, TextStyle};

const WHITE: [f32; 3] = [1.0; 3];
const RED: [f32; 3] = [1.0, 0.0, 0.0];
const GREEN: [f32; 3] = [0.0, 1.0, 0.0];
const BLUE: [f32; 3] = [0.0, 0.0, 1.0];

fn font_file(name: &str) -> Vec<u8> {
    let directory = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fonts");
    std::fs::read(directory.join(name)).unwrap()
}

/// Two families: "Rpixi Test Sans" and "Rpixi Test Variable", which has real bold letters.
fn library() -> FontLibrary {
    let mut fonts = FontLibrary::new();
    for name in ["RpixiTestSans.ttf", "RpixiTestVariable.ttf"] {
        fonts
            .add(font_file(name), &FontDescriptor::default())
            .unwrap();
    }
    fonts
}

fn measure(text: &str, style: &TextStyle) -> TextLayout {
    layout_text(&mut library(), text, style).unwrap()
}

fn lines(layout: &TextLayout) -> Vec<&str> {
    layout
        .lines
        .iter()
        .map(|line| layout.line_text(line))
        .collect()
}

fn widths(layout: &TextLayout) -> Vec<f32> {
    layout.lines.iter().map(|line| line.width).collect()
}

fn fill(color: [f32; 3]) -> FillStyle {
    FillStyle {
        color,
        ..FillStyle::default()
    }
}

fn stroke(width: f32) -> StrokeStyle {
    StrokeStyle {
        width,
        ..StrokeStyle::default()
    }
}

fn tags<const N: usize>(styles: [(&str, TagStyle); N]) -> Option<Rc<[(String, TagStyle)]>> {
    Some(
        styles
            .into_iter()
            .map(|(name, style)| (name.to_owned(), style))
            .collect(),
    )
}

fn filled(color: [f32; 3]) -> TagStyle {
    TagStyle {
        fill: Some(fill(color)),
        ..TagStyle::default()
    }
}

#[track_caller]
fn assert_near(a: f32, b: f32) {
    assert!((a - b).abs() < 0.01, "{a} is not {b}");
}

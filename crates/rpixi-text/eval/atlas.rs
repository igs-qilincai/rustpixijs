//! How much atlas space real Chinese text needs.

use std::collections::HashSet;

use rpixi_text::font::FontLibrary;
use rpixi_text::layout::layout_text;
use rpixi_text::raster::rasterize;
use rpixi_text::style::{LineJoin, StrokeStyle, TextStyle};

use crate::cases::{PARAGRAPH, default_style};

const PAGE: u32 = 1024;

/// Pages needed when images, with one empty pixel around them, are put on shelves by height.
fn pages(mut images: Vec<(u32, u32)>) -> f32 {
    images.sort_by_key(|(_, height)| std::cmp::Reverse(*height));
    let (mut page, mut x, mut y, mut shelf) = (0, 0, 0, 0);
    for (width, height) in images {
        let (width, height) = (width + 1, height + 1);
        if x + width > PAGE {
            (x, y, shelf) = (0, y + shelf, 0);
        }
        if y + height > PAGE {
            (page, x, y, shelf) = (page + 1, 0, 0, 0);
        }
        x += width;
        shelf = shelf.max(height);
    }
    page as f32 + (y + shelf) as f32 / PAGE as f32
}

pub fn report(fonts: &mut FontLibrary) {
    let listed = include_str!("../tests/fonts/characters-tc.txt");
    let mut seen = HashSet::new();
    let characters: String = listed
        .chars()
        .filter(|c| ('\u{4E00}'..='\u{9FFF}').contains(c) && seen.insert(*c))
        .collect();

    for size in [14.0, 26.0, 52.0] {
        let style = TextStyle {
            font_size: size,
            ..default_style()
        };
        let paragraph = TextStyle {
            word_wrap: true,
            word_wrap_width: size * 12.0,
            break_words: true,
            ..style.clone()
        };
        let outline = StrokeStyle {
            width: size / 8.0,
            join: LineJoin::Round,
            ..StrokeStyle::default()
        };
        for (name, text, style) in [
            ("all listed characters", characters.as_str(), &style),
            ("mixed paragraph", PARAGRAPH, &paragraph),
        ] {
            let layout = layout_text(fonts, text, style).expect("layout");
            for stroke in [None, Some(&outline)] {
                let keys: HashSet<_> = layout
                    .glyphs
                    .iter()
                    .map(|glyph| glyph.raster(size, 1.0, stroke).0)
                    .collect();
                let images: Vec<_> = keys
                    .iter()
                    .filter_map(|key| rasterize(fonts, key))
                    .map(|image| (image.width, image.height))
                    .collect();
                let count = images.len();
                let pixels: u32 = images.iter().map(|(width, height)| width * height).sum();
                println!(
                    "{size} px, {name}, {}: {} glyphs, {count} images, {:.0} pixels each, {:.2} pages \
                     of {PAGE} x {PAGE}",
                    if stroke.is_some() { "stroke" } else { "fill" },
                    layout.glyphs.len(),
                    pixels as f32 / count as f32,
                    pages(images),
                );
            }
        }
    }
}

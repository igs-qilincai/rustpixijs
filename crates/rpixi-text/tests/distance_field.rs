//! Distance fields made from the fonts in `tests/fonts`.

use rpixi_text::bitmap_font::{DistanceField, DistanceFieldKind};
use rpixi_text::dynamic_font::{DynamicBitmapFont, DynamicFontOptions};
use rpixi_text::font::{FontDescriptor, FontLibrary};
use rpixi_text::raster::rasterize;
use rpixi_text::style::{DropShadow, StrokeStyle, TextStyle};

fn library() -> FontLibrary {
    let mut fonts = FontLibrary::new();
    for name in [
        "RpixiTestSans.ttf",
        "RpixiTestTC.otf",
        "RpixiTestVariable.ttf",
        "RpixiTestEmoji.ttf",
    ] {
        let directory = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fonts");
        let data = std::fs::read(directory.join(name)).unwrap();
        fonts.add(data, &FontDescriptor::default()).unwrap();
    }
    fonts
}

/// Draws a field four times larger, as the shader of PixiJS does.
fn enlarge(field: &[u8], width: usize, height: usize, range: f32) -> Vec<f32> {
    const SCALE: usize = 4;
    let texel = |x: isize, y: isize, channel: usize| {
        let x = x.clamp(0, width as isize - 1) as usize;
        let y = y.clamp(0, height as isize - 1) as usize;
        f32::from(field[(y * width + x) * 4 + channel]) / 255.0
    };
    let mut result = Vec::with_capacity(width * height * SCALE * SCALE);
    for row in 0..height * SCALE {
        for column in 0..width * SCALE {
            let position = |index: usize| (index as f32 + 0.5) / SCALE as f32 - 0.5;
            let (x, y) = (position(column), position(row));
            let (left, top) = (x.floor(), y.floor());
            let (u, v) = (x - left, y - top);
            let channel = |channel| {
                let at = |dx, dy| texel(left as isize + dx, top as isize + dy, channel);
                let upper = at(0, 0) * (1.0 - u) + at(1, 0) * u;
                let lower = at(0, 1) * (1.0 - u) + at(1, 1) * u;
                upper * (1.0 - v) + lower * v
            };
            let [r, g, b] = [0, 1, 2].map(channel);
            let median = r.min(g).max(r.max(g).min(b));
            let distance = range * SCALE as f32 * (median - 0.5);
            result.push((distance + 0.5).clamp(0.0, 1.0));
        }
    }
    result
}

/// Mean difference in coverage between an enlarged field and the same glyph drawn large, per pixel of its outline box.
fn error_of(kind: DistanceFieldKind, family: &str, text: &str) -> f32 {
    let mut fonts = library();
    let field = DistanceField { kind, range: 4.0 };
    let style = TextStyle {
        font_family: vec![format!("Rpixi Test {family}")],
        font_size: 42.0,
        ..TextStyle::default()
    };
    let options = |resolution| DynamicFontOptions {
        resolution,
        distance_field: Some(field),
        skip_kerning: true,
        is_tintable: Some(true),
        page_size: 1024,
        ..DynamicFontOptions::default()
    };
    let mut font = DynamicBitmapFont::for_size(&mut fonts, &style, options(1.0)).unwrap();
    let cells = font.ensure_characters(&mut fonts, text).unwrap();
    assert_eq!(cells.len(), text.chars().count());
    let large = DynamicBitmapFont::for_size(&mut fonts, &style, options(4.0));
    let large = large.unwrap().ensure_characters(&mut fonts, text).unwrap();
    let (mut error, mut count) = (0.0, 0.0);
    for (cell, large) in cells.iter().zip(&large) {
        let data = cell.distance_field(&mut fonts, field).unwrap();
        let (width, height) = (cell.width as usize, cell.height as usize);
        let drawn = enlarge(&data, width, height, field.range);
        let mut expected = vec![0.0_f32; drawn.len()];
        let (x0, y0) = (cell.x as i32 * 4, cell.y as i32 * 4);
        for draw in large.draws() {
            let image = rasterize(&mut fonts, &draw.key).unwrap();
            for (at, coverage) in image.data.iter().enumerate() {
                let x = draw.x + image.left + at as i32 % image.width as i32 - x0;
                let y = draw.y + image.top + at as i32 / image.width as i32 - y0;
                expected[y as usize * width * 4 + x as usize] = f32::from(*coverage) / 255.0;
            }
        }
        let difference: f32 = drawn
            .iter()
            .zip(&expected)
            .map(|(a, b)| (a - b).abs())
            .sum();
        error += difference / expected.iter().sum::<f32>();
        count += 1.0;
    }
    error / count
}

#[test]
fn distance_fields_show_the_glyphs() {
    for (family, text) in [
        ("Sans", "AGMRWagkx&@#%38"),
        // Its contours overlap.
        ("Variable", "AGMRWagkx&@#%38"),
        ("TC", "永龍鬱國書，"),
    ] {
        let plain = error_of(DistanceFieldKind::Sdf, family, text);
        let separate = error_of(DistanceFieldKind::Msdf, family, text);
        println!("{family}: {plain} {separate}");
        assert!(plain < 0.1 && separate < plain);
    }
}

#[test]
fn distance_fields_leave_out_what_has_no_outline() {
    let mut fonts = library();
    let field = DistanceField {
        kind: DistanceFieldKind::Msdf,
        range: 10.0,
    };
    let options = DynamicFontOptions {
        distance_field: Some(field),
        ..DynamicFontOptions::default()
    };
    let style = TextStyle {
        font_family: vec!["Rpixi Test Sans".to_owned(), "Rpixi Test Emoji".to_owned()],
        font_size: 20.0,
        drop_shadow: Some(DropShadow::default()),
        stroke: Some(StrokeStyle {
            width: 3.0,
            ..StrokeStyle::default()
        }),
        ..TextStyle::default()
    };
    let mut font = DynamicBitmapFont::for_all_sizes(&mut fonts, &style, options).unwrap();
    let cells = font.ensure_characters(&mut fonts, "A😀").unwrap();
    assert!(cells[0].distance_field(&mut fonts, field).is_some());
    assert!(cells[1].distance_field(&mut fonts, field).is_none());
    // Half of the range and a pixel, without stroke and shadow.
    assert_eq!(font.face().glyphs()[0].x_offset, -6.0);
    assert_eq!(font.face().metrics().distance_field, Some(field));
    // 3 pixels of the screen for each of the range at a text size of 30.
    assert_eq!(font.face().screen_distance(30.0, 1.0), 3.0);
}

#[test]
fn odd_ranges_are_harmless() {
    let mut fonts = library();
    for range in [0.0, -1.0, f32::NAN, f32::INFINITY, 1e30, 1e-30] {
        let field = DistanceField {
            kind: DistanceFieldKind::Msdf,
            range,
        };
        let options = DynamicFontOptions {
            distance_field: Some(field),
            ..DynamicFontOptions::default()
        };
        let style = TextStyle::default();
        let mut font = DynamicBitmapFont::for_all_sizes(&mut fonts, &style, options).unwrap();
        for cell in font.ensure_characters(&mut fonts, "A b").unwrap() {
            if cell.width <= 1024 && cell.height <= 1024 {
                cell.distance_field(&mut fonts, field);
            }
        }
    }
}

//! Fonts whose letters change with the font size. The numbers are from Chrome 159, which sets the axis `opsz` to the font
//! size in CSS pixels. Their axes go from 14 to 32 ("Sized") and from 8 to 144 ("Optical"), with the default at 14.

use std::collections::HashSet;

use rpixi_text::font::{FontDescriptor, FontLibrary};
use rpixi_text::layout::{TextLayout, layout_text, measure_advance};
use rpixi_text::raster::{GlyphKey, rasterize};
use rpixi_text::style::{FontVariant, StrokeStyle, TextStyle};

fn library() -> FontLibrary {
    let mut fonts = FontLibrary::new();
    for name in ["Sans", "Hebrew", "Sized", "Optical"] {
        let directory = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fonts");
        let data = std::fs::read(directory.join(format!("RpixiTest{name}.ttf"))).unwrap();
        fonts.add(data, &FontDescriptor::default()).unwrap();
    }
    fonts
}

fn style(families: &[&str], font_size: f32) -> TextStyle {
    TextStyle {
        font_family: families
            .iter()
            .map(|name| format!("Rpixi Test {name}"))
            .collect(),
        font_size,
        ..TextStyle::default()
    }
}

fn bold(style: TextStyle) -> TextStyle {
    TextStyle {
        font_weight: 700,
        ..style
    }
}

fn small_caps(style: TextStyle) -> TextStyle {
    TextStyle {
        font_variant: FontVariant::SmallCaps,
        ..style
    }
}

fn assert_near(actual: f32, expected: f32, what: &str) {
    let tolerance = 1e-4 + expected.abs() * 2e-6;
    assert!(
        (actual - expected).abs() < tolerance,
        "{what}: {actual}, not {expected}"
    );
}

fn keys(layout: &TextLayout, resolution: f32) -> Vec<GlyphKey> {
    layout.draws(resolution).map(|draw| draw.key).collect()
}

/// Sizes outside of the axis have the letters of its ends. Small capitals are smaller, but still those of the font size.
#[test]
fn letters_are_those_of_the_font_size() {
    let mut fonts = library();
    // Font size, width with a weight of 400 and of 700 and with small capitals, ascent, descent.
    for (family, numbers) in [
        (
            "Sized",
            [
                [6.0, 33.542, 34.9166, 29.752, 5.9824, 1.4063],
                [8.0, 44.7227, 46.5555, 43.3408, 7.9766, 1.875],
                [13.5, 75.4695, 78.5626, 66.9419, 13.4604, 3.1641],
                [14.0, 78.2646, 81.4723, 73.0928, 13.959, 3.2813],
                [17.3, 94.7714, 99.2311, 87.4742, 17.2393, 4.0523],
                [20.0, 107.842, 113.472, 101.0101, 19.9512, 4.6875],
                [26.9, 138.9144, 148.1073, 133.9267, 26.8343, 6.3047],
                [32.0, 159.8594, 172.2197, 153.6416, 31.9375, 7.5],
                [33.0, 164.855, 177.6016, 160.0864, 32.9355, 7.7344],
                [100.0, 499.5605, 538.1869, 486.7041, 99.8047, 23.4375],
                [144.0, 719.3672, 774.9891, 701.9058, 143.7188, 33.75],
                [200.0, 999.1211, 1076.3738, 973.4082, 199.6094, 46.875],
            ],
        ),
        (
            "Optical",
            [
                [6.0, 31.8516, 33.6145, 28.2744, 6.2725, 1.2188],
                [8.0, 42.4688, 44.8194, 41.2568, 8.3633, 1.625],
                [13.5, 66.844, 71.7063, 60.8317, 13.6121, 2.7422],
                [14.0, 68.8652, 73.992, 66.2061, 14.0684, 2.8438],
                [17.3, 83.896, 91.0324, 78.6483, 17.366, 3.5294],
                [20.0, 95.9554, 104.9716, 90.2938, 20.0879, 4.0991],
                [26.9, 125.3104, 140.0559, 117.863, 26.9919, 5.5702],
                [32.0, 145.7727, 165.6149, 133.555, 32.0938, 6.676],
                [33.0, 149.6601, 170.5891, 138.3874, 33.0967, 6.8947],
                [100.0, 405.1407, 502.3436, 364.138, 100.0488, 21.6255],
                [144.0, 578.25, 721.8205, 519.1084, 144.0703, 31.2188],
                [200.0, 803.125, 1002.5285, 719.9023, 200.0977, 43.3594],
            ],
        ),
    ] {
        for [size, regular, heavy, small, ascent, descent] in numbers {
            let what = format!("{family} {size}");
            let style = style(&[family], size);
            for (style, expected) in [
                (style.clone(), regular),
                (bold(style.clone()), heavy),
                (small_caps(style.clone()), small),
            ] {
                let width = measure_advance(&mut fonts, "Ty xe/office", &style).unwrap();
                assert_near(width, expected, &what);
            }
            let metrics = layout_text(&mut fonts, "x", &style).unwrap().font_metrics;
            assert_near(metrics.ascent, ascent, &what);
            assert_near(metrics.descent, descent, &what);
        }
    }
}

/// The first font has no such axis, and the second one only some of the letters.
#[test]
fn fonts_for_missing_letters_follow_the_font_size() {
    let mut fonts = library();
    for (size, expected) in [(14.0, 47.0345), (20.0, 66.8254), (48.0, 157.2878)] {
        let style = style(&["Hebrew", "Optical"], size);
        let width = measure_advance(&mut fonts, "שלום Ty", &style).unwrap();
        assert_near(width, expected, "both fonts");
    }
}

#[test]
fn glyphs_are_shared_if_they_look_the_same() {
    let mut fonts = library();
    let mut keys_at = |family, size, resolution| {
        let layout = layout_text(&mut fonts, "office", &style(&[family], size)).unwrap();
        keys(&layout, resolution)
    };
    // Both are as large on the screen, but the letters of a smaller font size are wider and heavier.
    assert_eq!(keys_at("Sans", 20.0, 2.0), keys_at("Sans", 40.0, 1.0));
    assert_ne!(keys_at("Optical", 20.0, 2.0), keys_at("Optical", 40.0, 1.0));
    // Both sizes are above the axis.
    assert_eq!(keys_at("Sized", 40.0, 2.0), keys_at("Sized", 80.0, 1.0));
}

#[test]
fn images_differ_by_font_size() {
    let mut fonts = library();
    let mut image = |size: f32| {
        let layout = layout_text(&mut fonts, "o", &style(&["Optical"], size)).unwrap();
        rasterize(&mut fonts, &keys(&layout, 144.0 / size)[0]).unwrap()
    };
    let (small, medium, large) = (image(8.0), image(14.0), image(144.0));
    // All are drawn at 144 px.
    assert!(small.width > medium.width && medium.width > large.width);
    let ink = |image: &rpixi_text::raster::GlyphImage| {
        image
            .data
            .iter()
            .map(|value| f32::from(*value))
            .sum::<f32>()
    };
    assert!(ink(&small) != ink(&medium) && ink(&medium) != ink(&large));
}

/// Words, outlines and plans of one size must not be used for another one.
#[test]
fn texts_can_change_their_size() {
    let mut reused = library();
    let mut layout = TextLayout::default();
    let mut seen = HashSet::new();
    let sizes = [20.0, 9.0, 48.0, 14.0, 20.0, 300.0, 9.0, 17.3];
    for (round, size) in sizes.into_iter().cycle().take(40).enumerate() {
        let families = [
            ["Sized", "Hebrew"],
            ["Hebrew", "Optical"],
            ["Sans", "Optical"],
        ];
        for families in families {
            let style = TextStyle {
                stroke: (round % 3 == 0).then(StrokeStyle::default),
                ..style(&families, size)
            };
            let text = "Ty שלום xe/office é";
            layout.update(&mut reused, text, &style).unwrap();
            let fresh = layout_text(&mut library(), text, &style).unwrap();
            assert_eq!(layout.lines, fresh.lines);
            assert_eq!((layout.width, layout.height), (fresh.width, fresh.height));
            let positions = |layout: &TextLayout| -> Vec<(u16, f32, f32)> {
                let glyphs = layout.glyphs.iter();
                glyphs
                    .map(|glyph| (glyph.glyph_id, glyph.x, glyph.y))
                    .collect()
            };
            assert_eq!(positions(&layout), positions(&fresh));
            seen.extend(keys(&layout, 1.0));
        }
    }
    assert!(seen.len() > 50);
}

/// "Optical" has the dots, but no "ö". It is made from both, although "Sans" has the letter.
#[test]
fn composed_letters_need_only_their_parts() {
    let mut fonts = library();
    let style = style(&["Optical", "Sans"], 20.0);
    // The first font cannot compose the last letter.
    for (text, expected) in [
        ("ö", 11.0411),
        ("o\u{308}", 11.0411),
        ("Ö", 13.8897),
        ("ñ", 12.36),
    ] {
        let width = measure_advance(&mut fonts, text, &style).unwrap();
        assert_near(width, expected, text);
    }
}

/// One of the letters that PixiJS measures for that is a "q", which is the lowest one if it is no capital.
#[test]
fn the_extent_of_small_capitals_has_no_small_letters() {
    let mut fonts = library();
    for (size, descent, of_capitals) in [(20.0, 4.0991, 4.0625), (60.0, 12.7771, 12.1875)] {
        let style = style(&["Optical"], size);
        for (style, expected) in [(small_caps(style.clone()), of_capitals), (style, descent)] {
            for _ in 0..2 {
                let layout = layout_text(&mut fonts, "x", &style).unwrap();
                assert_near(layout.font_metrics.descent, expected, "descent");
                assert_near(layout.lines[0].descent, expected, "descent of the line");
            }
        }
    }
}

/// The marks are glyphs of their own, because the fonts have no such letters.
#[test]
fn letters_with_marks_are_kerned() {
    let mut fonts = library();
    for (families, weight, text, expected) in [
        // Shaping leaves out fractions of the kerning.
        (
            &["Optical"][..],
            700,
            "A\u{301}V\u{301}A\u{301}V\u{301}",
            231.189,
        ),
        (&["Optical"], 700, "AV\u{308}A", 175.645),
        // The first font has the "T" and an "o", but not this mark.
        (&["Optical", "Sans"], 400, "To\u{302}", 103.1884),
        (&["Optical", "Sans"], 700, "To\u{302}", 109.7964),
        // The "F" is closer to the "Å" of its font than to the "A". Only the last mark is missing.
        (&["Optical", "Sans"], 400, "FA\u{30A}\u{303}", 96.2379),
        (&["Optical", "Sans"], 700, "FA\u{30A}\u{303}", 104.2109),
        // The first letter is from the second font, which does not get to see the other one.
        (&["Optical", "Sans"], 400, "\u{C0}V\u{308}", 113.231),
        (&["Optical", "Sans"], 700, "\u{C0}V\u{308}", 123.2898),
        (&["Optical", "Sans"], 400, "V\u{303}A\u{301}", 109.8386),
    ] {
        let style = TextStyle {
            font_weight: weight,
            ..style(families, 100.0)
        };
        let width = measure_advance(&mut fonts, text, &style).unwrap();
        assert_near(width, expected, &format!("{text} {weight}"));
    }
}

/// The weight is between two coordinates of the font. Chrome kerns at the upper one, but has the letters of the lower one.
#[test]
fn kerning_has_coordinates_of_its_own() {
    let mut fonts = library();
    let style = bold(style(&["Optical"], 100.0));
    for (text, expected) in [("r", 37.8736), ("/", 34.1726), ("r/", 66.3607)] {
        let width = measure_advance(&mut fonts, text, &style).unwrap();
        assert_near(width, expected, text);
    }
}

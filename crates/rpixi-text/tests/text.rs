//! Fonts, layout and glyph images, using the fonts in `tests/fonts`.

use std::collections::HashSet;
use std::rc::Rc;

use rpixi_text::TextError;
use rpixi_text::font::{FontDescriptor, FontLibrary};
use rpixi_text::layout::{TextLayout, layout_text, measure_advance};
use rpixi_text::raster::{GlyphContent, GlyphImage, MAX_GLYPH_SIZE, rasterize};
use rpixi_text::style::{
    FontStyle, FontVariant, LineBreak, LineJoin, StrokeStyle, TagStyle, TextAlign, TextBaseline,
    TextStyle,
};

fn font_file(name: &str) -> Vec<u8> {
    let directory = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fonts");
    let extension = if name == "TC" { "otf" } else { "ttf" };
    std::fs::read(directory.join(format!("RpixiTest{name}.{extension}"))).unwrap()
}

fn library(names: &[&str]) -> FontLibrary {
    let mut fonts = FontLibrary::new();
    for name in names {
        fonts
            .add(font_file(name), &FontDescriptor::default())
            .unwrap();
    }
    fonts
}

fn style(families: &[&str]) -> TextStyle {
    TextStyle {
        font_family: families
            .iter()
            .map(|name| format!("Rpixi Test {name}"))
            .collect(),
        font_size: 20.0,
        ..TextStyle::default()
    }
}

fn wrapped(families: &[&str], width: f32) -> TextStyle {
    TextStyle {
        word_wrap: true,
        word_wrap_width: width,
        line_break: LineBreak::Unicode,
        ..style(families)
    }
}

fn lines(layout: &TextLayout) -> Vec<&str> {
    layout
        .lines
        .iter()
        .map(|line| layout.line_text(line))
        .collect()
}

fn stroke(width: f32, join: LineJoin) -> StrokeStyle {
    StrokeStyle {
        width,
        join,
        ..StrokeStyle::default()
    }
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.01
}

fn images(fonts: &mut FontLibrary, text: &str, style: &TextStyle) -> Vec<Option<GlyphImage>> {
    let layout = layout_text(fonts, text, style).unwrap();
    layout
        .glyphs
        .iter()
        .map(|glyph| {
            let key = glyph.raster(style.font_size, 1.0, style.stroke.as_ref()).0;
            rasterize(fonts, &key)
        })
        .collect()
}

#[test]
fn unusable_fonts_are_errors() {
    let mut fonts = FontLibrary::new();
    let mut add = |data: &[u8]| fonts.add(data.to_vec(), &FontDescriptor::default());
    assert!(matches!(add(b""), Err(TextError::InvalidFont)));
    assert!(matches!(add(b"not a font"), Err(TextError::InvalidFont)));
    assert!(matches!(
        add(b"wOF2...."),
        Err(TextError::CompressedFont("WOFF2"))
    ));
    assert!(matches!(
        add(b"wOFF...."),
        Err(TextError::CompressedFont("WOFF"))
    ));

    let result = layout_text(&mut fonts, "text", &TextStyle::default());
    assert!(matches!(result, Err(TextError::NoFonts)));
}

#[test]
fn unknown_families_fall_back_to_a_loaded_font() {
    let mut fonts = library(&["Sans"]);
    let layout = layout_text(&mut fonts, "text", &TextStyle::default()).unwrap();
    assert_eq!(layout.glyphs.len(), 4);
    assert!(layout.glyphs.iter().all(|glyph| glyph.glyph_id != 0));
}

#[test]
fn descriptor_overrides_the_names_in_the_file() {
    let mut fonts = FontLibrary::new();
    let mut add = |name: &str, weight| {
        let descriptor = FontDescriptor {
            family: Some("Game".to_owned()),
            weight: Some(weight),
            style: None,
        };
        fonts.add(font_file(name), &descriptor).unwrap()[0]
    };
    let regular = add("Sans", 400);
    let bold = add("Sans", 700);

    for (font_weight, expected) in [(400, regular), (500, regular), (600, bold), (900, bold)] {
        let style = TextStyle {
            font_family: vec!["\"game\"".to_owned()],
            font_weight,
            ..TextStyle::default()
        };
        let layout = layout_text(&mut fonts, "A", &style).unwrap();
        assert_eq!(layout.glyphs[0].face, expected, "{font_weight}");
        assert!(!layout.glyphs[0].synthetic_bold);
    }

    fonts.remove(bold);
    let style = TextStyle {
        font_family: vec!["Game".to_owned()],
        font_weight: 700,
        font_style: FontStyle::Italic,
        ..TextStyle::default()
    };
    let layout = layout_text(&mut fonts, "A", &style).unwrap();
    assert_eq!(layout.glyphs[0].face, regular);
    assert!(layout.glyphs[0].synthetic_bold && layout.glyphs[0].synthetic_italic);
}

/// Like Chrome with the descriptor that PixiJS gives to loaded fonts.
#[test]
fn a_weight_in_the_descriptor_also_limits_variable_fonts() {
    let mut fonts = FontLibrary::new();
    let mut add = |family: &str, weight| {
        let descriptor = FontDescriptor {
            family: Some(family.to_owned()),
            weight,
            style: None,
        };
        fonts.add(font_file("Variable"), &descriptor).unwrap();
    };
    add("Whole", None);
    add("Regular", Some(400));
    add("Bold", Some(700));
    let mut glyph = |family: &str, font_weight| {
        let style = TextStyle {
            font_family: vec![family.to_owned()],
            font_weight,
            ..TextStyle::default()
        };
        let layout = layout_text(&mut fonts, "n", &style).unwrap();
        (layout.width, layout.glyphs[0].synthetic_bold)
    };
    let (regular, bold) = (glyph("Whole", 400), glyph("Whole", 700));
    assert!(regular.0 < bold.0 && !bold.1);
    assert_eq!(glyph("Regular", 400), regular);
    assert_eq!(glyph("Regular", 700), (regular.0, true));
    assert_eq!(glyph("Bold", 400), bold);
    assert_eq!(glyph("Bold", 900), bold);
}

#[test]
fn removing_a_font_changes_nothing_for_the_others() {
    let mut fonts = library(&["Sans", "TC"]);
    let removed = fonts.add(font_file("Emoji"), &FontDescriptor::default());
    let removed = removed.unwrap()[0];
    fonts
        .add(font_file("Variable"), &FontDescriptor::default())
        .unwrap();
    let style = style(&["Sans", "TC", "Emoji", "Variable"]);
    let texts = ["Text 中文", "中A"];
    let before = texts.map(|text| layout_text(&mut fonts, text, &style).unwrap());
    let emoji = layout_text(&mut fonts, "😀", &style).unwrap();
    assert_eq!(emoji.glyphs[0].face, removed);
    let draw = |fonts: &mut FontLibrary, layout: &TextLayout| {
        let glyphs = layout.glyphs.iter();
        let keys = glyphs.map(|glyph| glyph.raster(style.font_size, 1.0, style.stroke.as_ref()).0);
        keys.map(|key| rasterize(fonts, &key)).collect::<Vec<_>>()
    };
    // Only one of them is drawn before, so that the other one comes from the font and not from a cache.
    let image = draw(&mut fonts, &before[0]);
    assert!(image.iter().any(Option::is_some));

    fonts.remove(removed);
    assert_eq!(draw(&mut fonts, &before[0]), image);
    let mut fresh = library(&["Sans", "TC"]);
    let expected = layout_text(&mut fresh, texts[1], &style).unwrap();
    assert_eq!(draw(&mut fonts, &before[1]), draw(&mut fresh, &expected));
    for (text, before) in texts.iter().zip(&before) {
        let after = layout_text(&mut fonts, text, &style).unwrap();
        assert_eq!(
            (&after.lines, &after.glyphs),
            (&before.lines, &before.glyphs)
        );
    }
    assert_eq!(draw(&mut fonts, &emoji), [None]);
}

#[test]
fn each_character_uses_the_first_family_that_has_it() {
    let mut fonts = library(&["Emoji", "TC", "Sans"]);
    let style = style(&["Sans", "TC", "Emoji"]);
    let layout = layout_text(&mut fonts, "a中😀1❤\u{FE0F}", &style).unwrap();
    let faces: Vec<_> = layout.glyphs.iter().map(|glyph| glyph.face).collect();
    let [sans, cjk, emoji] = [faces[0], faces[1], faces[2]];
    assert_eq!(HashSet::from([sans, cjk, emoji]).len(), 3);
    assert_eq!(faces, [sans, cjk, emoji, sans, emoji]);
}

#[test]
fn variable_fonts_use_the_requested_weight() {
    let mut fonts = library(&["Variable"]);
    let mut width = |font_weight| {
        let style = TextStyle {
            font_weight,
            ..style(&["Variable"])
        };
        let layout = layout_text(&mut fonts, "Weight", &style).unwrap();
        assert!(!layout.glyphs[0].synthetic_bold);
        layout.width
    };
    assert!(width(400) < width(650) && width(650) < width(900));
}

/// Chrome rounds the coordinate of a weight in its own way. One step makes a "W" of this size 0.012 px wider.
#[test]
fn weights_have_the_coordinates_of_chrome() {
    let mut fonts = library(&["Variable"]);
    for (font_weight, expected) in [
        (401, 2018.3505),
        (403, 2019.0635),
        (450, 2035.8132),
        (650, 2107.1025),
        (700, 2124.9155),
        // Shaping rounds these two up, but not at the coordinate of Chrome.
        (722, 2134.499),
        (880, 2206.4893),
        (803, 2169.908),
        (899, 2215.5166),
    ] {
        let style = TextStyle {
            font_weight,
            font_size: 2048.0,
            ..style(&["Variable"])
        };
        let width = layout_text(&mut fonts, "W", &style).unwrap().width;
        assert!((width - expected).abs() < 0.002, "{font_weight}: {width}");
    }
}

/// Measured in Chrome 159. Shaping rounds the spaces, which it makes from the ordinary one, and cosmic-text does not kern
/// where a line could end or where the font changes.
#[test]
fn words_have_the_widths_of_chrome() {
    let mut fonts = library(&["Variable", "Sans", "TC", "Hebrew"]);
    let mut width = |families: &[&str], font_weight, text| {
        let style = TextStyle {
            font_size: 100.0,
            font_weight,
            ..style(families)
        };
        measure_advance(&mut fonts, text, &style).unwrap()
    };
    for (text, expected) in [
        ("\u{2003}", 100.0),
        ("\u{2004}", 33.3333),
        ("\u{2009}", 20.0),
        ("\u{205F}", 22.2222),
        ("\u{202F}", 11.8477),
        ("\u{2007}", 67.41),
        ("\u{2008}", 33.3963),
        ("T-", 108.3418),
        ("-T", 105.8895),
        ("/A", 111.0514),
        ("7/", 96.9773),
        ("T-shirt", 333.0355),
        ("V.\u{A0}A", 193.7395),
        // The second font has the tilde, the third one the ideograph.
        ("Tn\u{303}", 122.9015),
        ("\u{4E2D}7.5", 253.0924),
        ("\u{4E2D}7:30", 323.4897),
        ("\u{4E2D}17.5", 296.2183),
        ("\u{4E2D}+7.", 244.067),
        ("\u{4E2D}A7.", 253.7065),
    ] {
        let width = width(&["Variable", "Sans", "TC"], 700, text);
        assert!(near(width, expected), "{text:?}: {width}");
    }
    // What is next to each other may belong to different places, or run in different directions.
    for (text, expected) in [
        ("\u{5D1}-7", 159.1345),
        ("\u{5D0} 7-\u{5D1}", 243.4299),
        ("x 10,\u{5D0} \u{5D1}-10", 518.5552),
        ("\u{5D0}.a\u{5D1}-10", 363.5699),
        ("\u{5D0}+\\\u{5D1}", 221.5058),
        ("\u{5D0} 7o\u{303}", 202.9429),
    ] {
        let width = width(&["Variable", "Sans", "Hebrew"], 700, text);
        assert!(near(width, expected), "{text:?}: {width}");
    }
    for (families, text, expected) in [
        (&["Hebrew"][..], "\u{2004}", 33.3333),
        (&["Sans"], "T-", 83.8),
        (&["Sans"], "T\u{2013}", 101.6),
        (&["Sans"], "\u{2013}Ty", 150.6),
        (&["Sans", "Hebrew"], "\u{5D0}\u{2013}Ty", 211.2),
    ] {
        let width = width(families, 400, text);
        assert!(near(width, expected), "{text:?}: {width}");
    }
}

/// Long words are shaped in pieces.
#[test]
fn long_words_are_kerned_everywhere() {
    let mut fonts = library(&["Sans"]);
    let layout = layout_text(&mut fonts, &"AV".repeat(5000), &style(&["Sans"])).unwrap();
    let pairs = layout
        .glyphs
        .chunks(2)
        .map(|pair| [pair[0].advance, pair[1].advance]);
    let pairs: Vec<[f32; 2]> = pairs.take(4999).collect();
    assert!(pairs.iter().all(|pair| *pair == pairs[0]));
}

/// Chrome draws 17.3 px at 17.29 px, because the nearest `f32` is smaller than 17.3.
#[test]
fn font_sizes_are_cut_off_like_in_chrome() {
    let mut fonts = library(&["Sans"]);
    for (font_size, is_small, expected) in [
        (17.3, false, 51.2994),
        (20.999, false, 62.2773),
        (14.1, false, 41.8346),
        // Small capitals have a whole number of pixels, but the capital at the beginning does not.
        (17.3, true, 48.173),
    ] {
        let style = TextStyle {
            font_size,
            font_variant: if is_small {
                FontVariant::SmallCaps
            } else {
                FontVariant::Normal
            },
            ..style(&["Sans"])
        };
        let width = measure_advance(&mut fonts, "T-shirt", &style).unwrap();
        assert!((width - expected).abs() < 3e-4, "{font_size}: {width}");

        // What is drawn has the same size.
        let layout = layout_text(
            &mut fonts,
            "T",
            &TextStyle {
                font_size: 17.3,
                ..style
            },
        )
        .unwrap();
        let cut = TextStyle {
            font_size: 17.29001,
            ..layout.base_style().unwrap().clone()
        };
        let same = layout_text(&mut fonts, "T", &cut).unwrap();
        let key = |layout: &TextLayout| layout.draws(1.0).next().unwrap().key;
        assert_eq!(key(&layout), key(&same));
    }
}

/// How far letters move down, compared with the alphabetic baseline. Chrome rounds where the em box begins, and also how
/// high it is.
#[test]
fn the_em_box_is_rounded_as_in_chrome() {
    use TextBaseline::{Bottom, Middle};
    let mut fonts = library(&["Sans", "TC"]);
    for (family, baseline, font_size, expected) in [
        ("Sans", Middle, 80.93, 23.046875),
        ("Sans", Middle, 74.35, 21.1875),
        ("Sans", Middle, 33.37, 9.5),
        ("Sans", Bottom, 9.1, -1.953125),
        ("Sans", Bottom, 33.46, -7.1875),
        ("TC", Middle, 78.82, 29.953125),
        ("TC", Middle, 50.79, 19.289_063),
        ("TC", Bottom, 23.18, -2.796875),
        ("TC", Bottom, 13.68, -1.65625),
    ] {
        let mut y = |text_baseline| {
            let style = TextStyle {
                font_size,
                text_baseline,
                ..style(&[family])
            };
            layout_text(&mut fonts, "H", &style).unwrap().glyphs[0].y
        };
        let moved = y(baseline) - y(TextBaseline::Alphabetic);
        assert!(
            (moved - expected).abs() < 1e-4,
            "{family} {baseline:?} {font_size}: {moved}"
        );
    }
}

#[test]
fn sizes_follow_the_pixi_formulas() {
    let mut fonts = library(&["Sans"]);
    let base = style(&["Sans"]);
    let plain = layout_text(&mut fonts, "one\ntwo", &base).unwrap();
    let font_size = plain.font_metrics.font_size;
    assert!(near(
        plain.font_metrics.ascent + plain.font_metrics.descent,
        font_size
    ));
    assert!(near(plain.height, font_size * 2.0));
    assert!(near(plain.lines[0].baseline, plain.font_metrics.ascent));

    let styled = TextStyle {
        line_height: 50.0,
        leading: 6.0,
        stroke: Some(stroke(4.0, LineJoin::Miter)),
        ..base
    };
    let layout = layout_text(&mut fonts, "one\ntwo", &styled).unwrap();
    assert!(near(layout.width, plain.width + 4.0));
    assert!(near(layout.height, 50.0 + 56.0));
    assert!(near(
        layout.lines[1].baseline - layout.lines[0].baseline,
        56.0
    ));
    assert!(near(layout.lines[0].x, 2.0));
}

#[test]
fn alignment_is_relative_to_the_widest_line() {
    let mut fonts = library(&["TC"]);
    let mut offsets = |align| {
        let style = TextStyle {
            align,
            ..style(&["TC"])
        };
        let layout = layout_text(&mut fonts, "中文字\n中", &style).unwrap();
        assert!(near(layout.max_line_width, 60.0));
        layout.lines.iter().map(|line| line.x).collect::<Vec<_>>()
    };
    assert_eq!(offsets(TextAlign::Left), [0.0, 0.0]);
    assert_eq!(offsets(TextAlign::Center), [0.0, 20.0]);
    assert_eq!(offsets(TextAlign::Right), [0.0, 40.0]);
}

#[test]
fn justify_widens_spaces_except_on_the_last_line() {
    let mut fonts = library(&["TC"]);
    let style = TextStyle {
        align: TextAlign::Justify,
        ..wrapped(&["TC"], 100.0)
    };
    let layout = layout_text(&mut fonts, "中文 中 文字中文 文 字", &style).unwrap();
    assert_eq!(lines(&layout), ["中文 中 文", "字中文 文", "字"]);
    let end = |line: usize| {
        let glyph = &layout.glyphs[layout.lines[line].glyphs.end - 1];
        glyph.x + glyph.advance
    };
    assert!(near(end(0), layout.max_line_width));
    assert!(near(end(1), layout.max_line_width));
    assert!(near(end(2), 20.0));
}

#[test]
fn letter_spacing_goes_between_clusters_and_disables_ligatures() {
    let mut fonts = library(&["Sans", "Emoji"]);
    let base = style(&["Sans", "Emoji"]);
    let spaced = TextStyle {
        letter_spacing: 5.0,
        ..base.clone()
    };
    for (text, gaps) in [
        ("abc", 2.0),
        ("e\u{301}a", 1.0),
        ("👨\u{200D}👩\u{200D}👧a", 1.0),
    ] {
        let plain = layout_text(&mut fonts, text, &base).unwrap();
        let layout = layout_text(&mut fonts, text, &spaced).unwrap();
        assert!(near(layout.width - plain.width, gaps * 5.0), "{text}");
        let last = layout.glyphs.last().unwrap().x - plain.glyphs.last().unwrap().x;
        assert!(near(last, gaps * 5.0), "{text}");
    }
}

#[test]
fn the_chinese_font_has_every_listed_character() {
    let mut fonts = library(&["TC"]);
    let listed = include_str!("fonts/characters-tc.txt");
    let layout = layout_text(&mut fonts, listed, &style(&["TC"])).unwrap();
    for line in &layout.lines {
        for glyph in &layout.glyphs[line.glyphs.clone()] {
            assert!(
                glyph.glyph_id != 0,
                "{}",
                &layout.text[glyph.cluster.clone()]
            );
        }
    }
}

#[test]
fn chinese_glyphs_fit_the_line_height() {
    let mut fonts = library(&["TC"]);
    let text = "龘鷹酬鬱籲龜鑿灣國一，。「」（）";
    let layout = layout_text(&mut fonts, text, &style(&["TC"])).unwrap();
    for glyph in &layout.glyphs {
        let (key, _, y) = glyph.raster(20.0, 1.0, None);
        let image = rasterize(&mut fonts, &key).unwrap();
        let (top, bottom) = (y + image.top, y + image.top + image.height as i32);
        assert!(
            top >= 0 && bottom <= layout.height.ceil() as i32,
            "{top} {bottom}"
        );
        assert_eq!(glyph.advance, 20.0);
    }
}

#[test]
fn chinese_paragraph_wraps_within_the_width() {
    let mut fonts = library(&["Sans", "TC"]);
    let text =
        "玩家完成每日任務後，即可獲得「黃金寶箱」一個（每日限領三次）；活動期間登入再送 100 枚！";
    for width in [60.0, 100.0, 170.0, 333.0] {
        let layout = layout_text(&mut fonts, text, &wrapped(&["Sans", "TC"], width)).unwrap();
        assert!(layout.lines.len() > 2);
        assert!(layout.width <= width, "{} > {width}", layout.width);
        assert!(layout.glyphs.iter().all(|glyph| glyph.glyph_id != 0));
        let joined: String = lines(&layout).concat();
        assert_eq!(joined.replace(' ', ""), text.replace(' ', ""));
    }
}

#[test]
fn bidirectional_text_is_reordered() {
    let mut fonts = library(&["Hebrew", "Sans"]);
    let text = "ab \u{5D0}\u{5D1}";
    let layout = layout_text(&mut fonts, text, &style(&["Sans", "Hebrew"])).unwrap();
    let position = |start| {
        let glyph = layout
            .glyphs
            .iter()
            .find(|glyph| glyph.cluster.start == start);
        glyph.unwrap().x
    };
    assert!(position(0) < position(1));
    // Alef comes first in the text and sits to the right of bet.
    assert!(position(3) > position(5));
}

#[test]
fn strings_that_make_cosmic_text_panic_are_handled() {
    let mut fonts = library(&["Hebrew", "Sans"]);
    for separator in [
        "\u{2029}", "\u{2028}", "\u{85}", "\u{1C}", "\u{1D}", "\u{1E}", "\u{0}",
    ] {
        let text = format!("\u{5D0}{separator}abc{separator}\u{5D1}");
        for style in [style(&["Sans"]), wrapped(&["Sans"], 10.0)] {
            layout_text(&mut fonts, &text, &style).unwrap();
        }
    }
}

#[test]
fn stroke_surrounds_the_fill() {
    let mut fonts = library(&["Sans"]);
    let fill = images(&mut fonts, "H", &style(&["Sans"]))
        .remove(0)
        .unwrap();
    let stroked = TextStyle {
        stroke: Some(stroke(4.0, LineJoin::Miter)),
        ..style(&["Sans"])
    };
    let stroke = images(&mut fonts, "H", &stroked).remove(0).unwrap();
    assert_eq!(fill.content, GlyphContent::Mask);
    assert_eq!(fill.data.len(), (fill.width * fill.height) as usize);
    assert!(fill.data.contains(&255));
    assert!((2..=3).contains(&(fill.left - stroke.left)));
    assert!((2..=3).contains(&(fill.top - stroke.top)));
    assert!((4..=5).contains(&(stroke.width - fill.width)));
    // The top row of a letter lies above the baseline.
    assert!(fill.top < 0 && fill.top + fill.height as i32 >= 0);
}

/// The hole of "A" has corners of less than 90 degrees, whose miters are longer than 1.5 times the width.
#[test]
fn sharp_corners_get_miters_up_to_the_limit() {
    let mut fonts = library(&["Sans"]);
    let mut covered = |join, miter_limit| {
        let style = TextStyle {
            font_size: 64.0,
            stroke: Some(StrokeStyle {
                miter_limit,
                ..stroke(4.0, join)
            }),
            ..style(&["Sans"])
        };
        let image = images(&mut fonts, "A", &style).remove(0).unwrap();
        image
            .data
            .iter()
            .map(|value| u32::from(*value))
            .sum::<u32>()
    };
    let bevel = covered(LineJoin::Bevel, 10.0);
    assert_eq!(covered(LineJoin::Miter, 1.0), bevel);
    let right_angles = covered(LineJoin::Miter, 1.5);
    assert!(right_angles > bevel);
    assert!(covered(LineJoin::Miter, 10.0) > right_angles + 255);
}

/// The edges of "W" are short at 8 pixels, but have the same angles.
#[test]
fn small_strokes_have_the_shape_of_large_ones() {
    let mut fonts = library(&["Sans"]);
    let mut extent = |scale: f32| {
        let style = TextStyle {
            font_size: 8.0 * scale,
            stroke: Some(stroke(7.0 * scale, LineJoin::Miter)),
            ..style(&["Sans"])
        };
        let image = images(&mut fonts, "W", &style).remove(0).unwrap();
        [
            image.left,
            image.top,
            image.width as i32,
            image.height as i32,
        ]
        .map(|value| value as f32 / scale)
    };
    let (small, large) = (extent(1.0), extent(20.0));
    for (small, large) in small.iter().zip(large) {
        assert!((small - large).abs() < 2.0, "{small}, {large}");
    }
}

/// Shaping rounds advances and kerning in variable fonts. What is added for that must not move glyphs apart.
#[test]
fn glyphs_of_variable_fonts_touch_in_both_directions() {
    let mut fonts = library(&["Variable"]);
    let style = TextStyle {
        font_size: 2048.0,
        font_weight: 700,
        ..style(&["Variable"])
    };
    let mut glyphs_of = |text: &str| {
        let layout = layout_text(&mut fonts, text, &style).unwrap();
        let mut glyphs: Vec<(f32, f32)> = layout.glyphs.iter().map(|g| (g.x, g.advance)).collect();
        // The signs that change the direction take no room.
        glyphs.retain(|(_, advance)| *advance != 0.0);
        glyphs.sort_by(|a, b| a.0.total_cmp(&b.0));
        glyphs
    };
    for text in ["AVToyAVe", "\u{202E}AVToyAVe", "\u{200F}\u{202E}AVToyAVe"] {
        let glyphs = glyphs_of(text);
        assert_eq!(glyphs.len(), 8);
        assert_eq!(glyphs[0].0, 0.0);
        for pair in glyphs.windows(2) {
            let gap = pair[1].0 - pair[0].0 - pair[0].1;
            assert!(gap.abs() < 0.01, "{glyphs:?}");
        }
    }
}

#[test]
fn artificial_bold_grows_evenly() {
    let mut fonts = library(&["Sans"]);
    let plain = TextStyle {
        font_size: 128.0,
        ..style(&["Sans"])
    };
    let bold = TextStyle {
        font_weight: 700,
        ..plain.clone()
    };
    let thin = images(&mut fonts, "|", &plain).remove(0).unwrap();
    let thick = images(&mut fonts, "|", &bold).remove(0).unwrap();
    // By 1/64 em on every side, as in Chrome.
    assert_eq!((thin.left - thick.left, thin.top - thick.top), (2, 2));
    assert_eq!(
        (thick.width - thin.width, thick.height - thin.height),
        (4, 4)
    );
}

/// As Chrome does it, instead of a stroke around the bold outline.
#[test]
fn artificial_bold_strokes_are_wider() {
    let mut fonts = library(&["Sans"]);
    let mut draw = |font_weight, width| {
        let style = TextStyle {
            font_size: 128.0,
            font_weight,
            stroke: Some(stroke(width, LineJoin::Round)),
            ..style(&["Sans"])
        };
        images(&mut fonts, "A", &style).remove(0).unwrap()
    };
    assert_eq!(draw(700, 4.0), draw(400, 8.0));
}

#[test]
fn the_last_of_several_tags_with_the_same_name_counts() {
    let sized = |size| TagStyle {
        font_size: Some(size),
        ..TagStyle::default()
    };
    let style = TextStyle {
        tag_styles: Some(Rc::new(
            [10.0, 50.0].map(|size| ("a".to_owned(), sized(size))),
        )),
        ..style(&["Sans"])
    };
    let layout = layout_text(&mut library(&["Sans"]), "<a>x</a>", &style).unwrap();
    assert_eq!(layout.style(&layout.spans[0]).unwrap().font_size, 50.0);
    assert_eq!(style.tag_style("a").unwrap().font_size, Some(50.0));
}

#[test]
fn stroke_covers_the_edge_of_every_contour() {
    let mut fonts = library(&["Sans", "TC"]);
    let plain = TextStyle {
        font_size: 60.0,
        ..style(&["Sans", "TC"])
    };
    let stroked = TextStyle {
        stroke: Some(stroke(4.0, LineJoin::Round)),
        ..plain.clone()
    };
    for text in ["B", "8", "國", "龍"] {
        let fill = images(&mut fonts, text, &plain).remove(0).unwrap();
        let stroke = images(&mut fonts, text, &stroked).remove(0).unwrap();
        for (index, coverage) in fill.data.iter().enumerate() {
            let x = fill.left - stroke.left + (index as u32 % fill.width) as i32;
            let y = fill.top - stroke.top + (index as u32 / fill.width) as i32;
            if (1..255).contains(coverage) {
                let drawn = stroke.data[(y as u32 * stroke.width) as usize + x as usize];
                assert_eq!(drawn, 255, "{text} at {x}, {y}");
            }
        }
    }
}

#[test]
fn color_glyphs_are_premultiplied_images_also_as_strokes() {
    for family in ["Emoji", "EmojiBitmap"] {
        let mut fonts = library(&[family]);
        let name = if family == "Emoji" {
            "Emoji"
        } else {
            "Emoji Bitmap"
        };
        let mut style = style(&[name]);
        let image = images(&mut fonts, "😀", &style).remove(0).unwrap();
        assert_eq!(image.content, GlyphContent::Color);
        assert_eq!(image.data.len(), (image.width * image.height * 4) as usize);
        assert!((16..=24).contains(&image.width), "{}", image.width);
        let mut opaque = 0;
        for pixel in image.data.as_chunks::<4>().0 {
            assert!(pixel[..3].iter().all(|channel| *channel <= pixel[3]));
            opaque += u32::from(pixel[3] == 255);
        }
        // Half of the glyph is translucent in the bitmap font.
        assert!(opaque > 40, "{family} {opaque}");

        style.stroke = Some(stroke(2.0, LineJoin::Round));
        // The image for the stroke comes first.
        assert_eq!(images(&mut fonts, "😀", &style)[0].as_ref(), Some(&image));
    }
}

/// First and last column of an image that are not transparent, relative to the glyph origin.
fn columns(image: &GlyphImage, row: i32) -> (i32, i32) {
    let length = image.width as usize * 4;
    let start = usize::try_from(row - image.top).unwrap() * length;
    let pixels = image.data[start..start + length].as_chunks::<4>().0;
    let is_drawn = |pixel: &[u8; 4]| pixel[3] > 127;
    let first = pixels.iter().position(is_drawn).unwrap();
    let last = pixels.iter().rposition(is_drawn).unwrap();
    (image.left + first as i32, image.left + last as i32)
}

/// Every row moves by a quarter of its height above the baseline.
#[test]
fn color_glyphs_are_slanted_in_italics() {
    let draw = |file: &str, name, font_style| {
        let style = TextStyle {
            font_size: 100.0,
            font_style,
            ..style(&[name])
        };
        images(&mut library(&[file]), "😀", &style)
            .remove(0)
            .unwrap()
    };
    // The same columns as in Chrome 159.
    let (upright, italic) = [FontStyle::Normal, FontStyle::Italic]
        .map(|font_style| draw("Emoji", "Emoji", font_style))
        .into();
    for (row, expected, slanted) in [(-62, (11, 88), (26, 104)), (-20, (7, 92), (12, 97))] {
        assert_eq!(columns(&upright, row), expected, "{row}");
        assert_eq!(columns(&italic, row), slanted, "{row}");
    }

    let (upright, italic) = [FontStyle::Normal, FontStyle::Italic]
        .map(|font_style| draw("EmojiBitmap", "Emoji Bitmap", font_style))
        .into();
    for row in [-60, -40, -20, 10] {
        let (before, after) = (columns(&upright, row), columns(&italic, row));
        for (before, after) in [(before.0, after.0), (before.1, after.1)] {
            let moved = (after - before) as f32;
            assert!((moved + row as f32 / 4.0).abs() <= 1.0, "{row}: {moved}");
        }
    }
}

/// Chrome measures whole pixels for them.
#[test]
fn italic_color_glyphs_are_as_wide_as_in_chrome() {
    let mut fonts = library(&["Emoji"]);
    for (font_size, expected) in [(16.0, 17.0), (26.0, 27.0), (48.0, 49.0)] {
        let style = TextStyle {
            font_size,
            font_style: FontStyle::Italic,
            ..style(&["Emoji"])
        };
        let layout = layout_text(&mut fonts, "😀", &style).unwrap();
        assert!(near(layout.width, expected), "{}", layout.width);
    }
}

#[test]
fn emoji_sequences_become_one_glyph() {
    let mut fonts = library(&["Emoji"]);
    for text in ["👨\u{200D}👩\u{200D}👧", "👍🏽", "🇹🇼"] {
        let layout = layout_text(&mut fonts, text, &style(&["Emoji"])).unwrap();
        assert_eq!(layout.glyphs.len(), 1, "{text}");
        assert_eq!(layout.glyphs[0].cluster, 0..text.len());
    }
}

#[test]
fn glyph_keys_share_images_between_equal_positions() {
    let mut fonts = library(&["Sans"]);
    let style = style(&["Sans"]);
    let mut glyph = layout_text(&mut fonts, "l", &style)
        .unwrap()
        .glyphs
        .remove(0);
    let mut key_at = |x: f32| {
        glyph.x = x;
        glyph.raster(20.0, 1.0, None)
    };
    let (key, x, _) = key_at(3.0);
    assert_eq!(x, 3);
    assert_eq!(key_at(7.1), (key, 7, key_at(0.0).2));
    assert_eq!(key_at(6.9).1, 7);
    assert_eq!(key_at(-0.05).1, 0);
    assert_ne!(key_at(3.25).0, key);
    assert_eq!((key_at(-0.5).0, key_at(-0.5).1), (key_at(1.5).0, -1));

    let quarter = rasterize(&mut fonts, &key_at(0.25).0).unwrap();
    let whole = rasterize(&mut fonts, &key).unwrap();
    assert_ne!(quarter.data, whole.data);
}

#[test]
fn extreme_sizes_are_not_rasterized() {
    let mut fonts = library(&["Sans", "Emoji", "EmojiBitmap", "TC"]);
    let base = style(&["Sans", "TC", "Emoji"]);
    let mut glyphs = layout_text(&mut fonts, "W中😀", &base).unwrap().glyphs;
    let bitmap = style(&["Emoji Bitmap"]);
    glyphs.extend(layout_text(&mut fonts, "😀", &bitmap).unwrap().glyphs);
    for size in [
        0.0,
        -5.0,
        1e-30,
        30000.0,
        1e6,
        f32::MAX,
        f32::INFINITY,
        f32::NAN,
    ] {
        for glyph in &glyphs {
            for width in [None, Some(0.0), Some(1.0), Some(1e9), Some(f32::NAN)] {
                let stroke = width.map(|width| stroke(width, LineJoin::Round));
                let key = glyph.raster(size, 1.0, stroke.as_ref()).0;
                if let Some(image) = rasterize(&mut fonts, &key) {
                    assert!(
                        image.width <= MAX_GLYPH_SIZE + 2 && image.height <= MAX_GLYPH_SIZE + 2
                    );
                }
            }
        }
        let style = TextStyle {
            font_size: size,
            line_height: size,
            letter_spacing: size,
            ..wrapped(&["Sans"], size)
        };
        layout_text(&mut fonts, "some 文字", &style).unwrap();
    }
}

#[test]
fn images_that_claim_another_size_are_not_drawn() {
    for claimed in [0, 1, 95, 97, 2048, 65535, 1 << 31, u32::MAX] {
        let mut data = font_file("EmojiBitmap");
        let mut at = 0;
        while let Some(found) = data[at..].windows(4).position(|bytes| bytes == b"IHDR") {
            at += found + 4;
            data[at..at + 4].copy_from_slice(&claimed.to_be_bytes());
            data[at + 4..at + 8].copy_from_slice(&claimed.to_be_bytes());
        }
        let mut fonts = FontLibrary::new();
        fonts.add(data, &FontDescriptor::default()).unwrap();
        let style = style(&["Emoji Bitmap"]);
        assert_eq!(images(&mut fonts, "😀", &style), [None], "{claimed}");
    }
}

#[test]
fn long_miters_count_towards_the_size_limit() {
    let mut fonts = library(&["Sans"]);
    let glyph = layout_text(&mut fonts, "W", &style(&["Sans"]))
        .unwrap()
        .glyphs
        .remove(0);
    let mut drawn = |size, width, miter_limit| {
        let stroke = StrokeStyle {
            miter_limit,
            ..stroke(width, LineJoin::Miter)
        };
        let key = glyph.raster(size, 1.0, Some(&stroke)).0;
        rasterize(&mut fonts, &key).map(|image| image.width.max(image.height))
    };
    assert!(drawn(500.0, 1000.0, 1.0).is_some());
    for miter_limit in [2.0, 10.0, 1e6, f32::MAX] {
        let size = drawn(500.0, 1000.0, miter_limit).unwrap_or(0);
        assert!(size <= MAX_GLYPH_SIZE + 2, "{size}");
        // The letter fits, but its stroke does not.
        assert_eq!(drawn(1500.0, 3000.0, miter_limit), None);
    }
    assert!(drawn(1500.0, 10.0, 1.0).is_some());
    // The limit allows more than the page size here, but the corners do not need it.
    assert!(drawn(500.0, 10.0, 1e6).is_some());
}

/// Small deterministic generator, enough to vary inputs.
struct Random(u64);

impl Random {
    fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % limit as u64) as usize
    }
}

#[test]
fn random_text_does_not_panic() {
    let mut fonts = library(&["Sans", "TC", "Emoji", "Hebrew"]);
    let mut random = Random(0x9E37_79B9_7F4A_7C15);
    let blocks = [
        0x0..0x100,
        0x300..0x370,
        0x590..0x700,
        0x900..0x980,
        0xE00..0xE80,
        0x1100..0x1200,
        0x2000..0x2070,
        0x3000..0x3100,
        0x4E00..0x9FFF,
        0xFE00..0x10000,
        0x1F1E6..0x1F200,
        0x1F300..0x1F700,
        0xE0000..0xE01F0,
    ];
    for round in 0..500 {
        let length = random.below(24);
        let text: String = (0..length)
            .filter_map(|_| {
                let block = blocks[random.below(blocks.len())].clone();
                char::from_u32(block.start + random.below(block.len()) as u32)
            })
            .collect();
        let style = TextStyle {
            break_words: round % 2 == 0,
            letter_spacing: if round % 3 == 0 { 2.0 } else { 0.0 },
            line_break: if round % 5 == 0 {
                LineBreak::Pixi
            } else {
                LineBreak::Unicode
            },
            ..wrapped(&["Sans", "TC", "Emoji", "Hebrew"], random.below(100) as f32)
        };
        let layout = layout_text(&mut fonts, &text, &style).unwrap();
        for line in &layout.lines {
            for glyph in &layout.glyphs[line.glyphs.clone()] {
                let (start, end) = (glyph.cluster.start, glyph.cluster.end);
                assert!(line.text.start <= start && end <= line.text.end);
                assert!(layout.text.get(start..end).is_some(), "{text:?}");
                assert!(glyph.x.is_finite() && glyph.y.is_finite());
            }
        }
    }
}

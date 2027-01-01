//! Lines, words and characters as nodes of their own, for SplitText and SplitBitmapText.

use rpixi_core::interface::{
    ColorStop, Gradient, GradientKind, GradientOptions, Paint, TextureSpace,
};
use rpixi_core::math::Point;
use rpixi_text::bitmap_font::BitmapFace;
use rpixi_text::bitmap_layout::BitmapTextLayout;
use rpixi_text::dynamic_font::{DynamicBitmapFont, DynamicFontOptions};
use rpixi_text::font::{FontDescriptor, FontLibrary};
use rpixi_text::layout::{TextLayout, layout_text, measure_advance};
use rpixi_text::split::TextSplit;
use rpixi_text::style::{GradientArea, StrokeStyle, TagStyle, TextAlign, TextStyle};

fn library() -> FontLibrary {
    let mut fonts = FontLibrary::new();
    for name in [
        "RpixiTestSans.ttf",
        "RpixiTestTC.otf",
        "RpixiTestHebrew.ttf",
        "RpixiTestEmoji.ttf",
    ] {
        let directory = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fonts");
        let data = std::fs::read(directory.join(name)).unwrap();
        fonts.add(data, &FontDescriptor::default()).unwrap();
    }
    fonts
}

fn style() -> TextStyle {
    TextStyle {
        font_family: vec!["Rpixi Test Sans".to_owned()],
        font_size: 30.0,
        ..TextStyle::default()
    }
}

fn split(text: &str, style: &TextStyle) -> (TextLayout, TextSplit) {
    let mut fonts = library();
    let layout = layout_text(&mut fonts, text, style).unwrap();
    let mut split = TextSplit::default();
    split.update(&mut fonts, &layout).unwrap();
    (layout, split)
}

/// The words of each line.
fn words(split: &TextSplit) -> Vec<Vec<String>> {
    let word = |chars: std::ops::Range<usize>| {
        split.chars[chars]
            .iter()
            .map(|char| split.char_text(char))
            .collect()
    };
    let line = |words: std::ops::Range<usize>| {
        split.words[words]
            .iter()
            .map(|w| word(w.chars.clone()))
            .collect()
    };
    split.lines.iter().map(|l| line(l.words.clone())).collect()
}

/// Text and position of every character, relative to the text.
fn positions(split: &TextSplit) -> Vec<(&str, f32, f32)> {
    let mut result = Vec::new();
    for line in &split.lines {
        for word in &split.words[line.words.clone()] {
            for char in &split.chars[word.chars.clone()] {
                result.push((split.char_text(char), word.x + char.x, line.y));
            }
        }
    }
    result
}

/// Checks that every character is where the glyphs of the whole text are.
fn assert_in_place(layout: &TextLayout, split: &TextSplit, stroke: f32) {
    let glyphs = layout.lines.iter().flat_map(|line| {
        let glyphs = layout.glyphs[line.glyphs.clone()].iter();
        glyphs.map(move |glyph| (&layout.text[glyph.cluster.clone()], glyph.x, line.top))
    });
    let glyphs: Vec<_> = glyphs.filter(|(text, ..)| *text != " ").collect();
    let positions = positions(split);
    assert_eq!(glyphs.len(), positions.len());
    for (glyph, position) in glyphs.iter().zip(&positions) {
        assert_eq!(glyph.0, position.0);
        assert!(
            (glyph.1 - stroke / 2.0 - position.1).abs() < 0.01,
            "{glyph:?} {position:?}"
        );
        assert!(
            (glyph.2 - stroke / 2.0 - position.2).abs() < 0.01,
            "{glyph:?} {position:?}"
        );
    }
}

#[test]
fn characters_stay_where_they_are() {
    let text = "AVATAR  To\nWave Ty, yo繁體中文";
    for align in [
        TextAlign::Left,
        TextAlign::Center,
        TextAlign::Right,
        TextAlign::Justify,
    ] {
        for (letter_spacing, stroke) in [(0.0, 0.0), (4.0, 0.0), (-1.0, 6.0)] {
            let style = TextStyle {
                align,
                letter_spacing,
                leading: 7.0,
                stroke: Some(StrokeStyle {
                    width: stroke,
                    ..StrokeStyle::default()
                }),
                ..style()
            };
            let (layout, split) = split(text, &style);
            assert_eq!(
                words(&split),
                [vec!["AVATAR", "To"], vec!["Wave", "Ty,", "yo繁體中文"]]
            );
            assert_in_place(&layout, &split, stroke);
            assert_eq!(split.styles.len(), 1);
            assert_eq!(split.styles[0].align, TextAlign::Left);
            assert_eq!(split.styles[0].letter_spacing, letter_spacing);
        }
    }
}

#[test]
fn wrapped_lines_are_split_where_they_break() {
    let style = TextStyle {
        word_wrap: true,
        word_wrap_width: 130.0,
        align: TextAlign::Justify,
        ..style()
    };
    // PixiJS throws an error if more than one space was collapsed.
    let (layout, split) = split("one two   three four six", &style);
    let lines: Vec<&str> = layout
        .lines
        .iter()
        .map(|line| layout.line_text(line))
        .collect();
    let joined: Vec<String> = words(&split).iter().map(|words| words.join(" ")).collect();
    assert_eq!(joined, lines);
    assert!(lines.len() > 2);
    assert_in_place(&layout, &split, 0.0);
    let last = &split.words[split.lines[0].words.end - 1];
    assert!(last.x > 0.0 && split.words[split.lines[0].words.start].x == 0.0);
}

#[test]
fn empty_lines_are_kept() {
    let (layout, split) = split("a\n\n b", &style());
    assert_eq!(words(&split), [vec!["a"], vec![], vec!["b"]]);
    assert_eq!(split.lines[2].y, 2.0 * layout.line_height);
    let (_, nothing) = self::split("", &style());
    assert_eq!(
        (
            nothing.lines.len(),
            nothing.words.len(),
            nothing.chars.len()
        ),
        (1, 0, 0)
    );
}

#[test]
fn ligatures_and_clusters() {
    let mut fonts = library();
    let size =
        |fonts: &mut FontLibrary, text: &str| measure_advance(fonts, text, &style()).unwrap();
    let (_, split) = split("fie\u{301}x 😀a", &style());
    let found = positions(&split);
    let texts: Vec<&str> = found.iter().map(|(text, ..)| *text).collect();
    assert_eq!(texts, ["f", "i", "e\u{301}", "x", "😀", "a"]);
    // As in PixiJS, a letter begins where the rest of the text has the same width.
    let i = size(&mut fonts, "fie\u{301}x") - size(&mut fonts, "ie\u{301}x");
    assert!((found[1].1 - i).abs() < 0.01, "{} {i}", found[1].1);
    let x = size(&mut fonts, "fie\u{301}x") - size(&mut fonts, "x");
    assert!((found[3].1 - x).abs() < 0.01);
    // Right-to-left text is put in reading order, from left to right, as in PixiJS.
    let (_, hebrew) = self::split("שלום", &style());
    let found = positions(&hebrew);
    assert_eq!(
        found.iter().map(|(text, ..)| *text).collect::<String>(),
        "שלום"
    );
    assert!(found.is_sorted_by(|a, b| a.1 < b.1));
}

fn gradient(space: TextureSpace) -> Paint {
    let kind = GradientKind::Linear {
        start: Point::ZERO,
        end: Point::new(0.0, 1.0),
    };
    let stop = |offset| ColorStop {
        offset,
        color: [offset, 0.0, 0.0, 1.0],
    };
    let options = GradientOptions {
        space,
        ..GradientOptions::default()
    };
    Paint::Gradient(std::rc::Rc::new(Gradient::new(
        kind,
        vec![stop(0.0), stop(1.0)],
        options,
    )))
}

#[test]
fn gradients_run_through_all_characters() {
    let mut style = style();
    let (_, plain) = split("ab", &style);
    assert_eq!(plain.chars[1].gradient_area, None);
    assert_eq!(plain.char_style(&plain.chars[1]), plain.styles[0]);

    style.fill.paint = gradient(TextureSpace::Local);
    let (layout, split) = split("ab\nc d", &style);
    let size = Some((layout.width, layout.height));
    for (char, (_, x, y)) in split.chars.iter().zip(positions(&split)) {
        let offset = Point::new(-x, -y);
        assert_eq!(char.gradient_area, Some(GradientArea { offset, size }));
        assert_eq!(split.char_style(char).gradient_area, char.gradient_area);
    }
    style.fill.paint = gradient(TextureSpace::Global);
    let (_, global) = self::split("ab", &style);
    let area = global.chars[1].gradient_area.unwrap();
    assert!(area.size.is_none() && area.offset.x < 0.0);
}

#[test]
fn tags_give_characters_their_styles() {
    let tag = |font_size| TagStyle {
        font_size: Some(font_size),
        ..TagStyle::default()
    };
    let style = TextStyle {
        tag_styles: Some(
            [
                ("big".to_owned(), tag(60.0)),
                ("small".to_owned(), tag(10.0)),
            ]
            .into(),
        ),
        line_height: 50.0,
        align: TextAlign::Center,
        ..style()
    };
    let (layout, split) = split("a<big>b c</big>d\n<small>e</small>", &style);
    assert_eq!(words(&split), [vec!["ab", "cd"], vec!["e"]]);
    assert_in_place(&layout, &split, 0.0);
    let sizes = split
        .chars
        .iter()
        .map(|char| split.char_style(char).font_size);
    assert_eq!(sizes.collect::<Vec<_>>(), [30.0, 60.0, 60.0, 30.0, 10.0]);
    for style in &split.styles {
        assert!(style.tag_styles.is_none() && style.line_height == 0.0);
    }

    let mut style = style;
    style.fill.paint = gradient(TextureSpace::Local);
    let (layout, split) = self::split("a<big>bc</big>", &style);
    let run = &layout.spans[1];
    let area = split.chars[2].gradient_area.unwrap();
    let (width, height) = area.size.unwrap();
    assert!((width - run.width).abs() < 0.01 && height == run.height);
    assert!((area.offset.x + split.chars[2].x - split.chars[1].x).abs() < 0.01);
}

#[test]
fn trimming_moves_everything() {
    let style = TextStyle {
        padding: 5.0,
        ..style()
    };
    let trimmed = TextStyle {
        trim: true,
        ..style.clone()
    };
    let text = "  xa";
    let (layout, plain) = split(text, &style);
    let (_, moved) = split(text, &trimmed);
    assert!(!moved.styles[0].trim);
    let (from, to) = (&positions(&plain)[0], &positions(&moved)[0]);
    let space = layout.glyphs[2].x;
    // To where the padding begins, apart from the space next to the letter.
    assert!((to.1 + 5.0).abs() < 2.0, "{} {space}", to.1);
    assert!(from.1 - to.1 > space && from.2 - to.2 > 5.0);
}

#[test]
fn an_updated_split_is_the_same_as_a_new_one() {
    let mut fonts = library();
    let (mut layout, mut split) = (TextLayout::default(), TextSplit::default());
    for text in ["one two", "1", "three four\nfive"] {
        layout.update(&mut fonts, text, &style()).unwrap();
        split.update(&mut fonts, &layout).unwrap();
        let (_, fresh) = self::split(text, &style());
        assert_eq!(
            (&split.lines, &split.words, &split.chars),
            (&fresh.lines, &fresh.words, &fresh.chars)
        );
    }
}

fn bitmap(text: &str, style: &TextStyle) -> (BitmapFace, BitmapTextLayout, TextSplit) {
    let mut fonts = library();
    let options = DynamicFontOptions::default();
    let mut font = DynamicBitmapFont::for_all_sizes(&mut fonts, style, options).unwrap();
    font.ensure_characters(&mut fonts, text).unwrap();
    let mut layout = BitmapTextLayout::default();
    layout.update(font.face(), text, style);
    let mut split = TextSplit::default();
    split.update_bitmap(font.face(), &layout, style);
    (font.face().clone(), layout, split)
}

#[test]
fn bitmap_text_is_split_too() {
    for align in [TextAlign::Left, TextAlign::Right, TextAlign::Justify] {
        let style = TextStyle {
            align,
            word_wrap: true,
            word_wrap_width: 170.0,
            letter_spacing: 2.0,
            ..style()
        };
        let (face, layout, split) = bitmap("AVA  Toy\nlonger words", &style);
        let lines = words(&split);
        assert_eq!(lines.concat().join(" "), "AVA Toy longer words");
        let expected = layout.glyphs.iter().filter_map(|position| {
            let text = &*face.glyphs()[position.glyph as usize].text;
            (text != " ").then_some((text, position.x * layout.scale))
        });
        for (expected, found) in expected.zip(positions(&split)) {
            assert_eq!(expected.0, found.0);
            assert!((expected.1 - found.1).abs() < 0.01);
        }
        let line_height = face.metrics().line_height * layout.scale;
        assert_eq!(split.lines[1].y, line_height);
    }
}

#[test]
fn empty_lines_of_bitmap_text_take_no_room() {
    let style = TextStyle {
        line_height: 40.0,
        ..style()
    };
    let (_, _, split) = bitmap("a\n\nb", &style);
    assert_eq!(words(&split), [["a"], ["b"]]);
    assert_eq!(split.lines[1].y, 40.0);
}

#[test]
fn justified_words_move_together() {
    let style = TextStyle {
        align: TextAlign::Justify,
        word_wrap: true,
        word_wrap_width: 200.0,
        ..style()
    };
    let (layout, split) = split("one two six at on the AV. To we in", &style);
    assert!(layout.lines.len() > 2);
    assert!(words(&split).iter().any(|line| line.len() > 2));
    assert_in_place(&layout, &split, 0.0);
}

//! Layout of bitmap text. Three cases come from PixiJS v8.24.0: src/scene/text-bitmap/__tests__/BitmapText.test.ts.

use rpixi_core::math::Point;
use rpixi_core::shapes::Rectangle;
use rpixi_text::bitmap_font::{BitmapFace, BitmapFontData, BitmapGlyph, BitmapMetrics};
use rpixi_text::bitmap_layout::{BitmapDraw, BitmapTextLayout};
use rpixi_text::style::{StrokeStyle, TextAlign, TextStyle, WhiteSpace};

const METRICS: BitmapMetrics = BitmapMetrics {
    line_height: 40.0,
    ..BitmapMetrics::new(32.0)
};

/// Letters are 20 wide and spaces 10, at a font size of 32 and a line height of 40.
fn face(letters: &str) -> BitmapFace {
    face_with(METRICS, letters)
}

fn face_with(metrics: BitmapMetrics, letters: &str) -> BitmapFace {
    let mut face = BitmapFace::new(metrics);
    for (index, letter) in letters.chars().enumerate() {
        let image = (0, Rectangle::new(index as f32 * 20.0, 0.0, 20.0, 32.0));
        face.insert(BitmapGlyph {
            text: letter.to_string().into(),
            image: (letter != ' ').then_some(image),
            x_offset: 0.0,
            y_offset: 0.0,
            x_advance: if letter == ' ' { 10.0 } else { 20.0 },
        });
    }
    face
}

fn style() -> TextStyle {
    TextStyle {
        font_size: 32.0,
        ..TextStyle::default()
    }
}

fn wrapped(width: f32) -> TextStyle {
    TextStyle {
        word_wrap: true,
        word_wrap_width: width,
        ..style()
    }
}

fn layout(face: &BitmapFace, text: &str, style: &TextStyle) -> BitmapTextLayout {
    let mut layout = BitmapTextLayout::default();
    layout.update(face, text, style);
    layout
}

fn lines(face: &BitmapFace, layout: &BitmapTextLayout) -> Vec<String> {
    layout
        .lines
        .iter()
        .map(|line| layout.line_text(face, line).collect())
        .collect()
}

fn widths(layout: &BitmapTextLayout) -> Vec<f32> {
    layout.lines.iter().map(|line| line.width).collect()
}

fn positions(layout: &BitmapTextLayout, line: usize) -> Vec<f32> {
    let glyphs = &layout.glyphs[layout.lines[line].glyphs.clone()];
    glyphs.iter().map(|glyph| glyph.x).collect()
}

#[test]
fn should_not_crash_when_text_contains_characters_missing_from_the_font() {
    let face = face("AB");
    let mut layout = BitmapTextLayout::default();
    layout.update_untrimmed(&face, "A ZB", &style());
    assert_eq!(lines(&face, &layout), ["AB"]);
    assert_eq!(positions(&layout, 0), [0.0, 20.0]);
}

/// Both cases about a word-break character without a glyph.
#[test]
fn should_place_what_follows_a_missing_word_break_to_the_right() {
    let face = face("ABCD ");
    let mut layout = BitmapTextLayout::default();
    layout.update_untrimmed(&face, "ABC\u{A0}D", &style());
    assert_eq!(lines(&face, &layout), ["ABCD"]);
    assert_eq!(positions(&layout, 0), [0.0, 20.0, 40.0, 60.0]);
}

#[test]
fn sizes_scale_with_the_font_size() {
    let metrics = BitmapMetrics {
        base_line_offset: 6.0,
        ..METRICS
    };
    let face = face_with(metrics, "AB ");
    let text = "AB\nA";
    let half = TextStyle {
        font_size: 16.0,
        letter_spacing: 2.0,
        ..style()
    };
    let layout = layout(&face, text, &half);
    assert_eq!((layout.scale, layout.offset_y), (0.5, 6.0));
    // Every letter has its space, which is four units of the font.
    assert_eq!(widths(&layout), [48.0, 24.0]);
    assert_eq!((layout.width, layout.height), (48.0, 80.0));
    assert_eq!(positions(&layout, 0), [0.0, 24.0]);

    let anchor = Point::new(0.5, 1.0);
    assert_eq!(
        layout.bounds(&half, Point::ZERO),
        Rectangle::new(0.0, 0.0, 24.0, 40.0)
    );
    assert_eq!(
        layout.bounds(&half, anchor),
        Rectangle::new(-12.0, -43.0, 24.0, 40.0)
    );
    let stroked = TextStyle {
        stroke: Some(StrokeStyle {
            width: 4.0,
            ..StrokeStyle::default()
        }),
        padding: 10.0,
        ..half
    };
    assert_eq!(
        layout.bounds(&stroked, anchor),
        Rectangle::new(-14.0, -47.0, 28.0, 44.0)
    );
    assert_eq!(layout.origin(&stroked, anchor), Point::new(-19.0, -52.0));
}

#[test]
fn draws_are_rounded_in_units_of_the_font() {
    let mut face = face("AB ");
    face.insert(BitmapGlyph {
        x_offset: 1.5,
        y_offset: -2.5,
        ..face.glyphs()[0].clone()
    });
    let places = |style: &TextStyle| -> Vec<(u32, f32, f32)> {
        let layout = layout(&face, "A B\nB", style);
        let place = |draw: BitmapDraw| (draw.index, draw.x, draw.y);
        layout.draws(&face).map(place).collect()
    };
    assert_eq!(
        places(&style()),
        [(0, 2.0, 2.0), (1, 30.0, 4.0), (1, 0.0, 44.0)]
    );
    // A line height of the style is shared out above and below the font.
    let tall = TextStyle {
        line_height: 52.0,
        ..style()
    };
    assert_eq!(
        places(&tall),
        [(0, 2.0, 8.0), (1, 30.0, 10.0), (1, 0.0, 62.0)]
    );
}

#[test]
fn kerning_moves_the_second_letter() {
    let mut face = face("AVT ");
    face.set_kerning(0, 1, -4.0);
    let layout = layout(&face, "AVA TA", &style());
    assert_eq!(positions(&layout, 0), [0.0, 16.0, 36.0, 0.0, 66.0, 86.0]);
    assert_eq!(layout.width, 106.0);
}

#[test]
fn kerning_of_files_refers_to_ids() {
    let data = BitmapFontData::parse(
        "info face=\"Test\" size=20\ncommon lineHeight=24 base=18\npage id=0 file=\"a.png\"\n\
         char id=65 x=1 y=2 width=10 height=12 xoffset=1 yoffset=3 xadvance=11 page=0\n\
         char id=86 x=20 y=2 width=10 height=12 xoffset=1 yoffset=3 xadvance=11 page=0\n\
         char id=32 x=0 y=0 width=0 height=0 xoffset=0 yoffset=0 xadvance=5 page=0\n\
         kerning first=65 second=86 amount=-2\n",
    )
    .unwrap();
    let face = BitmapFace::from(&data);
    let metrics = BitmapMetrics {
        line_height: 24.0,
        base_line_offset: 6.0,
        ..BitmapMetrics::new(20.0)
    };
    assert_eq!(*face.metrics(), metrics);
    let (a, v) = (face.find("A").unwrap(), face.find("V").unwrap());
    assert_eq!((face.kerning(a, v), face.kerning(v, a)), (-2.0, 0.0));
    let glyph = |index: u32| &face.glyphs()[index as usize];
    assert_eq!(
        glyph(a).image,
        Some((0, Rectangle::new(1.0, 2.0, 10.0, 12.0)))
    );
    assert_eq!(glyph(face.find(" ").unwrap()).image, None);
    assert_eq!(face.find("a"), None);
    let layout = layout(
        &face,
        "AV",
        &TextStyle {
            font_size: 20.0,
            ..TextStyle::default()
        },
    );
    assert_eq!(layout.width, 20.0);
}

#[test]
fn wraps_between_words() {
    let face = face("ABCDE- ");
    let wrap = |text: &str, width: f32| {
        let layout = layout(&face, text, &wrapped(width));
        (lines(&face, &layout), widths(&layout))
    };
    // Spaces at the end of a line do not count towards its width.
    let (lines, widths) = wrap("AB CD E", 90.0);
    assert_eq!(lines, ["AB CD ", "E"]);
    assert_eq!(widths, [90.0, 20.0]);
    assert_eq!(wrap("AB CD E", 89.0).0, ["AB ", "CD E"]);
    assert_eq!(wrap("AB CD E", 69.0).0, ["AB ", "CD ", "E"]);
    // Words that are too long stay whole.
    assert_eq!(wrap("A BCDE A", 50.0).0, ["A ", "BCDE ", "A"]);
    assert_eq!(wrap("AB-CD-E", 70.0).0, ["AB-", "CD-", "E"]);
    assert_eq!(wrap("AB-CD-E", 120.0).0, ["AB-CD-", "E"]);
    assert_eq!(wrap("", 10.0).0, [""]);
    assert_eq!(wrap("A\n\nB", 100.0).0, ["A", "", "B"]);
}

#[test]
fn breaks_words_that_are_too_long() {
    let face = face("ABCDE ");
    let style = TextStyle {
        break_words: true,
        ..wrapped(50.0)
    };
    let broken = layout(&face, "ABCDE AB", &style);
    assert_eq!(lines(&face, &broken), ["AB", "CD", "E ", "AB"]);
    assert_eq!(positions(&broken, 1), [0.0, 20.0]);
    // Only with `word_wrap`.
    let style = TextStyle {
        word_wrap: false,
        ..style
    };
    assert_eq!(layout(&face, "ABCDE AB", &style).lines.len(), 1);
}

#[test]
fn white_space_modes() {
    let face = face("AB ");
    let text = "  A  \t B  \n\n B ";
    for (white_space, expected) in [
        (WhiteSpace::Pre, &["  A   B  ", "", " B "][..]),
        (WhiteSpace::PreLine, &["A B ", "", "B "]),
        (WhiteSpace::Normal, &["A B B "]),
    ] {
        let style = TextStyle {
            white_space,
            ..style()
        };
        for newline in ["\n", "\r", "\r\n"] {
            let text = text.replace('\n', newline);
            assert_eq!(lines(&face, &layout(&face, &text, &style)), expected);
        }
    }
}

/// Dynamic fonts have a glyph for it, as in PixiJS, which shows it as a space.
#[test]
fn newlines_of_two_characters_end_lines() {
    let mut face = face("AB");
    face.insert(BitmapGlyph {
        text: "\r\n".into(),
        image: None,
        x_offset: 0.0,
        y_offset: 0.0,
        x_advance: 20.0,
    });
    let layout = layout(&face, "A\r\nB\r\n\r\nAB", &style());
    assert_eq!(lines(&face, &layout), ["A", "B", "", "AB"]);
    assert_eq!(widths(&layout), [20.0, 20.0, 0.0, 40.0]);
}

#[test]
fn aligns_lines() {
    let face = face("ABC ");
    let aligned = |align| {
        let style = TextStyle {
            align,
            ..wrapped(75.0)
        };
        let layout = layout(&face, "A B C A BC A B", &style);
        assert_eq!(lines(&face, &layout), ["A B ", "C A ", "BC A ", "B"]);
        assert_eq!(widths(&layout), [50.0, 50.0, 70.0, 20.0]);
        [0, 2, 3].map(|line| positions(&layout, line))
    };
    assert_eq!(
        aligned(TextAlign::Left),
        [
            vec![0.0, 0.0, 30.0, 0.0],
            vec![0.0, 20.0, 0.0, 50.0, 0.0],
            vec![0.0]
        ]
    );
    assert_eq!(
        aligned(TextAlign::Center),
        [
            vec![10.0, 10.0, 40.0, 10.0],
            vec![0.0, 20.0, 0.0, 50.0, 0.0],
            vec![25.0]
        ]
    );
    assert_eq!(
        aligned(TextAlign::Right),
        [
            vec![20.0, 20.0, 50.0, 20.0],
            vec![0.0, 20.0, 0.0, 50.0, 0.0],
            vec![50.0]
        ]
    );
    // What is added to a space comes after it. The last line stays.
    assert_eq!(
        aligned(TextAlign::Justify),
        [
            vec![0.0, 0.0, 50.0, 20.0],
            vec![0.0, 20.0, 0.0, 50.0, 0.0],
            vec![0.0]
        ]
    );
}

#[test]
fn updates_notice_every_change() {
    let mut face = face("AB ");
    let mut layout = BitmapTextLayout::default();
    assert!(layout.update(&face, "A B", &style()));
    assert!(!layout.update(&face, "A B", &style()));
    assert!(layout.update(&face, "A BB", &style()));
    assert!(layout.update(&face, "A BB", &wrapped(50.0)));
    assert!(layout.update(&face, "A BB", &wrapped(51.0)));
    assert!(layout.update_untrimmed(&face, "A BB", &wrapped(51.0)));
    face.set_kerning(0, 1, 3.0);
    assert!(layout.update(&face, "A BB", &wrapped(51.0)));
    // Colors are only needed for drawing.
    let mut red = wrapped(51.0);
    red.fill.color = [1.0, 0.0, 0.0];
    assert!(!layout.update(&face, "A BB", &red));
}

#[test]
fn odd_numbers_are_harmless() {
    for value in [
        0.0,
        -1.0,
        f32::NAN,
        f32::INFINITY,
        f32::MAX,
        f32::MIN_POSITIVE,
    ] {
        let face = face_with(BitmapMetrics::new(value), "AB ");
        for other in [value, 1.0] {
            let style = TextStyle {
                font_size: other,
                letter_spacing: value,
                line_height: value,
                break_words: true,
                ..wrapped(value)
            };
            let layout = layout(&face, "AB A\nB", &style);
            layout.draws(&face).count();
            layout.bounds(&style, Point::new(0.5, 0.5));
        }
    }
}

#[test]
fn lines_are_centered_in_their_height_but_not_above_the_base_line_offset() {
    let metrics = BitmapMetrics {
        base_line_offset: 3.0,
        ..METRICS
    };
    let face = face_with(metrics, "A");
    let tops = |line_height| {
        let style = TextStyle {
            line_height,
            ..style()
        };
        let layout = layout(&face, "A\nA", &style);
        layout.draws(&face).map(|draw| draw.y).collect::<Vec<_>>()
    };
    // Half of the 4 and of the 10 that are left.
    assert_eq!(tops(36.0), [3.0, 39.0]);
    assert_eq!(tops(42.0), [8.0, 50.0]);
}

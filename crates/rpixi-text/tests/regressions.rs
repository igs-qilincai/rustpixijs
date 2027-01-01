//! Details that other tests do not notice when they break.

use std::rc::Rc;

use rpixi_core::interface::{
    Filter, FilterProgram, Gradient, GradientKind, GradientOptions, Paint, Payload, PipeId,
};
use rpixi_core::math::Point;
use rpixi_text::bitmap_layout::BitmapTextLayout;
use rpixi_text::dynamic_font::{DynamicBitmapFont, DynamicFontOptions};
use rpixi_text::font::{FaceId, FontDescriptor, FontLibrary};
use rpixi_text::layout::{TextLayout, layout_text};
use rpixi_text::paint::{Compositing, GlyphPart};
use rpixi_text::split::TextSplit;
use rpixi_text::style::{FontStyle, StyleChange, TagStyle, TextBaseline, TextStyle, WhiteSpace};

fn add(fonts: &mut FontLibrary, file: &str, descriptor: &FontDescriptor) -> FaceId {
    let directory = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fonts");
    let data = std::fs::read(directory.join(file)).unwrap();
    fonts.add(data, descriptor).unwrap()[0]
}

fn library() -> FontLibrary {
    let mut fonts = FontLibrary::new();
    for file in [
        "RpixiTestSans.ttf",
        "RpixiTestTC.otf",
        "RpixiTestHebrew.ttf",
    ] {
        add(&mut fonts, file, &FontDescriptor::default());
    }
    fonts
}

fn style() -> TextStyle {
    TextStyle {
        font_family: ["Sans", "TC", "Hebrew"]
            .map(|name| format!("Rpixi Test {name}"))
            .into(),
        font_size: 100.0,
        ..TextStyle::default()
    }
}

fn tagged(tags: &[(&str, TagStyle)]) -> TextStyle {
    let tags = tags
        .iter()
        .map(|(name, tag)| ((*name).to_owned(), tag.clone()));
    TextStyle {
        tag_styles: Some(tags.collect()),
        ..style()
    }
}

fn size(font_size: f32) -> TagStyle {
    TagStyle {
        font_size: Some(font_size),
        ..TagStyle::default()
    }
}

/// The characters from left to right.
fn drawn(layout: &TextLayout) -> Vec<&str> {
    let text = |glyph: &rpixi_text::layout::PositionedGlyph| &layout.text[glyph.cluster.clone()];
    let mut glyphs: Vec<_> = layout.glyphs.iter().map(|g| (g.x, text(g))).collect();
    glyphs.sort_by(|a, b| a.0.total_cmp(&b.0));
    glyphs.into_iter().map(|glyph| glyph.1).collect()
}

/// Canvas 2D sets every line from left to right unless told otherwise.
#[test]
fn lines_with_right_to_left_letters_run_from_left_to_right() {
    let mut fonts = library();
    for (text, expected) in [
        ("0\u{5D0}", &["0", "\u{5D0}"][..]),
        ("12 \u{5D0}\u{5D1}", &["1", "2", " ", "\u{5D1}", "\u{5D0}"]),
        ("\u{5D0}\u{5D1}!", &["\u{5D1}", "\u{5D0}", "!"]),
        ("\u{5D0} a", &["\u{5D0}", " ", "a"]),
        // The comma is from another font, but part of the same run.
        (
            "\u{5D0}\u{5D1}, 10",
            &["1", "0", " ", ",", "\u{5D1}", "\u{5D0}"],
        ),
    ] {
        let layout = layout_text(&mut fonts, text, &style()).unwrap();
        assert_eq!(drawn(&layout), expected, "{text:?}");
        let advances: f32 = layout.glyphs.iter().map(|glyph| glyph.advance).sum();
        assert!((layout.width - advances).abs() < 2.0, "{text:?}");
    }
}

#[test]
fn fonts_are_chosen_for_what_shaping_makes_of_the_characters() {
    let mut fonts = FontLibrary::new();
    let variable = add(
        &mut fonts,
        "RpixiTestVariable.ttf",
        &FontDescriptor::default(),
    );
    add(&mut fonts, "RpixiTestSans.ttf", &FontDescriptor::default());
    let style = TextStyle {
        font_family: vec!["Rpixi Test Variable".into(), "Rpixi Test Sans".into()],
        ..style()
    };
    // The font has neither the ring alone nor these spaces.
    for text in ["A\u{30A}", "a\u{2003}a", "a\u{A0}a"] {
        let layout = layout_text(&mut fonts, text, &style).unwrap();
        let faces: Vec<_> = layout.glyphs.iter().map(|glyph| glyph.face).collect();
        assert_eq!(faces, vec![variable; faces.len()], "{text:?}");
    }
}

/// <https://www.w3.org/TR/css-fonts-4/#font-style-matching>
#[test]
fn weights_are_chosen_as_in_css() {
    for (wanted, available, expected) in [
        (400, [300, 500], 500),
        (450, [440, 500], 500),
        (450, [300, 600], 300),
        (500, [300, 600], 300),
        (300, [200, 400], 200),
        (600, [500, 900], 900),
    ] {
        let mut fonts = FontLibrary::new();
        let faces = available.map(|weight| {
            let descriptor = FontDescriptor {
                family: Some("Family".into()),
                weight: Some(weight),
                style: None,
            };
            (add(&mut fonts, "RpixiTestSans.ttf", &descriptor), weight)
        });
        let style = TextStyle {
            font_family: vec!["Family".into()],
            font_weight: wanted,
            ..style()
        };
        let chosen = fonts.resolve(&style).unwrap()[0].id;
        let weight = faces.iter().find(|face| face.0 == chosen).unwrap().1;
        assert_eq!(weight, expected, "{wanted} of {available:?}");
    }
}

#[test]
fn italics_matter_more_than_weight() {
    let mut fonts = FontLibrary::new();
    let mut add = |weight, style| {
        let descriptor = FontDescriptor {
            family: Some("Family".into()),
            weight: Some(weight),
            style: Some(style),
        };
        add(&mut fonts, "RpixiTestSans.ttf", &descriptor)
    };
    add(700, FontStyle::Normal);
    let italic = add(400, FontStyle::Italic);
    let style = TextStyle {
        font_family: vec!["Family".into()],
        font_weight: 700,
        font_style: FontStyle::Italic,
        ..style()
    };
    assert_eq!(fonts.resolve(&style).unwrap()[0].id, italic);
}

#[test]
fn removed_fonts_are_not_used_any_more() {
    let mut fonts = library();
    let other = add(
        &mut fonts,
        "RpixiTestVariable.ttf",
        &FontDescriptor::default(),
    );
    let style = TextStyle {
        font_family: vec!["Rpixi Test Variable".into(), "Rpixi Test Sans".into()],
        ..style()
    };
    let mut layout = layout_text(&mut fonts, "abc", &style).unwrap();
    assert!(layout.glyphs.iter().all(|glyph| glyph.face == other));
    fonts.remove(other);
    layout.update(&mut fonts, "abc", &style).unwrap();
    let fresh = layout_text(&mut library(), "abc", &style).unwrap();
    assert!(layout.glyphs.iter().all(|glyph| glyph.face != other));
    assert_eq!((layout.width, layout.height), (fresh.width, fresh.height));
}

#[test]
fn collapsed_newlines_in_tags_are_spaces() {
    let mut fonts = library();
    let style = TextStyle {
        letter_spacing: 10.0,
        white_space: WhiteSpace::Normal,
        ..tagged(&[("a", TagStyle::default())])
    };
    let newline = layout_text(&mut fonts, "<a>one\ntwo</a>", &style).unwrap();
    let space = layout_text(&mut fonts, "<a>one two</a>", &style).unwrap();
    assert_eq!(newline.width, space.width);
    assert_eq!(newline.spans.len(), space.spans.len());
}

/// The time for it grew with the square of its length. Each of these characters is from another font than the last.
#[test]
fn long_text_without_spaces_takes_no_time() {
    let mut fonts = library();
    for (first, second) in [("中", "T"), ("א", "中")] {
        let start = std::time::Instant::now();
        let count = 30_000;
        let text = [first, second].concat();
        let layout = layout_text(&mut fonts, &text.repeat(count), &style()).unwrap();
        assert!(start.elapsed().as_secs() < 15, "{:?}", start.elapsed());

        assert_eq!(layout.glyphs.len(), 2 * count);
        for (index, glyph) in layout.glyphs.iter().enumerate() {
            let start = index / 2 * text.len() + index % 2 * first.len();
            assert_eq!(glyph.cluster.start, start);
        }
        let pair = layout.glyphs[2].x;
        let last = layout.glyphs[2 * count - 2].x;
        assert!((last / (count - 1) as f32 - pair).abs() < 0.01);
    }
}

#[test]
fn equal_updates_change_nothing() {
    let mut fonts = library();
    for (text, style) in [
        ("one two", style()),
        ("<a>one</a> two", tagged(&[("a", size(50.0))])),
    ] {
        let mut layout = TextLayout::default();
        let mut update = || layout.update(&mut fonts, text, &style.clone()).unwrap();
        assert_eq!(update(), StyleChange::Layout);
        assert_eq!(update(), StyleChange::None);
    }
}

#[test]
fn updates_have_the_styles_of_the_new_tags() {
    let mut fonts = library();
    let style = tagged(&[("a", size(50.0)), ("b", size(200.0))]);
    let mut layout = layout_text(&mut fonts, "<a>m</a><b>i</b>", &style).unwrap();
    for text in ["<b>m</b><a>i</a>", "<b>m<a>i</a></b>", "<a>m<b>i</b></a>"] {
        layout.update(&mut fonts, text, &style).unwrap();
        let fresh = layout_text(&mut fonts, text, &style).unwrap();
        assert_eq!(layout.glyphs, fresh.glyphs, "{text}");
        assert_eq!(layout.lines, fresh.lines, "{text}");
    }

    let moved = |baseline| {
        tagged(&[(
            "a",
            TagStyle {
                text_baseline: Some(baseline),
                ..TagStyle::default()
            },
        )])
    };
    let text = "<a>m</a>";
    let (from, to) = (moved(TextBaseline::Alphabetic), moved(TextBaseline::Top));
    let mut layout = layout_text(&mut fonts, text, &from).unwrap();
    let change = layout.update(&mut fonts, text, &to).unwrap();
    assert_eq!(change, StyleChange::Layout);
    let fresh = layout_text(&mut fonts, text, &to).unwrap();
    assert_eq!(layout.glyphs, fresh.glyphs);
}

#[test]
fn updates_start_again_after_moving() {
    let mut fonts = library();
    let mut layout = layout_text(&mut fonts, "one", &style()).unwrap();
    let before = layout.glyphs.clone();
    layout.move_by(5.0, 7.0);
    assert_ne!(layout.glyphs, before);
    layout.update(&mut fonts, "one", &style()).unwrap();
    assert_eq!(layout.glyphs, before);
}

#[test]
fn spaces_wider_than_the_line_are_kept_in_tagged_text() {
    let mut fonts = library();
    let style = TextStyle {
        word_wrap: true,
        word_wrap_width: 1.0,
        ..tagged(&[("a", TagStyle::default())])
    };
    let layout = layout_text(&mut fonts, "<a>a</a> b", &style).unwrap();
    let lines = layout.lines.iter().map(|line| layout.line_text(line));
    assert_eq!(lines.collect::<Vec<_>>(), ["a", " ", "b"]);
}

#[test]
fn lines_overlap_across_empty_ones() {
    let mut fonts = library();
    let low = TextStyle {
        line_height: 10.0,
        ..style()
    };
    let layout = layout_text(&mut fonts, "I\n\nI", &low).unwrap();
    assert_eq!(layout.compositing(&mut fonts), Compositing::WhenBlended);
}

#[test]
fn text_with_filters_needs_a_texture() {
    let mut fonts = library();
    let filtered = |count| {
        let program = FilterProgram::Pipe {
            pipe: PipeId("test"),
            parameters: Payload::new(()),
        };
        let filters = vec![Filter::new(program); count];
        TextStyle {
            filters: Some(Rc::from(filters)),
            ..style()
        }
    };
    for (count, expected) in [(0, Compositing::Direct), (1, Compositing::Always)] {
        let layout = layout_text(&mut fonts, "I", &filtered(count)).unwrap();
        assert_eq!(layout.compositing(&mut fonts), expected);
    }
}

#[test]
fn radial_gradients_of_text_have_neither_scale_nor_rotation() {
    let mut fonts = library();
    let kind = GradientKind::Radial {
        center: Point::ZERO,
        inner_radius: 0.0,
        outer_center: Point::ZERO,
        outer_radius: 1.0,
        scale: 3.0,
        rotation: 2.0,
    };
    let gradient = Gradient::new(kind, Vec::new(), GradientOptions::default());
    let layout = layout_text(&mut fonts, "I", &style()).unwrap();
    let (line, span) = (&layout.lines[0], &layout.spans[0]);
    let resolved = layout.resolve_gradient(line, span, GlyphPart::Fill, &gradient);
    let GradientKind::Radial {
        scale, rotation, ..
    } = resolved.kind
    else {
        panic!("{:?}", resolved.kind);
    };
    assert_eq!((scale, rotation), (1.0, 0.0));
    assert!(matches!(style().fill.paint, Paint::Solid));
}

#[test]
fn bitmap_words_begin_after_the_first_of_several_spaces() {
    let mut fonts = library();
    let options = DynamicFontOptions::default();
    let mut font = DynamicBitmapFont::for_all_sizes(&mut fonts, &style(), options).unwrap();
    font.ensure_characters(&mut fonts, "a b").unwrap();
    let mut layout = BitmapTextLayout::default();
    layout.update(font.face(), "a   b", &style());
    let mut split = TextSplit::default();
    split.update_bitmap(font.face(), &layout, &style());
    let second_space = layout.glyphs[2].x * layout.scale;
    assert!((split.words[1].x - second_space).abs() < 0.01);
}

#[test]
fn trimming_does_not_move_what_reaches_out_on_the_left() {
    let mut fonts = library();
    let trimmed = TextStyle {
        trim: true,
        ..style()
    };
    let layout = layout_text(&mut fonts, "j", &trimmed).unwrap();
    let image_of = |key: &_| {
        let image = rpixi_text::raster::rasterize(&mut fonts, key);
        image.map(|image| rpixi_text::paint::ImageBox::from(&image))
    };
    assert!(layout.drawn_bounds(1.0, image_of).unwrap().x < 0.0);
    let mut split = TextSplit::default();
    split.update(&mut fonts, &layout).unwrap();
    assert_eq!(split.words[0].x + split.chars[0].x, 0.0);
}

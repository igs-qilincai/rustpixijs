//! Details that other tests do not notice when they break.

use rpixi_text::font::{FaceId, FontDescriptor, FontLibrary};
use rpixi_text::layout::{TextLayout, layout_text};
use rpixi_text::style::{TagStyle, TextStyle, WhiteSpace};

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
    ] {
        let layout = layout_text(&mut fonts, text, &style()).unwrap();
        assert_eq!(drawn(&layout), expected, "{text:?}");
        let advances: f32 = layout.glyphs.iter().map(|glyph| glyph.advance).sum();
        assert!((layout.width - advances).abs() < 2.0, "{text:?}");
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

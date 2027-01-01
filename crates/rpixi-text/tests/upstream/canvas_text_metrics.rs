// Ported from PixiJS v8.24.0: src/scene/text/canvas/__tests__/CanvasTextMetrics.test.ts
//
// The names of the upstream groups are above the tests.

use rpixi_text::font::FontDescriptor;
use rpixi_text::layout::{TextLayout, layout_text, measure_advance};
use rpixi_text::style::{
    BreakRules, DropShadow, FontStyle, FontVariant, TextAlign, TextStyle, WhiteSpace,
    parse_font_families,
};
use rpixi_text::wrap::is_breaking_space;

use crate::{assert_near, library, lines, measure, stroke, widths};

const LONG_WORD: &str = "Supercalifragilisticexpialidocious";

fn base() -> TextStyle {
    TextStyle {
        font_family: vec!["Rpixi Test Sans".to_owned()],
        font_size: 24.0,
        ..TextStyle::default()
    }
}

fn wrapped(width: f32) -> TextStyle {
    TextStyle {
        word_wrap: true,
        word_wrap_width: width,
        ..base()
    }
}

/// measureText, and "edge cases"
#[test]
fn should_split_text_into_lines() {
    for (text, expected) in [
        ("Hello", &["Hello"][..]),
        (" ", &[" "]),
        ("   ", &["   "]),
        ("Line 1\nLine 2\nLine 3", &["Line 1", "Line 2", "Line 3"]),
        ("Line 1\r\nLine 2", &["Line 1", "Line 2"]),
        ("Line 1\rLine 2", &["Line 1", "Line 2"]),
        ("\n\n\n", &["", "", "", ""]),
    ] {
        let layout = measure(text, &base());
        assert_eq!(lines(&layout), expected);
        assert!(layout.height > 0.0);
        assert_eq!(layout.width > 0.0, text != "\n\n\n");
    }
}

/// measureText
#[test]
fn should_use_line_height_from_style_when_specified() {
    let style = TextStyle {
        line_height: 50.0,
        ..base()
    };
    assert_eq!(measure("Hello", &style).line_height, 50.0);
}

/// measureText, and "measureText alignment without wordWrap"
#[test]
fn should_calculate_line_widths() {
    for align in [
        TextAlign::Left,
        TextAlign::Center,
        TextAlign::Right,
        TextAlign::Justify,
    ] {
        let style = TextStyle { align, ..base() };
        let layout = measure("Short\nLonger text here\nMid", &style);
        let widths = widths(&layout);
        assert_eq!(widths.len(), 3);
        assert!(widths[1] > widths[0] && widths[1] > widths[2]);
        assert_eq!(layout.max_line_width, widths[1]);
        let free = layout.max_line_width - widths[0];
        let expected = match align {
            TextAlign::Left | TextAlign::Justify => 0.0,
            TextAlign::Center => free / 2.0,
            TextAlign::Right => free,
        };
        assert_near(layout.lines[0].x, expected);
        assert_near(layout.glyphs[0].x, expected);
    }
}

/// measureText: a layout that is used again never keeps the results for another text.
#[test]
fn should_return_different_results_for_different_text() {
    let mut fonts = library();
    let mut layout = TextLayout::default();
    for text in ["Hello", "World, again", "Hello"] {
        layout.update(&mut fonts, text, &base()).unwrap();
        let fresh = measure(text, &base());
        assert_eq!(
            (&layout.glyphs, &layout.lines),
            (&fresh.glyphs, &fresh.lines)
        );
        assert_eq!((layout.width, layout.height), (fresh.width, fresh.height));
    }
}

/// measureText
#[test]
fn should_handle_leading_in_height_calculation() {
    let style = TextStyle {
        leading: 10.0,
        ..base()
    };
    let layout = |style| measure("Line 1\nLine 2", style);
    assert_near(layout(&style).height, layout(&base()).height + 10.0);
}

/// measureText with wordWrap, and "wordWrap parameter override"
#[test]
fn should_wrap_text_when_word_wrap_is_enabled() {
    let text = "This is a longer text that should wrap";
    let count = |style: &TextStyle| measure(text, style).lines.len();
    assert!(count(&wrapped(100.0)) > 1);
    let off = TextStyle {
        word_wrap: false,
        ..wrapped(50.0)
    };
    assert_eq!(count(&off), 1);
    assert!(count(&wrapped(80.0)) > count(&wrapped(400.0)));
}

/// measureText with wordWrap
#[test]
fn should_break_words_when_break_words_is_true() {
    let style = TextStyle {
        break_words: true,
        ..wrapped(80.0)
    };
    assert!(measure(LONG_WORD, &style).lines.len() > 1);
    assert_eq!(lines(&measure(LONG_WORD, &wrapped(80.0))), [LONG_WORD]);
    let long = "a".repeat(100);
    assert_eq!(lines(&measure(&long, &wrapped(100.0))), [long]);
}

/// measureText with wordWrap
#[test]
fn should_handle_white_space_modes() {
    let layout = |text, white_space| {
        let style = TextStyle {
            white_space,
            ..wrapped(500.0)
        };
        measure(text, &style)
    };
    let normal = layout("Hello   World\n\nNew Line", WhiteSpace::Normal);
    assert_eq!(lines(&normal), ["Hello World New Line"]);
    for white_space in [WhiteSpace::Pre, WhiteSpace::PreLine] {
        assert_eq!(
            lines(&layout("Hello\nWorld", white_space)),
            ["Hello", "World"]
        );
    }
}

/// measureText with wordWrap
#[test]
fn should_use_actual_content_width_not_word_wrap_width() {
    let expected = measure("hello world", &base()).width;
    for align in [
        TextAlign::Left,
        TextAlign::Center,
        TextAlign::Right,
        TextAlign::Justify,
    ] {
        let style = TextStyle {
            align,
            ..wrapped(800.0)
        };
        assert_near(measure("hello world", &style).width, expected);
    }
}

/// measureText with wordWrap
#[test]
fn should_only_wrap_when_the_width_is_exceeded() {
    let text = "hello world test string";
    let width = measure(text, &base()).width;
    assert_eq!(measure(text, &wrapped(width)).lines.len(), 1);

    let text = "p jdk f svzmrq";
    let small = TextStyle {
        font_size: 8.0,
        ..wrapped(0.0)
    };
    let width = measure_advance(&mut library(), text, &small)
        .unwrap()
        .ceil();
    let count = |word_wrap_width| {
        let style = TextStyle {
            word_wrap_width,
            ..small.clone()
        };
        measure(text, &style).lines.len()
    };
    assert_eq!(count(width + 1.0), 1);
    assert!(count(width - 1.0) > 1);
}

fn shadow(distance: f32) -> Option<DropShadow> {
    Some(DropShadow {
        distance,
        angle: 0.0,
        ..DropShadow::default()
    })
}

/// measureText with stroke, with dropShadow, with letterSpacing and "with multiple style properties"
#[test]
fn should_include_stroke_shadow_and_letter_spacing_in_dimensions() {
    let plain = measure("Hello", &base());
    let size = |style: TextStyle| {
        let layout = measure("Hello", &style);
        (layout.width - plain.width, layout.height - plain.height)
    };
    let stroked = |width| TextStyle {
        stroke: Some(stroke(width)),
        ..base()
    };
    let shaded = |distance| TextStyle {
        drop_shadow: shadow(distance),
        ..base()
    };
    let spaced = |letter_spacing| TextStyle {
        letter_spacing,
        ..base()
    };
    for width in [1.0, 4.0, 8.0] {
        assert_near(size(stroked(width)).0, width);
    }
    for distance in [2.0, 10.0, 20.0] {
        let (width, height) = size(shaded(distance));
        assert_near(width, distance);
        assert_near(height, distance);
    }
    // There are four gaps.
    assert_near(size(spaced(5.0)).0, 20.0);
    assert!(size(spaced(-2.0)).0 < 0.0);

    let (width, height) = size(TextStyle {
        drop_shadow: shadow(5.0),
        ..stroked(4.0)
    });
    assert_near(width, 9.0);
    assert!(height > 0.0);
}

/// measureFont
#[test]
fn should_return_font_metrics() {
    let metrics = |font_size, family: &str| {
        let style = TextStyle {
            font_size,
            font_family: vec![family.to_owned()],
            ..base()
        };
        measure("", &style).font_metrics
    };
    let sans = metrics(24.0, "Rpixi Test Sans");
    assert!(sans.ascent > 0.0 && sans.descent > 0.0);
    assert_near(sans.font_size, sans.ascent + sans.descent);
    assert_ne!(sans, metrics(24.0, "Rpixi Test Variable"));
    let (small, large) = (
        metrics(12.0, "Rpixi Test Sans"),
        metrics(48.0, "Rpixi Test Sans"),
    );
    assert!(large.font_size > small.font_size);
}

/// edge cases. The fonts have Chinese, but no Japanese letters, and only some emoji.
#[test]
fn should_handle_any_characters() {
    let mut fonts = library();
    for name in ["RpixiTestTC.otf", "RpixiTestEmoji.ttf"] {
        let descriptor = FontDescriptor::default();
        fonts.add(crate::font_file(name), &descriptor).unwrap();
    }
    for text in [
        "測試開始",
        "😀👍🏽",
        "!@#$%^&*()_+-=[]{}|;:,.<>?",
        "ABC123abc",
    ] {
        let layout = layout_text(&mut fonts, text, &base()).unwrap();
        assert!(layout.width > 0.0, "{text}");
        assert!(layout.glyphs.iter().all(|glyph| glyph.glyph_id != 0));
        assert_eq!(lines(&layout), [text]);
    }
}

/// isBreakingSpace, and where lines end because of it
#[test]
fn should_only_break_lines_at_breaking_spaces() {
    for space in [' ', '\t', '\u{2002}', '\u{2003}', '\u{2009}'] {
        assert!(is_breaking_space(space));
        let layout = measure(&format!("one{space}two"), &wrapped(60.0));
        assert_eq!(lines(&layout), ["one", "two"], "{space:?}");
    }
    for letter in ['a', 'Z', '1'] {
        assert!(!is_breaking_space(letter));
        let word = format!("one{letter}two");
        assert_eq!(lines(&measure(&word, &wrapped(60.0))), [word]);
    }
}

/// canBreakWords and canBreakChars
#[test]
fn should_decide_about_breaks_without_the_word() {
    struct Defaults;
    impl BreakRules for Defaults {}
    for word in ["test", "short", "longerword", ""] {
        assert!(Defaults.can_break_word(word, true));
        assert!(!Defaults.can_break_word(word, false));
    }
    assert!(Defaults.can_break_between("a", "b", "test", 0));
    assert!(Defaults.can_break_between("x", "y", "xyz", 1));
}

/// wordWrapSplit and graphemeSegmenter, which are private. Every character gets a line of its own here.
#[test]
fn should_split_words_into_characters() {
    let style = TextStyle {
        break_words: true,
        letter_spacing: 40.0,
        ..wrapped(42.0)
    };
    for (text, expected) in [
        ("hello", &["h", "e", "l", "l", "o"][..]),
        ("abc", &["a", "b", "c"]),
        ("e\u{301}x", &["e\u{301}", "x"]),
        ("a", &["a"]),
        ("x", &["x"]),
        ("", &[""]),
    ] {
        let layout = measure(text, &style);
        assert_eq!(lines(&layout), expected);
        assert_eq!(layout.glyphs.is_empty(), text.is_empty());
    }
}

/// measureText with font properties
#[test]
fn should_handle_font_properties() {
    let variable = TextStyle {
        font_family: vec!["Rpixi Test Variable".to_owned()],
        ..base()
    };
    let with = |change: &dyn Fn(&mut TextStyle)| {
        let mut style = variable.clone();
        change(&mut style);
        measure("Hello", &style)
    };
    let normal = measure("Hello", &variable);
    let (small, large) = (
        with(&|style| style.font_size = 12.0),
        with(&|style| style.font_size = 48.0),
    );
    assert!(large.width > small.width && large.height > small.height);
    assert_ne!(normal.width, measure("Hello", &base()).width);
    let several = with(&|style| {
        style.font_family = parse_font_families("Arial, Rpixi Test Variable, sans-serif");
    });
    assert_eq!(several.glyphs, normal.glyphs);
    assert!(with(&|style| style.font_weight = 700).width > normal.width);
    assert!(
        with(&|style| style.font_weight = 900).width > with(&|style| style.font_weight = 300).width
    );
    for font_style in [FontStyle::Italic, FontStyle::Oblique] {
        let layout = with(&|style| style.font_style = font_style);
        assert!(layout.width > 0.0 && layout.glyphs[0].synthetic_italic);
    }
    let small_caps = with(&|style| style.font_variant = FontVariant::SmallCaps);
    assert!(small_caps.glyphs[1].scale < 1.0 && small_caps.glyphs[0].scale == 1.0);
    assert_ne!(small_caps.glyphs[1].glyph_id, normal.glyphs[1].glyph_id);
    let combined = with(&|style| {
        style.font_weight = 700;
        style.font_style = FontStyle::Italic;
        style.font_variant = FontVariant::SmallCaps;
    });
    assert!(combined.width > small_caps.width);
}

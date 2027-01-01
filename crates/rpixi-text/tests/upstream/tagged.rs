// Ported from PixiJS v8.24.0: src/scene/text/canvas/__tests__/CanvasTextMetrics.tagged.test.ts
//
// "Tagged metrics" are the spans, and the ascent, descent and height of each line. Plain text has them as well, but
// `is_tagged` is false.

use rpixi_text::layout::TextLayout;
use rpixi_text::style::{FontStyle, TagStyle, TextAlign, TextStyle};

use crate::{BLUE, GREEN, RED, assert_near, filled, lines, measure, stroke, tags};

fn base<const N: usize>(styles: [(&str, TagStyle); N]) -> TextStyle {
    TextStyle {
        font_family: vec!["Rpixi Test Sans".to_owned()],
        font_size: 24.0,
        tag_styles: tags(styles),
        ..TextStyle::default()
    }
}

fn wrapped<const N: usize>(width: f32, styles: [(&str, TagStyle); N]) -> TextStyle {
    TextStyle {
        word_wrap: true,
        word_wrap_width: width,
        ..base(styles)
    }
}

fn sized(font_size: f32) -> TagStyle {
    TagStyle {
        font_size: Some(font_size),
        ..TagStyle::default()
    }
}

fn red() -> [(&'static str, TagStyle); 1] {
    [("red", filled(RED))]
}

fn spans(layout: &TextLayout, line: usize) -> Vec<&str> {
    let spans = &layout.spans[layout.lines[line].spans.clone()];
    spans.iter().map(|span| layout.span_text(span)).collect()
}

fn colors(layout: &TextLayout) -> Vec<[f32; 3]> {
    let spans = layout.spans.iter();
    spans
        .map(|span| layout.style(span).unwrap().fill.color)
        .collect()
}

#[test]
fn should_return_standard_metrics_for_plain_text() {
    let layout = measure("Hello World", &base([]));
    assert!(!layout.is_tagged);
    assert_eq!(lines(&layout), ["Hello World"]);
}

#[test]
fn should_return_tagged_metrics_for_tagged_text() {
    let layout = measure("<red>Hello</red>", &base(red()));
    assert!(layout.is_tagged);
    assert_eq!(lines(&layout), ["Hello"]);
    assert_eq!(colors(&layout), [RED]);
    let line = &layout.lines[0];
    assert!(line.ascent > 0.0 && line.descent > 0.0 && line.height > 0.0);
    assert_near(line.height, line.ascent + line.descent);
}

#[test]
fn should_handle_multiple_lines_in_tagged_text() {
    let layout = measure("<red>Line 1</red>\nLine 2", &base(red()));
    assert_eq!(lines(&layout), ["Line 1", "Line 2"]);
    assert_eq!(layout.spans.len(), 2);
    assert_near(
        layout.lines[1].top,
        layout.lines[0].top + layout.lines[0].height,
    );
}

/// Both cases about larger fonts.
#[test]
fn should_be_larger_for_text_with_larger_font_sizes() {
    let style = base([("big", sized(48.0))]);
    let (plain, tagged) = (
        measure("Hello", &style),
        measure("<big>Hello</big>", &style),
    );
    assert!(tagged.height > plain.height);
    assert!(tagged.width > plain.width);
    assert_near(tagged.width, plain.width * 2.0);
}

#[test]
fn should_handle_mixed_font_sizes_on_same_line() {
    let style = base([("big", sized(48.0)), ("small", sized(12.0))]);
    let layout = measure("<small>Small</small> <big>Big</big>", &style);
    assert_eq!(layout.lines.len(), 1);
    assert_eq!(spans(&layout, 0), ["Small", " ", "Big"]);
    let big = measure("<big>Big</big>", &style);
    assert_near(layout.lines[0].ascent, big.lines[0].ascent);
    assert_near(layout.lines[0].descent, big.lines[0].descent);
    // A small tag does not make a line lower than text without tags.
    let small = measure("<small>Small</small>", &style);
    assert_near(small.lines[0].ascent, layout.font_metrics.ascent);
    // All stand on the same baseline.
    assert!(
        layout
            .glyphs
            .iter()
            .all(|glyph| glyph.y == layout.lines[0].baseline)
    );
}

/// Also "should preserve styles across word wrap boundaries".
#[test]
fn should_wrap_tagged_text_when_word_wrap_is_enabled() {
    let layout = measure("<red>Hello World Foo Bar</red>", &wrapped(100.0, red()));
    assert_eq!(lines(&layout), ["Hello", "World", "Foo Bar"]);
    assert_eq!(colors(&layout), [RED; 3]);
}

#[test]
fn should_handle_mixed_styles_with_word_wrap() {
    let style = wrapped(150.0, [("red", filled(RED)), ("blue", filled(BLUE))]);
    let layout = measure("<red>Hello</red> <blue>World</blue>", &style);
    assert_eq!(lines(&layout), ["Hello World"]);
    assert_eq!(colors(&layout), [RED, [0.0; 3], BLUE]);
    assert!(layout.max_line_width <= 150.0);
}

#[test]
fn should_not_wrap_when_word_wrap_is_false() {
    let style = TextStyle {
        word_wrap: false,
        ..wrapped(50.0, red())
    };
    let layout = measure("<red>Hello World Foo Bar</red>", &style);
    assert_eq!(lines(&layout), ["Hello World Foo Bar"]);
    assert_eq!(layout.spans.len(), 1);
}

const LONG: &str = "Supercalifragilisticexpialidocious";

/// Also "should break adjacent tagged words at character boundaries when breakWords is true".
#[test]
fn should_handle_long_words_with_break_words_option() {
    for (width, text) in [
        (80.0, format!("<red>{LONG}</red>")),
        (
            100.0,
            "<red>Supercalifragilistic</red>expialidocious".to_owned(),
        ),
    ] {
        let style = TextStyle {
            break_words: true,
            ..wrapped(width, red())
        };
        let layout = measure(&text, &style);
        assert!(layout.lines.len() > 1);
        assert_eq!(lines(&layout).concat(), LONG);
        assert!(layout.lines.iter().all(|line| line.width <= width));
    }
}

#[test]
fn should_keep_adjacent_tagged_words_together_when_break_words_is_false() {
    let style = wrapped(400.0, [("green", filled(GREEN))]);
    let layout = measure("<green>Supercalifragilistic</green>expialidocious", &style);
    assert_eq!(lines(&layout), [LONG]);
    assert_eq!(
        spans(&layout, 0),
        ["Supercalifragilistic", "expialidocious"]
    );
}

#[test]
fn should_put_adjacent_tagged_word_on_own_line_when_too_wide() {
    let style = wrapped(100.0, [("green", filled(GREEN))]);
    let layout = measure(
        "Hi <green>Supercalifragilistic</green>expialidocious",
        &style,
    );
    assert_eq!(lines(&layout), ["Hi", LONG]);
}

#[test]
fn should_wrap_at_space_boundaries_even_with_adjacent_tags() {
    let layout = measure("<red>Hello</red> World", &wrapped(100.0, red()));
    assert_eq!(lines(&layout), ["Hello", "World"]);
}

#[test]
fn should_maintain_line_metrics_across_wrapped_lines() {
    let layout = measure(
        "<big>Hello World Foo</big>",
        &wrapped(100.0, [("big", sized(48.0))]),
    );
    assert_eq!(layout.lines.len(), 3);
    let first = &layout.lines[0];
    assert!(first.ascent > layout.font_metrics.ascent);
    assert!(
        layout
            .lines
            .iter()
            .all(|line| line.ascent == first.ascent && line.height == first.height)
    );
}

/// The five cases about the width of aligned text, including "tagStyles with alignment".
#[test]
fn should_use_actual_content_width_not_word_wrap_width() {
    let expected = measure("<red>Hi</red>", &base(red())).width;
    for align in [
        TextAlign::Left,
        TextAlign::Center,
        TextAlign::Right,
        TextAlign::Justify,
    ] {
        let style = TextStyle {
            align,
            ..wrapped(300.0, red())
        };
        assert_eq!(measure("<red>Hi</red>", &style).width, expected);
    }
    let style = TextStyle {
        align: TextAlign::Center,
        ..wrapped(300.0, [("big", sized(48.0))])
    };
    assert!(measure("<big>Hi</big>", &style).width < 300.0);
}

#[test]
fn should_handle_justify_alignment_with_tagged_text() {
    let style = TextStyle {
        align: TextAlign::Justify,
        ..wrapped(200.0, red())
    };
    let layout = measure("<red>This is a longer text that wraps</red>", &style);
    assert!(layout.lines.len() > 1);
    assert!(layout.width > 0.0 && layout.width <= 210.0);
    // All lines but the last end at the same place.
    let end = |line: usize| {
        let glyph = &layout.glyphs[layout.lines[line].glyphs.clone()]
            .last()
            .unwrap();
        glyph.x + glyph.advance
    };
    for line in 0..layout.lines.len() - 1 {
        assert!((end(line) - layout.max_line_width).abs() < 2.0);
    }
}

/// The two cases about caching that can be tested: changes give new results.
#[test]
fn changes_of_text_or_tag_styles_are_noticed() {
    let mut fonts = crate::library();
    let mut layout = TextLayout::default();
    let mut style = base(red());
    layout
        .update(&mut fonts, "<red>Hello</red>", &style)
        .unwrap();
    style.tag_styles = tags([("red", filled(BLUE))]);
    layout
        .update(&mut fonts, "<red>Hello</red>", &style)
        .unwrap();
    assert_eq!(colors(&layout), [BLUE]);
    layout
        .update(&mut fonts, "<red>World</red>", &style)
        .unwrap();
    assert_eq!(lines(&layout), ["World"]);
}

#[test]
fn should_handle_tags_with_font_properties() {
    let bold = TagStyle {
        font_weight: Some(700),
        ..TagStyle::default()
    };
    let italic = TagStyle {
        font_style: Some(FontStyle::Italic),
        ..TagStyle::default()
    };
    let mono = TagStyle {
        font_family: Some(vec!["Rpixi Test Variable".to_owned()]),
        ..TagStyle::default()
    };
    let spaced = TagStyle {
        letter_spacing: Some(10.0),
        ..TagStyle::default()
    };
    let outline = TagStyle {
        stroke: Some(Some(stroke(4.0))),
        ..TagStyle::default()
    };
    let fancy = TagStyle {
        font_size: Some(32.0),
        font_style: Some(FontStyle::Italic),
        ..bold.clone()
    };
    let fancy = TagStyle {
        fill: filled(RED).fill,
        ..fancy
    };
    let style = base([
        ("bold", bold),
        ("italic", italic),
        ("mono", mono),
        ("spaced", spaced),
        ("outline", outline),
        ("fancy", fancy),
    ]);
    let plain = measure("Hello", &style);
    let tagged = |name: &str| {
        let layout = measure(&format!("<{name}>Hello</{name}>"), &style);
        assert!(layout.is_tagged && layout.width > 0.0);
        assert_eq!(spans(&layout, 0), ["Hello"]);
        layout
    };
    assert_ne!(tagged("mono").width, plain.width);
    assert_near(tagged("spaced").width, plain.width + 40.0);
    assert_near(tagged("outline").width, plain.width + 4.0);
    assert!(tagged("italic").glyphs[0].synthetic_italic);
    let fancy = tagged("fancy");
    assert!(fancy.width > plain.width && fancy.glyphs[0].synthetic_italic);
    let merged = fancy.style(&fancy.spans[0]).unwrap();
    assert_eq!((merged.font_size, merged.font_weight), (32.0, 700));
    assert_eq!(merged.font_style, FontStyle::Italic);
    assert_eq!(colors(&fancy), [RED]);

    let style = TextStyle {
        font_family: vec!["Rpixi Test Variable".to_owned()],
        ..style
    };
    let width = |text| measure(text, &style).width;
    assert!(width("<bold>Hello</bold>") > width("Hello"));
}

#[test]
fn should_handle_nested_tags() {
    let bold = TagStyle {
        font_weight: Some(700),
        ..TagStyle::default()
    };
    let italic = TagStyle {
        font_style: Some(FontStyle::Italic),
        ..TagStyle::default()
    };
    let style = base([
        ("red", filled(RED)),
        ("bold", bold),
        ("italic", italic),
        ("big", sized(48.0)),
    ]);
    let layout = measure("<red><bold><italic>Hello</italic></bold></red>", &style);
    assert_eq!(spans(&layout, 0), ["Hello"]);
    let inner = layout.style(&layout.spans[0]).unwrap();
    assert_eq!((inner.fill.color, inner.font_weight), (RED, 700));
    assert_eq!(inner.font_style, FontStyle::Italic);

    let inherited = measure("<big><red>Hello</red></big>", &style);
    let plain = measure("<red>Hello</red>", &style);
    assert_near(inherited.lines[0].ascent, plain.lines[0].ascent * 2.0);
    assert_eq!(colors(&inherited), [RED]);
}

/// The cases of "mixed tagged and plain text", and "should handle multiple tags on same line".
#[test]
fn should_handle_mixed_tagged_and_plain_text() {
    let style = base([
        ("red", filled(RED)),
        ("blue", filled(BLUE)),
        ("c", filled(GREEN)),
    ]);
    for (text, expected) in [
        ("Hello <red>World</red>", &["Hello ", "World"][..]),
        ("<red>Hello</red> World", &["Hello", " World"]),
        (
            "A <red>B</red> C <blue>D</blue> E",
            &["A ", "B", " C ", "D", " E"],
        ),
        ("<red>Hello</red><blue>World</blue>", &["Hello", "World"]),
        (
            "<red>One</red> <blue>Two</blue> <c>Three</c>",
            &["One", " ", "Two", " ", "Three"],
        ),
    ] {
        let layout = measure(text, &style);
        assert!(layout.is_tagged);
        assert_eq!(spans(&layout, 0), expected);
        // Every span begins where the one before it ends.
        for pair in layout.spans.windows(2) {
            assert_near(pair[1].x, pair[0].x + pair[0].width);
        }
        assert_eq!(lines(&layout), [expected.concat()]);
    }
}

#[test]
fn should_handle_edge_cases_with_tags() {
    let style = base([("red", filled(RED)), ("big", sized(48.0))]);
    let empty = measure("<red></red>", &style);
    assert!(empty.glyphs.is_empty() && empty.height > 0.0);

    let spaces = measure("<red>   </red>", &style);
    assert_eq!(lines(&spaces), ["   "]);
    assert!(spaces.width > 0.0);

    let inside = measure("<red>Line 1\nLine 2</red>", &style);
    assert_eq!(lines(&inside), ["Line 1", "Line 2"]);
    assert_eq!(colors(&inside), [RED; 2]);

    let across = measure("<big>Line 1</big>\n<big>Line 2</big>", &style);
    assert_eq!(lines(&across), ["Line 1", "Line 2"]);
    assert!(
        across
            .lines
            .iter()
            .all(|line| line.ascent > across.font_metrics.ascent)
    );

    let plain = measure("<red>Hello</red>", &base([]));
    assert!(!plain.is_tagged);
    assert_eq!(lines(&plain), ["<red>Hello</red>"]);

    let unknown = measure("<unknown>Hello</unknown>", &style);
    assert_eq!(lines(&unknown), ["<unknown>Hello</unknown>"]);
    assert_eq!(unknown.spans.len(), 1);
}

/// Not an upstream case: every line of a tagged text has its own height.
#[test]
fn lines_differ_in_height() {
    let style = TextStyle {
        leading: 3.0,
        ..base([("big", sized(48.0))])
    };
    let layout = measure("a\n<big>b</big> c\nd", &style);
    let heights: Vec<f32> = layout.lines.iter().map(|line| line.height).collect();
    let font = layout.font_metrics;
    assert_near(heights[0], font.ascent + font.descent + 3.0);
    assert!(heights[1] > heights[0] * 1.5);
    assert_near(heights[2], heights[0]);
    assert_near(layout.height, heights.iter().sum());
    let fixed = TextStyle {
        line_height: 30.0,
        ..style
    };
    let layout = measure("a\n<big>b</big> c\nd", &fixed);
    assert!(layout.lines.iter().all(|line| line.height == 33.0));
}

// Ported from PixiJS v8.24.0: src/scene/text/canvas/__tests__/parseTaggedText.test.ts

use rpixi_text::style::{TagStyle, TextStyle};
use rpixi_text::tagged::{has_tags, parse_tagged_text, plain_text};

use crate::{BLUE, GREEN, RED, WHITE, fill, filled, tags};

fn colors() -> TextStyle {
    TextStyle {
        font_size: 24.0,
        fill: fill(WHITE),
        tag_styles: tags([
            ("red", filled(RED)),
            ("green", filled(GREEN)),
            ("blue", filled(BLUE)),
        ]),
        ..TextStyle::default()
    }
}

fn texts<'a>(text: &'a str, style: &'a TextStyle) -> Vec<&'a str> {
    parse_tagged_text(text, style)
        .iter()
        .map(|run| run.text)
        .collect()
}

/// The text and color of every run.
fn runs<'a>(text: &'a str, style: &'a TextStyle) -> Vec<(&'a str, [f32; 3])> {
    let runs = parse_tagged_text(text, style).into_iter();
    runs.map(|run| (run.text, run.style.fill.color)).collect()
}

/// `hasTagStyles` and `hasTagMarkup`
#[test]
fn needs_both_styles_and_markup() {
    let text = "<red>Hello</red>";
    assert!(!has_tags(text, &TextStyle::default()));
    let empty = TextStyle {
        tag_styles: tags([]),
        ..TextStyle::default()
    };
    assert!(!has_tags(text, &empty));
    assert!(has_tags(text, &colors()));
    assert!(!has_tags("Hello World", &colors()));
}

#[test]
fn should_return_single_run_for_plain_text() {
    let style = TextStyle {
        font_size: 24.0,
        ..TextStyle::default()
    };
    let runs = parse_tagged_text("Hello World", &style);
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].text, "Hello World");
    assert!(std::ptr::eq(&*runs[0].style, &style));
}

#[test]
fn should_return_single_run_when_tag_styles_is_empty() {
    let style = TextStyle {
        tag_styles: tags([]),
        ..TextStyle::default()
    };
    assert_eq!(texts("<fake>Hello</fake>", &style), ["<fake>Hello</fake>"]);
}

#[test]
fn should_parse_simple_tags() {
    assert_eq!(runs("<red>Hello</red>", &colors()), [("Hello", RED)]);
}

#[test]
fn should_handle_text_before_inside_and_after_tags() {
    assert_eq!(
        runs("Start <red>Middle</red> End", &colors()),
        [("Start ", WHITE), ("Middle", RED), (" End", WHITE)]
    );
}

#[test]
fn should_handle_nested_tags() {
    let bold = TagStyle {
        font_weight: Some(700),
        ..TagStyle::default()
    };
    let style = TextStyle {
        tag_styles: tags([("bold", bold), ("red", filled(RED))]),
        ..colors()
    };
    let runs = parse_tagged_text("<bold><red>Bold Red</red></bold>", &style);
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].text, "Bold Red");
    assert_eq!(runs[0].style.font_weight, 700);
    assert_eq!(runs[0].style.fill.color, RED);
}

#[test]
fn should_treat_unknown_tags_as_literal_text() {
    let text = "<unknown>Hello</unknown>";
    assert_eq!(texts(text, &colors()), [text]);
}

#[test]
fn should_handle_unclosed_tags() {
    assert_eq!(runs("<red>Unclosed", &colors()), [("Unclosed", RED)]);
}

#[test]
fn should_inherit_font_size_in_tagged_style() {
    let big = TagStyle {
        font_size: Some(48.0),
        ..TagStyle::default()
    };
    let style = TextStyle {
        font_size: 24.0,
        tag_styles: tags([("big", big)]),
        ..TextStyle::default()
    };
    let runs = parse_tagged_text("Small <big>Big</big> Small", &style);
    let sizes: Vec<_> = runs.iter().map(|run| run.style.font_size).collect();
    assert_eq!(sizes, [24.0, 48.0, 24.0]);
}

/// The six cases about `<` and `>` that belong to no tag.
#[test]
fn should_handle_angle_brackets_in_text() {
    for (text, expected) in [
        ("Use < and > in text", &["Use < and > in text"][..]),
        (
            "<red>One </red><green> < </green><blue>Two</blue>",
            &["One ", " < ", "Two"],
        ),
        (
            "<red>One </red><green> < < < </green><blue>Two</blue>",
            &["One ", " < < < ", "Two"],
        ),
        (
            "<red>One </red><green> < Two > </green><blue>One</blue>",
            &["One ", " < Two > ", "One"],
        ),
        (
            "<red>Two </red><green> > </green><blue>One</blue>",
            &["Two ", " > ", "One"],
        ),
    ] {
        assert_eq!(texts(text, &colors()), expected, "{text}");
    }
    assert_eq!(
        runs(
            "<red>One < Two <green> < </green></red><blue>Three</blue>",
            &colors()
        ),
        [("One < Two ", RED), (" < ", GREEN), ("Three", BLUE)]
    );
}

#[test]
fn closing_tags_only_match_the_last_open_one() {
    // Not an upstream case, but what the parser does there.
    assert_eq!(
        runs("<red>a<green>b</red>c</green>d</red>e", &colors()),
        [("a", RED), ("b</red>c", GREEN), ("d", RED), ("e", WHITE)]
    );
    assert_eq!(runs("< red >a</ red >", &colors()), [("a", RED)]);
    assert_eq!(texts("a<red>b", &colors()), ["a", "b"]);
    assert_eq!(texts("a < b", &colors()), ["a < b"]);
    assert_eq!(texts("<red></red>", &colors()), [""; 0]);
}

/// `getPlainText`
#[test]
fn should_strip_tags_and_return_plain_text() {
    let text = "<red>Hello</red> <blue>World</blue>";
    assert_eq!(plain_text(text, &TextStyle::default()), text);
    assert_eq!(plain_text(text, &colors()), "Hello World");
}

#[test]
fn many_brackets_take_linear_time() {
    for text in ["<", ">", "<a", "<red>", "</red>", "<red></red>"] {
        let text = text.repeat(200_000);
        let plain = plain_text(&text, &colors());
        assert!(plain.len() <= text.len());
    }
}

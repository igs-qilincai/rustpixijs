// Based on PixiJS v8.24.0 src/scene/text-html/__tests__
// (MIT, see THIRD_PARTY_NOTICES.md). Measure the visible lines and styles
// with a fixed font instead of comparing intermediate XHTML or CSS strings.
mod common;
#[path = "html_text/view.rs"]
mod view;

use std::rc::Rc;

use rpixi_text::font::{FontDescriptor, FontLibrary};
use rpixi_text::html_text::layout_html_text;
use rpixi_text::layout::TextLayout;
use rpixi_text::style::{DropShadow, FontStyle, TagStyle, TextAlign, TextStyle, WhiteSpace};

fn fonts() -> FontLibrary {
    let mut fonts = FontLibrary::new();
    fonts
        .add(
            include_bytes!("fonts/RpixiTestSans.ttf").to_vec(),
            &FontDescriptor::default(),
        )
        .unwrap();
    fonts
}

fn style() -> TextStyle {
    TextStyle {
        font_family: vec!["Rpixi Test Sans".into()],
        font_size: 20.,
        ..TextStyle::default()
    }
}

fn lines(layout: &TextLayout) -> Vec<&str> {
    layout
        .lines
        .iter()
        .map(|line| layout.line_text(line))
        .collect()
}

fn span<'a>(layout: &'a TextLayout, text: &str) -> &'a TextStyle {
    let span = layout
        .spans
        .iter()
        .find(|span| layout.span_text(span) == text)
        .unwrap_or_else(|| panic!("missing {text:?} in {:?}", layout.text));
    layout.style(span).unwrap()
}

#[test]
fn measured_content_has_a_size_and_empty_markup_has_none() {
    let mut fonts = fonts();
    let set = style();
    let layout = layout_html_text(&mut fonts, "A sample", &set).unwrap();
    assert!(layout.width > 0. && layout.height > 0.);
    for text in ["", "<span></span>", "<broken"] {
        let empty = layout_html_text(&mut fonts, text, &set).unwrap();
        assert_eq!((empty.width, empty.height), (0., 0.));
        let wrapped = TextStyle {
            word_wrap: true,
            drop_shadow: Some(DropShadow::default()),
            ..set.clone()
        };
        let empty = layout_html_text(&mut fonts, text, &wrapped).unwrap();
        assert_eq!((empty.width, empty.height), (0., 0.));
    }
}

#[test]
fn html_styles_and_shadow_can_be_cloned_and_overridden_independently() {
    let original = TextStyle {
        font_size: 21.,
        drop_shadow: Some(DropShadow {
            distance: 7.,
            ..DropShadow::default()
        }),
        tag_styles: Some(Rc::new([(
            "strong".into(),
            TagStyle {
                font_weight: Some(800),
                ..TagStyle::default()
            },
        )])),
        ..style()
    };
    let mut copy = original.clone();
    copy.font_size = 26.;
    copy.drop_shadow.as_mut().unwrap().distance = 4.;
    Rc::make_mut(copy.tag_styles.as_mut().unwrap())[0]
        .1
        .font_weight = Some(900);
    let mut fonts = fonts();
    for (set, size, dist, weight) in [(&original, 21., 7., 800), (&copy, 26., 4., 900)] {
        let layout = layout_html_text(&mut fonts, "<strong>abc</strong>", set).unwrap();
        let run = span(&layout, "abc");
        assert_eq!((run.font_size, run.font_weight), (size, weight));
        assert_eq!(run.drop_shadow.as_ref().unwrap().distance, dist);
    }
}

#[test]
fn font_families_come_from_the_style_the_tag_and_the_inline_declaration() {
    let mut fonts = fonts();
    let set = TextStyle {
        font_family: vec!["Rpixi Test Sans".into(), "Fallback".into()],
        tag_styles: Some(Rc::new([(
            "em".into(),
            TagStyle {
                font_family: Some(vec!["Tagged".into()]),
                ..TagStyle::default()
            },
        )])),
        ..style()
    };
    let markup = r#"a<em>b<span id="c" style="font-family:'Two Words', serif;">c</span>d</em>e"#;
    let layout = layout_html_text(&mut fonts, markup, &set).unwrap();
    for run in ["a", "e"] {
        assert_eq!(
            span(&layout, run).font_family,
            ["Rpixi Test Sans", "Fallback"]
        );
    }
    for run in ["b", "d"] {
        assert_eq!(span(&layout, run).font_family, ["Tagged"]);
    }
    assert_eq!(span(&layout, "c").font_family, ["Two Words", "serif"]);
    assert_eq!(span(&layout, "c").font_style, FontStyle::Italic);
}

#[test]
fn a_greater_than_sign_in_a_quoted_attribute_does_not_end_the_tag() {
    let mut fonts = fonts();
    for markup in [
        r#"<span title="3 > 2" style="font-weight: bold">y</span>"#,
        r#"<span title='3 > 2' style='font-weight: bold'>y</span>"#,
        r#"<span title="broken<b>y</b>"#,
    ] {
        let layout = layout_html_text(&mut fonts, markup, &style()).unwrap();
        assert_eq!(layout.text, "y");
        assert_eq!(span(&layout, "y").font_weight, 700);
    }
    let markup = r#"<span style="font-family: 'a > b'; font-weight: bold">y</span>"#;
    let layout = layout_html_text(&mut fonts, markup, &style()).unwrap();
    assert_eq!(layout.text, "y");
    assert_eq!(span(&layout, "y").font_family, ["a > b"]);
    assert_eq!(span(&layout, "y").font_weight, 700);
}

#[test]
fn inline_styles_inherit_and_end_at_the_matching_tag() {
    let mut fonts = fonts();
    let markup = r#"<b>A<i>B</i><span STYLE = 'color: #336699; font-size: 150%; font-weight: 300;'>C<span style="font-size:0.5em">D</span></span>E</b><strong>F</strong><em>G</em>H"#;
    let layout = layout_html_text(&mut fonts, markup, &style()).unwrap();
    assert_eq!(layout.text, "ABCDEFGH");
    assert_eq!(span(&layout, "A").font_weight, 700);
    assert_eq!(span(&layout, "B").font_style, FontStyle::Italic);
    assert_eq!(span(&layout, "B").font_weight, 700);
    assert_eq!(span(&layout, "C").font_size, 30.);
    assert_eq!(span(&layout, "C").font_weight, 300);
    assert_eq!(span(&layout, "D").font_size, 15.);
    assert_eq!(span(&layout, "D").fill.color, [0.2, 0.4, 0.6]);
    assert_eq!(span(&layout, "E").font_size, 20.);
    assert_eq!(span(&layout, "E").font_weight, 700);
    assert_eq!(span(&layout, "F").font_weight, 700);
    assert_eq!(span(&layout, "G").font_style, FontStyle::Italic);
    assert_eq!(span(&layout, "H").font_style, FontStyle::Normal);
    assert_eq!(span(&layout, "H").font_weight, 400);
}

#[test]
fn breaks_entities_and_paragraphs_are_text_not_tags() {
    let mut fonts = fonts();
    let set = style();
    let cases = &[
        ("A<br>B<BR>C<Br>D", &["A", "B", "C", "D"][..]),
        ("a&nbsp;b&NBSP;c&Nbsp;d", &["a\u{a0}b\u{a0}c\u{a0}d"][..]),
        ("A<br/>B<br />C", &["A", "B", "C"][..]),
        ("<p>A</p><p>B</p>C", &["A", "B", "C"][..]),
        ("A&lt;b&gt;&amp;&#65;&#x42;&lt;/b&gt;", &["A<b>&AB</b>"][..]),
        (
            "<b>A<br>B&nbsp;C<broken<p>D</p><br>E",
            &["A", "B\u{a0}C", "D", "E"][..],
        ),
    ];
    for &(markup, expected) in cases {
        let layout = layout_html_text(&mut fonts, markup, &set).unwrap();
        assert_eq!(lines(&layout), expected, "{markup}");
    }
    let normal = TextStyle {
        white_space: WhiteSpace::Normal,
        ..set
    };
    let layout = layout_html_text(&mut fonts, "x\ny<br>z", &normal).unwrap();
    assert_eq!(lines(&layout), ["x y", "z"]);
}

#[test]
fn broken_tags_leave_the_visible_text_and_valid_formatting() {
    let mut fonts = fonts();
    let set = style();
    for (markup, expected) in [
        ("text <broken after", "text "),
        ("<b>first</b><broken<p>second</p>", "firstsecond"),
        (
            r#"<u id="x">first</u><span id="oops"<p>second</p>"#,
            "firstsecond",
        ),
        ("<span>abc</span><broken", "abc"),
        ("<broken<another<em>ok</em>", "ok"),
        ("<broken<another<unfinished", ""),
        ("", ""),
        ("Just plain text", "Just plain text"),
    ] {
        assert_eq!(
            layout_html_text(&mut fonts, markup, &set).unwrap().text,
            expected
        );
    }
    let fixed=layout_html_text(&mut fonts,r#"a<bad<strong>b</strong><bad id="x"<em>c</em><span data-id="x" style="color:red">d</span>"#,&set).unwrap();
    assert_eq!(fixed.text, "abcd");
    assert_eq!(span(&fixed, "b").font_weight, 700);
    assert_eq!(span(&fixed, "c").font_style, FontStyle::Italic);
    assert_eq!(span(&fixed, "d").fill.color, [1., 0., 0.]);
}

#[test]
fn invalid_declarations_do_not_erase_valid_ones() {
    let text = r#"<span title="style='color: red'" style='font-size:13px;font-size:NaN; color:blue;color:invalid;font-weight:0'>ok</span>"#;
    let layout = layout_html_text(&mut fonts(), text, &style()).unwrap();
    let run = span(&layout, "ok");
    assert_eq!(run.font_size, 13.);
    assert_eq!(run.fill.color, [0., 0., 1.]);
    assert_eq!(run.font_weight, 400);
}

#[test]
fn alignment_and_padding_do_not_inflate_wrap_width() {
    let mut fonts = fonts();
    let mut set = TextStyle {
        word_wrap: true,
        word_wrap_width: 500.,
        ..style()
    };
    let text = "<b>Short</b> text";
    let width = layout_html_text(&mut fonts, text, &set).unwrap().width;
    assert!(width > 0. && width < set.word_wrap_width);
    set.padding = 40.;
    for align in [TextAlign::Center, TextAlign::Right, TextAlign::Left] {
        set.align = align;
        let layout = layout_html_text(&mut fonts, text, &set).unwrap();
        assert_eq!(layout.width, width);
    }
}

#[test]
fn updating_as_ordinary_text_restores_the_plain_text_parser() {
    let mut fonts = fonts();
    let mut layout = layout_html_text(&mut fonts, "<b>ok</b>", &style()).unwrap();
    assert_eq!(layout.text, "ok");
    layout.update(&mut fonts, "<b>ok</b>", &style()).unwrap();
    assert_eq!(layout.text, "<b>ok</b>");
}

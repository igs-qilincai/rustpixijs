// Ported from PixiJS v8.24.0: src/scene/text/__tests__/TextStyle.test.ts and
// src/scene/text/canvas/__tests__/fontStringFromTextStyle.test.ts
//
// `TextStyle` is a plain value here. The cases about clones, about copies made by the constructor and by `_toObject`,
// and about the proxies of fill and stroke therefore all become assertions about `clone`.

use std::rc::Rc;

use rpixi_core::interface::{
    BlendMode, ColorStop, Filter, FilterProgram, Gradient, GradientKind, GradientOptions, LineCap,
    LineJoin, Paint, Pattern, Payload, PipeId, Texture, TextureId,
};
use rpixi_core::math::Point;
use rpixi_text::style::{
    DropShadow, FillStyle, FontStyle, FontVariant, StrokeStyle, StyleChange, TagStyle, TextAlign,
    TextBaseline, TextStyle, WhiteSpace, parse_font_families,
};

use crate::{BLUE, GREEN, RED, fill, filled, measure, stroke, tags};

#[test]
fn defaults_are_those_of_pixi() {
    let style = TextStyle::default();
    assert_eq!(style.font_family, ["Arial"]);
    assert_eq!(style.font_size, 26.0);
    assert_eq!(style.font_weight, 400);
    assert_eq!(style.font_style, FontStyle::Normal);
    assert_eq!(style.font_variant, FontVariant::Normal);
    assert_eq!(style.align, TextAlign::Left);
    assert_eq!(style.text_baseline, TextBaseline::Alphabetic);
    assert_eq!(style.white_space, WhiteSpace::Pre);
    assert!(!style.word_wrap && !style.break_words && !style.trim);
    assert_eq!(style.word_wrap_width, 100.0);
    let zero = [
        style.letter_spacing,
        style.line_height,
        style.leading,
        style.padding,
    ];
    assert_eq!(zero, [0.0; 4]);
    assert_eq!((style.fill.color, style.fill.alpha), ([0.0; 3], 1.0));
    assert!(style.stroke.is_none() && style.drop_shadow.is_none());
    assert!(style.filters.is_none() && style.tag_styles.is_none());

    let shadow = DropShadow::default();
    assert_eq!(
        (shadow.alpha, shadow.blur, shadow.distance),
        (1.0, 0.0, 5.0)
    );
    assert_eq!(shadow.angle, std::f32::consts::PI / 6.0);
    assert_eq!(shadow.color, [0.0; 3]);
}

/// `reset` is an assignment.
#[test]
fn reset_reverts_style_to_default() {
    let mut style = TextStyle {
        font_size: 1000.0,
        ..TextStyle::default()
    };
    assert_ne!(style, TextStyle::default());
    style = TextStyle {
        font_size: TextStyle::default().font_size,
        ..style
    };
    assert_eq!(style, TextStyle::default());
}

fn georgia() -> TextStyle {
    TextStyle {
        align: TextAlign::Center,
        break_words: true,
        font_family: vec!["Georgia".to_owned()],
        font_size: 48.0,
        font_style: FontStyle::Italic,
        font_variant: FontVariant::SmallCaps,
        font_weight: 700,
        leading: 5.0,
        letter_spacing: 2.0,
        line_height: 30.0,
        padding: 10.0,
        text_baseline: TextBaseline::Top,
        trim: true,
        white_space: WhiteSpace::Normal,
        word_wrap: true,
        word_wrap_width: 200.0,
        ..TextStyle::default()
    }
}

/// Also `toObject > should return all basic properties`.
#[test]
fn should_clone_all_basic_properties() {
    let cloned = georgia().clone();
    assert_eq!(cloned.align, TextAlign::Center);
    assert!(cloned.break_words);
    assert_eq!(cloned.font_family, ["Georgia"]);
    assert_eq!(cloned.font_size, 48.0);
    assert_eq!(cloned.font_style, FontStyle::Italic);
    assert_eq!(cloned.font_variant, FontVariant::SmallCaps);
    assert_eq!(cloned.font_weight, 700);
    assert_eq!(cloned.leading, 5.0);
    assert_eq!(cloned.letter_spacing, 2.0);
    assert_eq!(cloned.line_height, 30.0);
    assert_eq!(cloned.padding, 10.0);
    assert_eq!(cloned.text_baseline, TextBaseline::Top);
    assert!(cloned.trim);
    assert_eq!(cloned.white_space, WhiteSpace::Normal);
    assert!(cloned.word_wrap);
    assert_eq!(cloned.word_wrap_width, 200.0);
    assert_eq!(cloned, georgia());
}

fn painted() -> TextStyle {
    TextStyle {
        font_size: 24.0,
        fill: FillStyle {
            alpha: 0.5,
            ..fill(RED)
        },
        stroke: Some(StrokeStyle {
            fill: fill(GREEN),
            ..stroke(3.0)
        }),
        drop_shadow: Some(DropShadow {
            alpha: 0.7,
            angle: 45.0,
            blur: 5.0,
            color: [0.2; 3],
            distance: 10.0,
        }),
        filters: Some(Rc::new([blank_filter()])),
        tag_styles: tags([
            ("red", filled(RED)),
            (
                "bold",
                TagStyle {
                    font_weight: Some(700),
                    ..TagStyle::default()
                },
            ),
        ]),
        ..TextStyle::default()
    }
}

fn blank_filter() -> Filter {
    let program = FilterProgram::Pipe {
        pipe: PipeId("test"),
        parameters: Payload::new(()),
    };
    Filter {
        blend: BlendMode::Add,
        padding: 4.0,
        ..Filter::new(program)
    }
}

/// Fill, stroke, shadow, filters and tag styles, in clones and in `toObject`.
#[test]
fn should_clone_paint_filters_and_tag_styles() {
    let (style, cloned) = (painted(), painted().clone());
    assert_eq!((cloned.fill.color, cloned.fill.alpha), (RED, 0.5));
    let stroke = cloned.stroke.as_ref().unwrap();
    assert_eq!((stroke.fill.color, stroke.width), (GREEN, 3.0));
    assert_eq!(cloned.drop_shadow, style.drop_shadow);
    assert_eq!(cloned.filters.as_ref().unwrap().len(), 1);
    let shared = style.clone();
    assert!(Rc::ptr_eq(
        shared.filters.as_ref().unwrap(),
        style.filters.as_ref().unwrap()
    ));
    assert_eq!(cloned.tag_style("red"), Some(&filled(RED)));
    assert_eq!(cloned.tag_style("bold").unwrap().font_weight, Some(700));
    assert!(cloned.tag_style("green").is_none());

    let empty = TextStyle::default().clone();
    assert!(empty.stroke.is_none() && empty.drop_shadow.is_none());
    assert!(empty.filters.is_none() && empty.tag_styles.is_none());
}

/// Both directions, which upstream also tests for copies made by the constructor and for the results of `_toObject`.
#[test]
fn should_create_independent_clone() {
    let change = |style: &mut TextStyle| {
        style.font_size = 48.0;
        style.fill.alpha = 0.3;
        style.fill.color = BLUE;
        style.stroke.as_mut().unwrap().width = 10.0;
        style.drop_shadow.as_mut().unwrap().blur = 20.0;
        let mut styles = style.tag_styles.as_deref().unwrap().to_vec();
        styles.push(("blue".to_owned(), filled(BLUE)));
        style.tag_styles = Some(styles.into());
    };
    let original = TextStyle {
        filters: None,
        ..painted()
    };
    let mut cloned = original.clone();
    change(&mut cloned);
    assert_eq!(
        original,
        TextStyle {
            filters: None,
            ..painted()
        }
    );
    assert!(original.tag_style("blue").is_none());

    let mut changed = original.clone();
    let cloned = changed.clone();
    change(&mut changed);
    assert_eq!(cloned, original);
    // What was changed is in later copies.
    let copy = changed.clone();
    assert_eq!((copy.fill.color, copy.fill.alpha), (BLUE, 0.3));
    assert_eq!(copy.stroke.unwrap().width, 10.0);
}

#[test]
fn should_assume_pixel_fonts() {
    let layout = |font_size| {
        measure(
            "Text",
            &TextStyle {
                font_size,
                ..TextStyle::default()
            },
        )
    };
    let (small, large) = (layout(1.0), layout(72.0));
    // An advance is a number of pixels for every pixel of the size.
    crate::assert_near(large.width, small.width * 72.0);
    assert_eq!(
        large.glyphs[0].raster(72.0, 1.0, None).0,
        large.glyphs[0].raster(72.0, 1.0, None).0
    );
}

/// The cases about families as an array or string, and about generic ones, which must not count as names of fonts.
#[test]
fn should_handle_multiple_fonts() {
    let expected = ["Race Display", "Arial", "sans-serif"];
    assert_eq!(
        parse_font_families("Race Display, Arial, sans-serif"),
        expected
    );
    assert_eq!(
        parse_font_families("Georgia,\"Arial\",sans-serif"),
        ["Georgia", "Arial", "sans-serif"]
    );
    assert_eq!(parse_font_families(" 'A b' ,, "), ["A b"]);

    for generic in [
        "serif",
        "sans-serif",
        "monospace",
        "cursive",
        "fantasy",
        "system-ui",
    ] {
        let style = TextStyle {
            font_family: parse_font_families(&format!("Georgia, {generic}")),
            ..TextStyle::default()
        };
        // Nothing has such a name, so the first loaded font is used.
        let expected = measure("Text", &TextStyle::default());
        assert_eq!(measure("Text", &style).glyphs, expected.glyphs);
    }
}

#[test]
fn should_keep_other_stroke_properties() {
    let style = TextStyle {
        stroke: Some(StrokeStyle {
            fill: fill(RED),
            width: 5.0,
            alignment: 0.5,
            cap: LineCap::Round,
            join: LineJoin::Round,
            miter_limit: 15.0,
            ..StrokeStyle::default()
        }),
        ..TextStyle::default()
    };
    let stroke = style.clone().stroke.unwrap();
    assert_eq!((stroke.fill.color, stroke.fill.alpha), (RED, 1.0));
    assert_eq!((stroke.width, stroke.alignment), (5.0, 0.5));
    assert_eq!((stroke.cap, stroke.join), (LineCap::Round, LineJoin::Round));
    assert_eq!(stroke.miter_limit, 15.0);
    assert!(!stroke.pixel_line);
    // `defaultStrokeStyle`
    assert_eq!(StrokeStyle::default().width, 1.0);
}

fn pattern() -> Rc<Pattern> {
    Rc::new(Pattern::new(Texture::from(TextureId::default())))
}

/// `should convert fill object to FillPattern`
#[test]
fn patterns_can_fill_strokes() {
    let pattern = pattern();
    let style = TextStyle {
        stroke: Some(StrokeStyle {
            fill: FillStyle {
                paint: Paint::Pattern(pattern.clone()),
                ..FillStyle::default()
            },
            ..stroke(5.0)
        }),
        ..TextStyle::default()
    };
    let Paint::Pattern(kept) = style.clone().stroke.unwrap().fill.paint else {
        panic!("not a pattern");
    };
    assert!(Rc::ptr_eq(&kept, &pattern));
}

/// Upstream, every change gives a style a new key. The styles that differ here have different keys there.
#[test]
fn every_property_counts_when_comparing() {
    let gradient = || {
        let kind = GradientKind::Linear {
            start: Point::ZERO,
            end: Point::new(0.0, 1.0),
        };
        let stop = ColorStop {
            offset: 0.0,
            color: [1.0; 4],
        };
        Paint::Gradient(Rc::new(Gradient::new(
            kind,
            vec![stop],
            GradientOptions::default(),
        )))
    };
    type Change = fn(&mut TextStyle);
    let layout: [Change; 19] = [
        |style| style.font_family.push("B".to_owned()),
        |style| style.font_size += 1.0,
        |style| style.font_weight = 700,
        |style| style.font_style = FontStyle::Italic,
        |style| style.font_variant = FontVariant::SmallCaps,
        |style| style.letter_spacing = 1.0,
        |style| style.line_height = 1.0,
        |style| style.leading = 1.0,
        |style| style.align = TextAlign::Right,
        |style| style.text_baseline = TextBaseline::Top,
        |style| style.word_wrap = true,
        |style| style.word_wrap_width = 1.0,
        |style| style.break_words = true,
        |style| style.white_space = WhiteSpace::Normal,
        |style| style.line_break = rpixi_text::style::LineBreak::Unicode,
        |style| style.stroke = Some(stroke(2.0)),
        |style| style.drop_shadow = Some(DropShadow::default()),
        |style| style.tag_styles = tags([("a", TagStyle::default())]),
        |style| style.tag_styles = tags([("b", TagStyle::default()), ("a", TagStyle::default())]),
    ];
    let base = TextStyle::default();
    for (index, change) in layout.iter().enumerate() {
        let mut style = base.clone();
        change(&mut style);
        assert_eq!(style.change_from(&base), StyleChange::Layout, "{index}");
        assert_eq!(base.change_from(&style), StyleChange::Layout, "{index}");
        assert_eq!(style.change_from(&style.clone()), StyleChange::None);
        assert_ne!(style, base);
    }

    let base = TextStyle {
        tag_styles: tags([("a", filled(RED))]),
        ..painted()
    };
    let paint: [&dyn Fn(&mut TextStyle); 13] = [
        &|style| style.fill.color = BLUE,
        &|style| style.fill.alpha = 0.1,
        &|style| style.fill.paint = gradient(),
        &|style| style.fill.paint = Paint::Pattern(pattern()),
        &|style| style.stroke.as_mut().unwrap().fill.color = BLUE,
        &|style| style.stroke.as_mut().unwrap().join = LineJoin::Round,
        &|style| style.stroke.as_mut().unwrap().miter_limit = 1.0,
        &|style| style.drop_shadow.as_mut().unwrap().color = BLUE,
        &|style| style.drop_shadow.as_mut().unwrap().blur = 1.0,
        &|style| style.drop_shadow.as_mut().unwrap().angle = 1.0,
        &|style| style.padding = 1.0,
        &|style| style.filters = Some(Rc::new([blank_filter()])),
        &|style| style.tag_styles = tags([("a", filled(BLUE))]),
    ];
    for (index, change) in paint.iter().enumerate() {
        let mut style = base.clone();
        change(&mut style);
        assert_eq!(style.change_from(&base), StyleChange::Paint, "{index}");
        assert_eq!(style.change_from(&style.clone()), StyleChange::None);
        assert_ne!(style, base);
    }
    let same = TextStyle {
        filters: base.filters.clone(),
        tag_styles: tags([("a", filled(RED))]),
        ..painted()
    };
    assert_eq!(same, base);
}

/// `_getFinalPadding`
#[test]
fn filters_add_their_padding() {
    let style = |padding, filters: usize| TextStyle {
        padding,
        filters: Some(vec![blank_filter(); filters].into()),
        ..TextStyle::default()
    };
    assert_eq!(style(3.0, 0).total_padding(), 3.0);
    assert_eq!(style(3.0, 2).total_padding(), 8.0);
    assert_eq!(style(9.0, 2).total_padding(), 9.0);
    assert_eq!(style(f32::NAN, 0).total_padding(), 0.0);
}

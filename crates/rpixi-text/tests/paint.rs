//! What a renderer is told about a layout: order of the images, overlaps and bounds.

use std::rc::Rc;

use rpixi_core::interface::{FillStyle, Gradient, GradientKind, GradientOptions, Paint};
use rpixi_core::math::Point;
use rpixi_text::font::{FontDescriptor, FontLibrary};
use rpixi_text::layout::{TextLayout, layout_text};
use rpixi_text::paint::{Compositing, GlyphPart, ImageBox};
use rpixi_text::raster::rasterize;
use rpixi_text::style::{DropShadow, GradientArea, StrokeStyle, StyleChange, TagStyle, TextStyle};

fn library() -> FontLibrary {
    let mut fonts = FontLibrary::new();
    for name in ["RpixiTestSans.ttf", "RpixiTestTC.otf"] {
        let directory = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fonts");
        let data = std::fs::read(directory.join(name)).unwrap();
        fonts.add(data, &FontDescriptor::default()).unwrap();
    }
    fonts
}

fn style() -> TextStyle {
    TextStyle {
        font_family: vec!["Rpixi Test Sans".to_owned(), "Rpixi Test TC".to_owned()],
        font_size: 40.0,
        ..TextStyle::default()
    }
}

fn stroke(width: f32) -> Option<StrokeStyle> {
    Some(StrokeStyle {
        width,
        ..StrokeStyle::default()
    })
}

fn shadow(blur: f32) -> Option<DropShadow> {
    Some(DropShadow {
        blur,
        distance: 10.0,
        angle: 0.0,
        ..DropShadow::default()
    })
}

fn vertical_gradient() -> Gradient {
    let kind = GradientKind::Linear {
        start: Point::ZERO,
        end: Point::new(0.0, 1.0),
    };
    Gradient::new(kind, Vec::new(), GradientOptions::default())
}

fn tagged(tag: TagStyle) -> TextStyle {
    TextStyle {
        tag_styles: Some(Rc::new([("a".to_owned(), tag)])),
        ..style()
    }
}

fn compositing(text: &str, style: &TextStyle) -> Compositing {
    let mut fonts = library();
    let layout = layout_text(&mut fonts, text, style).unwrap();
    layout.compositing(&mut fonts)
}

/// Gradients that span a line need the one that a glyph belongs to.
#[test]
fn images_name_their_line() {
    let mut fonts = library();
    let layout = layout_text(&mut fonts, "a\nb", &style()).unwrap();
    let lines: Vec<_> = layout.draws(1.0).map(|draw| draw.line).collect();
    assert_eq!(lines.len(), 2);
    for (line, expected) in lines.into_iter().zip(&layout.lines) {
        assert!(std::ptr::eq(line, expected));
    }
}

#[test]
fn separate_glyphs_are_drawn_directly() {
    // The boxes of some of these letters overlap, but not the letters.
    for text in [
        "",
        "Hello",
        "AVATAR To Ty, fjord",
        "獲得100枚金幣",
        "two\nlines",
    ] {
        assert_eq!(compositing(text, &style()), Compositing::Direct, "{text}");
    }
}

#[test]
fn overlapping_glyphs_need_a_texture_when_blended() {
    let tight = TextStyle {
        letter_spacing: -15.0,
        ..style()
    };
    assert_eq!(compositing("Hello", &tight), Compositing::WhenBlended);
    let low = TextStyle {
        line_height: 10.0,
        ..style()
    };
    assert_eq!(compositing("Hello", &low), Compositing::Direct);
    assert_eq!(compositing("Hello\nHello", &low), Compositing::WhenBlended);
}

#[test]
fn strokes_and_sharp_shadows_need_a_texture_when_blended() {
    let stroked = TextStyle {
        stroke: stroke(2.0),
        ..style()
    };
    let shadowed = TextStyle {
        drop_shadow: shadow(0.0),
        ..style()
    };
    let in_tag = tagged(TagStyle {
        stroke: Some(stroke(2.0)),
        ..TagStyle::default()
    });
    assert_eq!(compositing("I", &stroked), Compositing::WhenBlended);
    assert_eq!(compositing("I", &shadowed), Compositing::WhenBlended);
    assert_eq!(compositing("I<a>I</a>", &in_tag), Compositing::WhenBlended);
    assert_eq!(compositing("I I", &in_tag), Compositing::Direct);
    let invisible = TextStyle {
        stroke: stroke(0.0),
        ..style()
    };
    assert_eq!(compositing("I", &invisible), Compositing::Direct);
}

#[test]
fn gradients_and_blurred_shadows_always_need_a_texture() {
    let gradient = FillStyle {
        paint: Paint::Gradient(Rc::new(vertical_gradient())),
        ..FillStyle::default()
    };
    let filled = TextStyle {
        fill: gradient.clone(),
        ..style()
    };
    let stroked = TextStyle {
        stroke: Some(StrokeStyle {
            fill: gradient.clone(),
            ..StrokeStyle::default()
        }),
        ..style()
    };
    let blurred = TextStyle {
        drop_shadow: shadow(3.0),
        ..style()
    };
    let faint = TextStyle {
        drop_shadow: shadow(0.0).map(|shadow| DropShadow {
            alpha: 0.5,
            ..shadow
        }),
        ..style()
    };
    let in_tag = tagged(TagStyle {
        fill: Some(gradient),
        ..TagStyle::default()
    });
    for style in [&filled, &stroked, &blurred, &faint] {
        assert_eq!(compositing("I", style), Compositing::Always);
    }
    assert_eq!(compositing("I<a>I</a>", &in_tag), Compositing::Always);
}

#[test]
fn a_new_paint_reaches_every_style() {
    let mut fonts = library();
    let color = |red| FillStyle {
        color: [red, 0.0, 0.0],
        ..FillStyle::default()
    };
    let tags = |outer, inner| {
        let tag = |fill| TagStyle {
            font_size: Some(30.0),
            fill: Some(color(fill)),
            ..TagStyle::default()
        };
        // "b" has no fill, so it has that of "a", "c" or the text.
        let plain = TagStyle {
            letter_spacing: Some(1.0),
            ..TagStyle::default()
        };
        [("a", tag(outer)), ("b", plain), ("c", tag(inner))]
            .map(|(name, tag)| (name.to_owned(), tag))
    };
    let before = TextStyle {
        fill: color(0.1),
        stroke: stroke(2.0),
        drop_shadow: shadow(1.0),
        tag_styles: Some(Rc::new(tags(0.2, 0.3))),
        ..style()
    };
    let after = TextStyle {
        fill: color(0.4),
        stroke: Some(StrokeStyle {
            fill: color(0.5),
            ..before.stroke.clone().unwrap()
        }),
        drop_shadow: Some(DropShadow {
            alpha: 0.5,
            ..before.drop_shadow.unwrap()
        }),
        padding: 3.0,
        trim: true,
        filters: Some(Rc::new([])),
        gradient_area: Some(GradientArea {
            offset: Point::new(1.0, 2.0),
            size: None,
        }),
        tag_styles: Some(Rc::new(tags(0.6, 0.7))),
        ..before.clone()
    };
    let text = "1<a>2<b>3<c>4</c></b></a><b>5</b>";
    let mut layout = layout_text(&mut fonts, text, &before).unwrap();
    assert_eq!(
        layout.update(&mut fonts, text, &after).unwrap(),
        StyleChange::Paint
    );
    assert_eq!(layout.base_style(), Some(&after));
    let fresh = layout_text(&mut fonts, text, &after).unwrap();
    assert_eq!(layout.spans, fresh.spans);
    let reds = |layout: &TextLayout| -> Vec<f32> {
        let styles = layout.spans.iter().map(|span| layout.style(span).unwrap());
        styles.map(|style| style.fill.color[0]).collect()
    };
    assert_eq!(reds(&layout), [0.4, 0.6, 0.6, 0.7, 0.4]);
    assert_eq!(reds(&fresh), reds(&layout));
    for (span, other) in layout.spans.iter().zip(&fresh.spans) {
        assert_eq!(layout.style(span), fresh.style(other));
    }
}

/// As in `CanvasTextGenerator`: all shadows first, and the fill of a line after its strokes.
#[test]
fn images_come_in_the_order_of_drawing() {
    let mut fonts = library();
    let style = TextStyle {
        stroke: stroke(2.0),
        drop_shadow: shadow(0.0),
        ..style()
    };
    let layout = layout_text(&mut fonts, "a b\nc", &style).unwrap();
    let order: Vec<(bool, GlyphPart, usize)> = layout
        .draws(1.0)
        .map(|draw| {
            let line = usize::from(draw.y as f32 > layout.line_height);
            (draw.is_shadow, draw.part, line)
        })
        .collect();
    let mut expected = Vec::new();
    for is_shadow in [true, false] {
        // The space between the letters has no image.
        for (line, count) in [(0, 2), (1, 1)] {
            for part in [GlyphPart::Stroke, GlyphPart::Fill] {
                expected.extend(vec![(is_shadow, part, line); count]);
            }
        }
    }
    assert_eq!(order, expected);
}

/// Chrome puts the glyphs of shadows on whole pixels as well, after adding the offset.
#[test]
fn glyphs_of_shadows_stand_on_whole_pixels() {
    let mut fonts = library();
    for distance in [0.0, 2.5, 5.0, 7.9] {
        let style = TextStyle {
            drop_shadow: shadow(0.0).map(|shadow| DropShadow {
                distance,
                angle: 0.5,
                ..shadow
            }),
            ..style()
        };
        let layout = layout_text(&mut fonts, "ab\nc", &style).unwrap();
        let offset = style.drop_shadow.as_ref().unwrap().offset();
        for resolution in [1.0, 1.5] {
            let draws: Vec<_> = layout.draws(resolution).collect();
            let (shadows, letters) = draws.split_at(draws.len() / 2);
            for (shadow, glyph) in shadows.iter().zip(&layout.glyphs) {
                assert!(shadow.is_shadow);
                let y = ((glyph.y + offset.y) * resolution).round();
                assert_eq!(shadow.y as f32, y);
                // Between two pixels, the image is another one.
                let x = (glyph.x + offset.x) * resolution;
                assert!((x - shadow.x as f32).abs() <= 1.0);
            }
            let has_same_images = shadows.iter().zip(letters).all(|(a, b)| a.key == b.key);
            assert_eq!(has_same_images, distance == 0.0);
        }
    }
}

#[test]
fn drawn_bounds_include_shadows_and_their_blur() {
    let mut fonts = library();
    let mut bounds = |drop_shadow, resolution| {
        let style = TextStyle {
            drop_shadow,
            ..style()
        };
        let layout: TextLayout = layout_text(&mut fonts, "H", &style).unwrap();
        let image_of = |key: &_| rasterize(&mut fonts, key).as_ref().map(ImageBox::from);
        layout.drawn_bounds(resolution, image_of).unwrap()
    };
    let plain = bounds(None, 1.0);
    assert!(plain.width > 20.0 && plain.width < 40.0 && plain.height > 20.0 && plain.height < 40.0);

    let sharp = bounds(shadow(0.0), 1.0);
    assert_eq!((sharp.x, sharp.y), (plain.x, plain.y));
    assert_eq!(
        (sharp.width, sharp.height),
        (plain.width + 10.0, plain.height)
    );

    // 1.5 times the blur, rounded up to pixels.
    let blurred = bounds(shadow(3.0), 1.0);
    assert_eq!(blurred.y, plain.y - 5.0);
    assert_eq!(blurred.x + blurred.width, sharp.x + sharp.width + 5.0);
    assert_eq!(blurred.height, plain.height + 10.0);
    let fine = bounds(shadow(3.0), 2.0);
    assert!((fine.y - (plain.y - 4.5)).abs() <= 0.5);
    assert!((fine.width - blurred.width).abs() <= 1.5);

    let layout = layout_text(&mut fonts, "", &style()).unwrap();
    assert!(layout.drawn_bounds(1.0, |_| None).is_none());
    assert!(layout.drawn_bounds(f32::NAN, |_| None).is_none());
}

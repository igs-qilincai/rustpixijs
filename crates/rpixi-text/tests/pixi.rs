//! Compares with what PixiJS computed in Chrome for the same fonts. `eval/pixi.mjs` recorded it, and `PIXI_CASES` names
//! another recording to use.

use std::ops::Range;
use std::rc::Rc;

use rpixi_core::interface::{
    ColorStop, FillStyle, Gradient, GradientKind, GradientOptions, Paint, StrokeStyle, TextureSpace,
};
use rpixi_core::math::Point;
use rpixi_text::bitmap_layout::BitmapTextLayout;
use rpixi_text::dynamic_font::{DynamicBitmapFont, DynamicFontOptions};
use rpixi_text::font::{FontDescriptor, FontLibrary};
use rpixi_text::layout::{TextLayout, TextLine, TextSpan, layout_text};
use rpixi_text::paint::{GlyphPart, ImageBox};
use rpixi_text::raster::rasterize;
use rpixi_text::split::TextSplit;
use rpixi_text::style::{
    DropShadow, FontStyle, FontVariant, TagStyle, TextAlign, TextBaseline, TextStyle, WhiteSpace,
};
use serde_json::{Value, json};

fn library() -> FontLibrary {
    let mut fonts = FontLibrary::new();
    for name in [
        "RpixiTestSans.ttf",
        "RpixiTestTC.otf",
        "RpixiTestVariable.ttf",
        "RpixiTestSized.ttf",
        "RpixiTestOptical.ttf",
        "RpixiTestHebrew.ttf",
        "RpixiTestEmoji.ttf",
    ] {
        let directory = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fonts");
        let data = std::fs::read(directory.join(name)).unwrap();
        fonts.add(data, &FontDescriptor::default()).unwrap();
    }
    fonts
}

fn cases(group: &str) -> Vec<Value> {
    let default = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/pixi.json");
    let path = std::env::var("PIXI_CASES").unwrap_or_else(|_| default.to_owned());
    let mut file: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    let Value::Array(mut cases) = file[group].take() else {
        panic!("no cases for {group}");
    };
    assert!(!cases.is_empty());
    cases.retain(|case| {
        !case["text"]
            .as_str()
            .is_some_and(|text| deviates(text, &case["style"]))
    });
    cases
}

/// Whether `docs/DEVIATIONS.md` says that the text is different.
fn deviates(text: &str, style: &Value) -> bool {
    // PixiJS measures ligatures that it does not draw. In the other fonts, these are as wide as their letters.
    let options = style.to_string();
    let has_ligatures = text.contains("office")
        && options.contains("letterSpacing")
        && options.contains("Rpixi Test Optical");
    // Chrome orders words between tabs on their own. Without italics, that changes no width.
    let has_other_order =
        text.contains('\t') && runs_to_the_left(text) && style["fontStyle"].is_string();
    has_smaller_emoji(text, style) || has_ligatures || has_other_order
}

/// Chrome cuts the size of color fonts off to 1/64 pixel.
fn has_smaller_emoji(text: &str, style: &Value) -> bool {
    let size = style["fontSize"].as_f64().unwrap_or(0.0);
    size * 64.0 % 1.0 != 0.0 && text.contains(is_emoji)
}

fn is_emoji(c: char) -> bool {
    matches!(c, '\u{2764}' | '\u{1F000}'..='\u{1FFFF}')
}

fn number(value: &Value) -> f32 {
    value.as_f64().unwrap() as f32
}

fn numbers(value: &Value) -> Vec<f32> {
    list(value).iter().map(number).collect()
}

fn text(value: &Value) -> &str {
    value.as_str().unwrap()
}

fn list(value: &Value) -> &[Value] {
    value.as_array().unwrap()
}

fn strings(value: &Value) -> Vec<&str> {
    list(value).iter().map(text).collect()
}

fn point(value: &Value) -> Point {
    Point::new(number(&value["x"]), number(&value["y"]))
}

fn families(value: &Value) -> Vec<String> {
    strings(value).into_iter().map(str::to_owned).collect()
}

fn gradient(value: &Value) -> Paint {
    let kind = if value["type"] == "radial" {
        GradientKind::Radial {
            center: point(&value["center"]),
            inner_radius: number(&value["innerRadius"]),
            outer_center: point(&value["outerCenter"]),
            outer_radius: number(&value["outerRadius"]),
            scale: 1.0,
            rotation: 0.0,
        }
    } else {
        GradientKind::Linear {
            start: point(&value["start"]),
            end: point(&value["end"]),
        }
    };
    let stop = |value: &Value| ColorStop {
        offset: number(&value["offset"]),
        color: [1.0, 0.5, 0.0, 1.0],
    };
    let options = GradientOptions {
        space: if value["textureSpace"] == "global" {
            TextureSpace::Global
        } else {
            TextureSpace::Local
        },
        ..GradientOptions::default()
    };
    let stops = list(&value["colorStops"]).iter().map(stop).collect();
    Paint::Gradient(Rc::new(Gradient::new(kind, stops, options)))
}

fn fill(value: &Value) -> FillStyle {
    let paint = value.get("gradient").map_or(Paint::Solid, gradient);
    FillStyle {
        paint,
        ..FillStyle::default()
    }
}

fn stroke(value: &Value) -> StrokeStyle {
    StrokeStyle {
        width: number(&value["width"]),
        fill: fill(value),
        ..StrokeStyle::default()
    }
}

fn style(value: &Value) -> TextStyle {
    let mut style = TextStyle::default();
    for (name, value) in value.as_object().unwrap() {
        match name.as_str() {
            "fontFamily" => style.font_family = families(value),
            "fontSize" => style.font_size = number(value),
            "fontWeight" => style.font_weight = text(value).parse().unwrap(),
            "fontStyle" => style.font_style = FontStyle::Italic,
            "fontVariant" => style.font_variant = FontVariant::SmallCaps,
            "letterSpacing" => style.letter_spacing = number(value),
            "lineHeight" => style.line_height = number(value),
            "leading" => style.leading = number(value),
            "padding" => style.padding = number(value),
            "trim" => style.trim = true,
            "fill" => style.fill = fill(value),
            "stroke" => style.stroke = Some(stroke(value)),
            "dropShadow" => {
                style.drop_shadow = Some(DropShadow {
                    distance: number(&value["distance"]),
                    angle: number(&value["angle"]),
                    ..DropShadow::default()
                });
            }
            "align" => {
                style.align = match text(value) {
                    "center" => TextAlign::Center,
                    "right" => TextAlign::Right,
                    _ => TextAlign::Justify,
                }
            }
            "wordWrap" => style.word_wrap = true,
            "wordWrapWidth" => style.word_wrap_width = number(value),
            "breakWords" => style.break_words = value == true,
            "whiteSpace" => {
                style.white_space = match text(value) {
                    "normal" => WhiteSpace::Normal,
                    "pre-line" => WhiteSpace::PreLine,
                    _ => WhiteSpace::Pre,
                }
            }
            "textBaseline" => style.text_baseline = baseline_named(text(value)),
            "tagStyles" => {
                let tags = value.as_object().unwrap().iter();
                style.tag_styles = Some(
                    tags.map(|(name, tag)| (name.clone(), tag_style(tag)))
                        .collect(),
                );
            }
            _ => panic!("unknown property {name}"),
        }
    }
    style
}

fn baseline_named(name: &str) -> TextBaseline {
    match name {
        "top" => TextBaseline::Top,
        "hanging" => TextBaseline::Hanging,
        "middle" => TextBaseline::Middle,
        "ideographic" => TextBaseline::Ideographic,
        "bottom" => TextBaseline::Bottom,
        _ => TextBaseline::Alphabetic,
    }
}

fn tag_style(value: &Value) -> TagStyle {
    TagStyle {
        font_weight: value
            .get("fontWeight")
            .map(|value| text(value).parse().unwrap()),
        font_style: value.get("fontStyle").map(|_| FontStyle::Italic),
        font_variant: value.get("fontVariant").map(|_| FontVariant::SmallCaps),
        text_baseline: value
            .get("textBaseline")
            .map(|value| baseline_named(text(value))),
        drop_shadow: value.get("dropShadow").map(|value| {
            Some(DropShadow {
                distance: number(&value["distance"]),
                angle: number(&value["angle"]),
                ..DropShadow::default()
            })
        }),
        font_size: value.get("fontSize").map(number),
        letter_spacing: value.get("letterSpacing").map(number),
        line_height: value.get("lineHeight").map(number),
        font_family: value.get("fontFamily").map(families),
        stroke: value.get("stroke").map(|value| Some(stroke(value))),
        fill: value.get("fill").map(fill),
    }
}

/// Collects differences instead of stopping at the first one.
#[derive(Default)]
struct Comparison {
    cases: usize,
    values: usize,
    largest: (f32, String),
    errors: Vec<String>,
}

impl Comparison {
    fn near(&mut self, what: &str, tolerance: f32, actual: &[f32], expected: &[f32]) {
        if actual.len() != expected.len() {
            self.errors
                .push(format!("{what}: {actual:?}, PixiJS {expected:?}"));
            return;
        }
        self.values += actual.len();
        for (a, b) in actual.iter().zip(expected) {
            let difference = (a - b).abs();
            if difference > tolerance || difference.is_nan() {
                self.errors
                    .push(format!("{what}: {actual:?}, PixiJS {expected:?}"));
                return;
            }
            if difference > self.largest.0 {
                self.largest = (difference, what.to_owned());
            }
        }
    }

    fn same<T: PartialEq + std::fmt::Debug>(&mut self, what: &str, actual: T, expected: T) -> bool {
        let is_same = actual == expected;
        if !is_same {
            self.errors
                .push(format!("{what}: {actual:?}, PixiJS {expected:?}"));
        }
        is_same
    }

    /// Ends a case. Only its first difference counts.
    fn end(&mut self, errors: usize, case: &Value) {
        self.cases += 1;
        if self.errors.len() > errors {
            self.errors.truncate(errors + 1);
            let case = format!("  {} {}", case["text"], case["style"]);
            self.errors[errors].push_str(&format!("\n{case}"));
        }
    }

    fn finish(self, name: &str) {
        let Self {
            cases,
            values,
            largest,
            errors,
        } = self;
        println!(
            "{name}: {} of {cases} cases differ. {values} numbers, largest difference {} ({})",
            errors.len(),
            largest.0,
            largest.1
        );
        for error in errors.iter().take(12) {
            println!("{error}");
        }
        assert!(errors.is_empty(), "{name}");
    }
}

#[test]
fn baselines() {
    let mut fonts = library();
    let mut comparison = Comparison::default();
    for case in cases("baselines") {
        let baseline_of = |fonts: &mut FontLibrary, baseline| {
            let style = TextStyle {
                font_family: vec![text(&case["family"]).to_owned()],
                font_size: 100.0,
                text_baseline: baseline,
                ..TextStyle::default()
            };
            layout_text(fonts, "x", &style).unwrap().glyphs[0].y
        };
        let alphabetic = baseline_of(&mut fonts, TextBaseline::Alphabetic);
        for offset in list(&case["offsets"]) {
            let baseline = match text(&offset[0]) {
                "top" => TextBaseline::Top,
                "hanging" => TextBaseline::Hanging,
                "middle" => TextBaseline::Middle,
                "ideographic" => TextBaseline::Ideographic,
                _ => TextBaseline::Bottom,
            };
            let actual = baseline_of(&mut fonts, baseline) - alphabetic;
            let what = format!("{} {}", case["family"], offset[0]);
            comparison.near(&what, 0.005, &[actual], &[number(&offset[1])]);
        }
        comparison.cases += 1;
    }
    comparison.finish("baselines");
}

fn measured(name: &str) {
    let mut fonts = library();
    let mut comparison = Comparison::default();
    let mut layout = TextLayout::default();
    for case in cases(name) {
        let errors = comparison.errors.len();
        let mut style = style(&case["style"]);
        let expected = strings(&case["lines"]);
        let mut update = |style: &TextStyle| {
            layout
                .update(&mut fonts, text(&case["text"]), style)
                .unwrap();
            let lines = layout.lines.iter().map(|line| layout.line_text(line));
            let is_same = lines.clone().eq(expected.iter().copied());
            (is_same, lines.map(str::to_owned).collect::<Vec<_>>())
        };
        let (is_same, lines) = update(&style);
        if !is_same && style.word_wrap {
            // A line that fits exactly can be too long in PixiJS by a rounding error.
            style.word_wrap_width -= 1.0 / 256.0;
            let (is_same, others) = update(&style);
            // With emoji, it often is. Other lines of the same text may still fit, so that neither width is right.
            if !is_same && lines != others && text(&case["text"]).contains(is_emoji) {
                continue;
            }
        }
        let lines: Vec<&str> = layout
            .lines
            .iter()
            .map(|line| layout.line_text(line))
            .collect();
        comparison.same("lines", lines, expected);
        if let Some(runs) = case.get("runs") {
            let actual: Vec<Vec<&str>> = layout
                .lines
                .iter()
                .map(|line| {
                    let spans = layout.spans[line.spans.clone()].iter();
                    spans.map(|span| layout.span_text(span)).collect()
                })
                .collect();
            comparison.same("runs", actual, list(runs).iter().map(strings).collect());
            let of_lines =
                |value: fn(&TextLine) -> f32| layout.lines.iter().map(value).collect::<Vec<_>>();
            comparison.near(
                "heights",
                0.005,
                &of_lines(|line| line.height),
                &numbers(&case["heights"]),
            );
            comparison.near(
                "ascents",
                0.005,
                &of_lines(|line| line.ascent),
                &numbers(&case["ascents"]),
            );
        }
        let widths: Vec<f32> = layout.lines.iter().map(|line| line.width).collect();
        comparison.near("widths", 0.005, &widths, &numbers(&case["widths"]));
        let size = [
            layout.width,
            layout.height,
            layout.max_line_width,
            layout.line_height,
        ];
        let tolerance = stacked(layout.lines.len());
        comparison.near("size", tolerance, &size, &numbers(&case["size"]));
        let font = [layout.font_metrics.ascent, layout.font_metrics.descent];
        comparison.near("font", 0.005, &font, &numbers(&case["font"]));
        comparison.end(errors, &case);
    }
    comparison.finish(name);
}

#[test]
fn plain_text() {
    measured("measured");
}

/// Cases of larger recordings, in which a tenth of a pixel decides.
#[test]
fn full_lines_in_variable_fonts() {
    let mut fonts = library();
    for (text, style, expected) in [
        (
            "quick \n AVATAR état  mm (a)\nlazy ",
            json!({
                "fontFamily": ["Rpixi Test Variable"], "fontSize": 20, "fontStyle": "italic", "fontWeight": "700",
                "letterSpacing": 2.5, "whiteSpace": "pre", "wordWrap": true, "wordWrapWidth": 39, "breakWords": true,
            }),
            &[
                "qui", "ck", "", "AV", "AT", "AR", "éta", "t", "mm", "(a)", "laz", "y",
            ][..],
        ),
        (
            "supercalifragilistic",
            json!({
                "fontFamily": ["Rpixi Test Variable"], "fontSize": 33.5, "fontWeight": "700", "wordWrap": true,
                "wordWrapWidth": 165, "breakWords": true,
            }),
            &["supercali", "fragilistic"],
        ),
        (
            "100 mm<a>state-of-the-art  <b>quick </b>mm</a>lazy\t<a>mm\n</a>",
            json!({
                "fontFamily": ["Rpixi Test Variable"], "fontSize": 33.5, "fontWeight": "700", "whiteSpace": "pre",
                "wordWrap": true, "wordWrapWidth": 158, "breakWords": true,
                "tagStyles": { "a": { "fontSize": 10, "letterSpacing": 0 }, "b": { "fontSize": 24, "letterSpacing": 4 } },
            }),
            &["100 mmstate-", "of-the-art  quick", "mmlazy\tmm"],
        ),
    ] {
        let layout = layout_text(&mut fonts, text, &self::style(&style)).unwrap();
        let lines: Vec<&str> = layout
            .lines
            .iter()
            .map(|line| layout.line_text(line))
            .collect();
        assert_eq!(lines, expected);
    }
}

#[test]
fn tagged_text() {
    measured("tagged");
}

/// The tolerance for the height of some lines. Chrome rounds a few outlines to the next 1/64 unit, which adds up.
fn stacked(lines: usize) -> f32 {
    0.005 + 0.0005 * lines as f32
}

fn runs_to_the_left(text: &str) -> bool {
    text.contains(|c| matches!(c, '\u{590}'..='\u{5FF}'))
}

/// PixiJS draws text with letter spacing letter by letter, and justified text word by word, always from left to right.
fn is_set_from_the_left(text: &str, style: &TextStyle) -> bool {
    runs_to_the_left(text) && (style.letter_spacing != 0.0 || style.align == TextAlign::Justify)
}

/// Where the left end of the text at `range` is drawn.
fn position(layout: &TextLayout, span: &TextSpan, range: Range<usize>) -> Option<(f32, f32)> {
    let glyphs = layout.glyphs[span.glyphs.clone()].iter();
    let mut glyphs = glyphs.filter(|glyph| range.contains(&glyph.cluster.start));
    let glyph = if runs_to_the_left(&layout.text[range.clone()]) {
        glyphs.min_by(|a, b| a.x.total_cmp(&b.x))
    } else {
        glyphs.find(|glyph| glyph.cluster.start == range.start)
    }?;
    Some((glyph.x, glyph.y))
}

/// The calls that draw the text into a canvas: every one has to be where the glyphs of the layout are, in the same order
/// and with the same gradient.
#[test]
fn drawing() {
    let mut fonts = library();
    let mut comparison = Comparison::default();
    for case in cases("drawn") {
        let errors = comparison.errors.len();
        // The generator replaces an empty text.
        let mut style = style(&case["style"]);
        // PixiJS does not pass on where the letters are, but the baseline that the style names.
        style.text_baseline = TextBaseline::Alphabetic;
        style.tag_styles = style.tag_styles.map(|tags| {
            let tags = tags.iter().map(|(name, tag)| {
                let tag = TagStyle {
                    text_baseline: None,
                    ..tag.clone()
                };
                (name.clone(), tag)
            });
            tags.collect()
        });
        let layout = layout_text(&mut fonts, text(&case["text"]), &style).unwrap();
        let padding = layout.base_style().unwrap().padding;
        let mut calls = list(&case["calls"])
            .iter()
            .filter(|call| !text(&call[2]).trim().is_empty());
        for is_shadow in [true, false] {
            for line in &layout.lines {
                for part in [GlyphPart::Stroke, GlyphPart::Fill] {
                    for span in &layout.spans[line.spans.clone()] {
                        let style = layout.style(span).unwrap();
                        let Some(shadow) = style
                            .drop_shadow
                            .filter(|_| is_shadow)
                            .or((!is_shadow).then(DropShadow::default))
                        else {
                            continue;
                        };
                        if part == GlyphPart::Stroke && style.stroke.is_none() {
                            continue;
                        }
                        let paint = match &style.stroke {
                            Some(stroke) if part == GlyphPart::Stroke => &stroke.fill.paint,
                            _ => &style.fill.paint,
                        };
                        let mut at = span.text.start;
                        let end = span.text.start + layout.span_text(span).trim_end().len();
                        while at < end {
                            let Some(call) = calls.next() else {
                                comparison.errors.push("fewer calls".to_owned());
                                break;
                            };
                            let drawn = text(&call[2]);
                            // Some of the spaces may be drawn with the text.
                            let rest = &layout.text[at..end];
                            let spaces = rest.len() - rest.trim_start().len();
                            let is_drawn = |start: &usize| {
                                let text = layout.text.get(*start..);
                                text.is_some_and(|text| text.starts_with(drawn))
                            };
                            let start = (at..=at + spaces).find(is_drawn).unwrap_or(at + spaces);
                            let found = layout.text[start..].starts_with(drawn);
                            let kind = (
                                if found { drawn } else { "?" },
                                part == GlyphPart::Stroke,
                                is_shadow,
                            );
                            let expected = (drawn, call[0] == "stroke", call[1] == true);
                            if !comparison.same("call", kind, expected) {
                                break;
                            }
                            at = start + drawn.len();
                            if is_set_from_the_left(layout.span_text(span), style) {
                                continue;
                            }
                            let Some((x, y)) = position(&layout, span, start..at) else {
                                comparison.errors.push(format!("no glyph for {drawn}"));
                                break;
                            };
                            if is_shadow {
                                let offset = shadow.offset();
                                let actual = [x + padding, offset.x, y + padding + offset.y];
                                let expected = [&call[3], &call[5], &call[6]].map(number);
                                comparison.near("shadow", 0.005, &actual, &expected);
                                continue;
                            }
                            comparison.near(
                                "position",
                                stacked(layout.lines.len()),
                                &[x + padding, y + padding],
                                &[&call[3], &call[4]].map(number),
                            );
                            if let Paint::Gradient(gradient) = paint {
                                let resolved = layout.resolve_gradient(line, span, part, gradient);
                                let coordinates = match resolved.kind {
                                    GradientKind::Linear { start, end } => {
                                        vec![start.x, start.y, end.x, end.y]
                                    }
                                    GradientKind::Radial {
                                        center,
                                        inner_radius,
                                        outer_center,
                                        outer_radius,
                                        ..
                                    } => vec![
                                        center.x,
                                        center.y,
                                        inner_radius,
                                        outer_center.x,
                                        outer_center.y,
                                        outer_radius,
                                    ],
                                };
                                let is_linear = coordinates.len() == 4;
                                let moved: Vec<f32> = coordinates
                                    .into_iter()
                                    .enumerate()
                                    .map(|(index, value)| {
                                        let is_radius = !is_linear && index % 3 == 2;
                                        value + if is_radius { 0.0 } else { padding }
                                    })
                                    .collect();
                                comparison.near(
                                    "gradient",
                                    stacked(layout.lines.len()),
                                    &moved,
                                    &numbers(&call[5]["numbers"]),
                                );
                                let stops: Vec<f32> =
                                    resolved.stops.iter().map(|stop| stop.offset).collect();
                                let mut expected = numbers(&call[5]["stops"]);
                                expected.sort_by(f32::total_cmp);
                                comparison.near("stops", 0.002, &stops, &expected);
                            }
                        }
                    }
                }
            }
        }
        if let Some(call) = calls.next() {
            comparison.errors.push(format!("also draws {call}"));
        }
        comparison.end(errors, &case);
    }
    comparison.finish("drawn");
}

#[test]
fn trimming() {
    let mut fonts = library();
    let mut comparison = Comparison::default();
    // From a larger recording. The miters of the small "W" are almost as long as the limit allows.
    let sharp = json!({
        "text": "brown\nétat\tend",
        "style": {
            "fontFamily": ["Rpixi Test Sans", "Rpixi Test TC"], "fontSize": 12, "fontVariant": "small-caps",
            "align": "justify", "stroke": { "width": 7, "color": "red" }, "padding": 3, "trim": true,
        },
        "frame": [3, 0, 44, 42],
    });
    for case in cases("trimmed").into_iter().chain([sharp]) {
        let errors = comparison.errors.len();
        let style = style(&case["style"]);
        let is_high = style.leading > 0.0 || style.line_height > 0.0 || style.stroke.is_some();
        if style.drop_shadow.is_some() && is_high {
            // The text that only casts the shadow is not far enough away, and PixiJS shows its lowest pixels.
            continue;
        }
        if is_set_from_the_left(text(&case["text"]), &style) {
            continue;
        }
        let layout = layout_text(&mut fonts, text(&case["text"]), &style).unwrap();
        let padding = style.padding;
        let image_of = |key: &_| rasterize(&mut fonts, key).map(|image| ImageBox::from(&image));
        let Some(bounds) = layout.drawn_bounds(1.0, image_of) else {
            comparison.near("frame", 0.0, &[0.0; 4], &numbers(&case["frame"]));
            continue;
        };
        // PixiJS cuts off what is outside of its canvas.
        let canvas = [layout.width, layout.height].map(|size| (size + padding * 2.0).ceil());
        let (left, top) = ((bounds.x + padding).max(0.0), (bounds.y + padding).max(0.0));
        let right = (bounds.x + padding + bounds.width).min(canvas[0]);
        let bottom = (bounds.y + padding + bounds.height).min(canvas[1]);
        let [x, y, width, height] = numbers(&case["frame"])[..] else {
            panic!("{case}");
        };
        // Chrome blurs small strokes a little to the left and right.
        let expected = [x, y, x + width, y + height];
        comparison.near("edges", 2.0, &[left, top, right, bottom], &expected);
        comparison.end(errors, &case);
    }
    comparison.finish("trimmed");
}

#[test]
fn splitting() {
    let mut fonts = library();
    let mut comparison = Comparison::default();
    let mut split = TextSplit::default();
    for case in cases("split") {
        let errors = comparison.errors.len();
        let layout = layout_text(&mut fonts, text(&case["text"]), &style(&case["style"])).unwrap();
        split.update(&mut fonts, &layout).unwrap();
        let expected = list(&case["lines"]);
        comparison.same("number of lines", split.lines.len(), expected.len());
        for (line, expected) in split.lines.iter().zip(expected) {
            comparison.near("line", 0.005, &[line.y], &[number(&expected[0])]);
            let (words, expected) = (&split.words[line.words.clone()], list(&expected[1]));
            comparison.same("number of words", words.len(), expected.len());
            for (word, expected) in words.iter().zip(expected) {
                comparison.near("word", 0.005, &[word.x], &[number(&expected[0])]);
                let chars = &split.chars[word.chars.clone()];
                let texts: Vec<&str> = chars.iter().map(|char| split.char_text(char)).collect();
                let expected = list(&expected[1]).iter();
                let (names, positions): (Vec<&str>, Vec<f32>) = expected
                    .map(|char| (text(&char[0]), number(&char[1])))
                    .unzip();
                comparison.same("characters", texts, names);
                let actual: Vec<f32> = chars.iter().map(|char| char.x).collect();
                comparison.near("characters", 0.005, &actual, &positions);
            }
        }
        comparison.end(errors, &case);
    }
    comparison.finish("split");
}

/// "V" is 60 wide, but a rounding error makes that 61, and "n" does not fit into the first row any more.
#[test]
fn cells_are_rounded_as_in_chrome() {
    let mut fonts = library();
    let style = style(&json!({ "fontFamily": ["Rpixi Test Sans"] }));
    let options = DynamicFontOptions::default();
    let mut font = DynamicBitmapFont::for_all_sizes(&mut fonts, &style, options).unwrap();
    font.ensure_characters(&mut fonts, "mAVATARend").unwrap();
    let face = font.face();
    let number = face.find("n").unwrap();
    let (_, frame) = face.glyphs()[number as usize].image.unwrap();
    assert_eq!((frame.x, frame.y), (0.0, 127.0));
}

/// The sides of this "g" are not at whole units of the font. If they were, it would be a pixel wider.
#[test]
fn cells_have_the_exact_width_of_variable_glyphs() {
    let mut fonts = library();
    let style = style(&json!({
        "fontFamily": ["Rpixi Test Variable"],
        "fontSize": 48,
        "fontStyle": "italic",
        "fontWeight": "700",
    }));
    let options = DynamicFontOptions::default();
    let mut font = DynamicBitmapFont::for_size(&mut fonts, &style, options).unwrap();
    font.ensure_characters(&mut fonts, "g").unwrap();
    let (_, frame) = font.face().glyphs()[0].image.unwrap();
    // In units of 1/100 em: 72 px.
    assert_eq!(frame.width, 150.0);
}

#[test]
fn bitmap_fonts() {
    let mut fonts = library();
    let mut comparison = Comparison::default();
    let mut layout = BitmapTextLayout::default();
    for case in cases("bitmap") {
        let errors = comparison.errors.len();
        let style = style(&case["style"]);
        let options = DynamicFontOptions {
            resolution: number(&case["options"]["resolution"]),
            padding: number(&case["options"]["padding"]),
            skip_kerning: case["options"]["skipKerning"] == true,
            ..DynamicFontOptions::default()
        };
        let mut font = if case["overrideSize"] == true {
            DynamicBitmapFont::for_all_sizes(&mut fonts, &style, options)
        } else {
            DynamicBitmapFont::for_size(&mut fonts, &style, options)
        }
        .unwrap();
        let is_smaller =
            |text: &str| case["overrideSize"] != true && has_smaller_emoji(text, &case["style"]);
        let layouts = list(&case["layouts"]);
        for layout in layouts {
            font.ensure_characters(&mut fonts, text(&layout["text"]))
                .unwrap();
        }

        let face = font.face();
        let metrics = [
            face.metrics().font_height,
            face.metrics().line_height,
            face.metrics().base_line_offset,
        ];
        comparison.near("metrics", 0.005, &metrics, &numbers(&case["metrics"]));
        let pages = [font.page_count() as f32, font.page_pixels() as f32];
        comparison.near("pages", 0.0, &pages, &numbers(&case["pages"]));
        let chars = list(&case["chars"]);
        comparison.same("characters", face.glyphs().len(), chars.len());
        for char in chars {
            let Some(number) = face.find(text(&char[0])) else {
                comparison.errors.push(format!("no {}", char[0]));
                continue;
            };
            let glyph = &face.glyphs()[number as usize];
            let name = &*glyph.text;
            if !is_smaller(name) {
                let values = [glyph.x_offset, glyph.y_offset, glyph.x_advance];
                comparison.near(name, 0.0015, &values, &numbers(&char[1]));
            }
            let frame = glyph.image.map_or(Vec::new(), |(page, frame)| {
                vec![page as f32, frame.x, frame.y, frame.width, frame.height]
            });
            let expected = if char[2].is_null() {
                Vec::new()
            } else {
                numbers(&char[2])
            };
            comparison.near(&format!("cell of {name}"), 0.002, &frame, &expected);
            for (other, glyph) in face.glyphs().iter().enumerate() {
                let expected = char[3].get(&*glyph.text).map_or(0.0, self::number);
                let what = format!("kerning of {name} after {}", glyph.text);
                comparison.near(
                    &what,
                    0.0015,
                    &[face.kerning(other as u32, number)],
                    &[expected],
                );
            }
        }
        comparison.end(errors, &case);

        for case in layouts {
            let text = text(&case["text"]);
            // A "\r\n" is no newline in PixiJS.
            if text.contains("\r\n") || is_smaller(text) {
                continue;
            }
            let errors = comparison.errors.len();
            let style = self::style(&case["style"]);
            if case["trimEnd"] == true {
                layout.update(face, text, &style);
            } else {
                layout.update_untrimmed(face, text, &style);
            }
            comparison.near(
                "size",
                0.005,
                &[layout.width, layout.height, layout.scale],
                &numbers(&case["size"]),
            );
            // PixiJS adds an empty line to the end.
            let expected = list(&case["lines"]).split_last().unwrap().1;
            comparison.same("number of lines", layout.lines.len(), expected.len());
            for (line, expected) in layout.lines.iter().zip(expected) {
                let texts: Vec<&str> = layout.line_text(face, line).collect();
                comparison.same("line", texts, strings(&expected[1]));
                comparison.near("width", 0.005, &[line.width], &[number(&expected[0])]);
                let glyphs = layout.glyphs[line.glyphs.clone()].iter();
                let positions: Vec<f32> = glyphs.map(|glyph| glyph.x).collect();
                comparison.near("positions", 0.005, &positions, &numbers(&expected[2]));
            }
            comparison.end(errors, case);
        }
    }
    comparison.finish("bitmap");
}

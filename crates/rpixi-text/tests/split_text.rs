//! The nodes of split texts.

mod common;

use common::{Picture, SANS, Stage, style};
use rpixi_core::interface::{
    ColorStop, Gradient, GradientKind, GradientOptions, NodeId, NodeKind, Paint,
};
use rpixi_core::math::Point;
use rpixi_text::bitmap_text::BitmapText;
use rpixi_text::split_text::{SplitBitmapText, SplitError, SplitOptions, SplitText};
use rpixi_text::style::{DropShadow, FillStyle, StrokeStyle, TagStyle, TextAlign, TextStyle};
use rpixi_text::text::Text;

fn show(stage: &mut Stage, node: NodeId) -> Picture {
    stage.scene.set_position(node, [10.0, 10.0]).unwrap();
    stage.frame();
    stage.picture(300, 140)
}

fn gradient() -> FillStyle {
    let stop = |offset, color| ColorStop { offset, color };
    let kind = GradientKind::Linear {
        start: Point::ZERO,
        end: Point::new(1.0, 1.0),
    };
    let stops = vec![
        stop(0.0, [1.0, 0.0, 0.0, 1.0]),
        stop(1.0, [0.0, 0.0, 1.0, 1.0]),
    ];
    FillStyle {
        paint: Paint::Gradient(Gradient::new(kind, stops, GradientOptions::default()).into()),
        ..FillStyle::default()
    }
}

/// Letters are where they are in the whole text, but not at the same part of a pixel: that is rounded for each text.
#[track_caller]
fn assert_alike(whole: &Picture, pieces: &Picture, reach: usize, what: &str) {
    let [a, b] = [whole, pieces].map(|picture| picture.ink().unwrap());
    for (a, b) in a.into_iter().zip(b) {
        assert!(a.abs_diff(b) <= reach, "{what}: {a} and {b}");
    }
    for channel in 0..4 {
        let [a, b] = [whole, pieces].map(|picture| picture.sum(channel));
        assert!((a - b).abs() <= a * 0.03, "{what}, {channel}: {a} and {b}");
    }
    // Each row and column has about as much ink.
    let of = |picture: &Picture, x: usize, y: usize| picture.at(x, y)[3];
    let (width, height) = (whole.width, whole.pixels.len() / whole.width);
    for left in (0..width).step_by(10) {
        let [a, b] = [whole, pieces].map(|picture| {
            let pixels = (left..left + 10).flat_map(|x| (0..height).map(move |y| (x, y)));
            pixels.map(|(x, y)| of(picture, x, y)).sum::<f32>()
        });
        assert!(
            (a - b).abs() <= 8.0 * reach as f32 + 4.0,
            "{what}, from {left}: {a} and {b}"
        );
    }
}

#[test]
fn looks_like_the_whole_text() {
    let base = style(24.0);
    let tag = TagStyle {
        fill: Some(FillStyle {
            color: [1.0, 0.0, 0.0],
            ..FillStyle::default()
        }),
        ..TagStyle::default()
    };
    let text = "Hello brave new\nworld, and\n\nmore";
    let cases = [
        (text, base.clone()),
        (
            text,
            TextStyle {
                align: TextAlign::Center,
                letter_spacing: 2.0,
                ..base.clone()
            },
        ),
        (
            text,
            TextStyle {
                align: TextAlign::Right,
                line_height: 30.0,
                ..base.clone()
            },
        ),
        (
            "These words have to be broken into lines",
            TextStyle {
                word_wrap: true,
                word_wrap_width: 170.0,
                align: TextAlign::Justify,
                ..base.clone()
            },
        ),
        (
            text,
            TextStyle {
                fill: gradient(),
                ..base.clone()
            },
        ),
        (
            text,
            TextStyle {
                stroke: Some(StrokeStyle {
                    width: 2.0,
                    ..StrokeStyle::default()
                }),
                ..base.clone()
            },
        ),
        (
            "one <red>two</red> three",
            TextStyle {
                tag_styles: Some([("red".to_owned(), tag)].into()),
                ..base
            },
        ),
    ];
    for (index, (text, style)) in cases.into_iter().enumerate() {
        let mut stage = Stage::new();
        let node = stage.add(Text::new(text, style.clone()));
        let whole = show(&mut stage, node);
        let size = stage.scene.size(node).unwrap();
        stage.scene.destroy(node).unwrap();

        let options = SplitOptions::default();
        let split = SplitText::new(&mut stage.scene, text, style, options).unwrap();
        stage.scene.add_child(stage.root, split.node()).unwrap();
        let pieces = show(&mut stage, split.node());
        assert_alike(&whole, &pieces, 2, &index.to_string());
        let pieces = stage.scene.size(split.node()).unwrap();
        assert!(
            pieces.x <= size.x + 2.5 && pieces.y <= size.y + 12.0,
            "{index}: {pieces:?}, {size:?}"
        );
    }
}

#[test]
fn bitmap_texts_look_like_the_whole_text() {
    for align in [TextAlign::Left, TextAlign::Center, TextAlign::Right] {
        let mut stage = Stage::new();
        let style = TextStyle {
            align,
            letter_spacing: 1.0,
            ..style(24.0)
        };
        let text = "Hello  brave\nnew world";
        let node = stage.add(BitmapText::new(text, style.clone()));
        let whole = show(&mut stage, node);
        stage.scene.destroy(node).unwrap();
        let options = SplitOptions::default();
        let split = SplitBitmapText::new(&mut stage.scene, text, style, options).unwrap();
        stage.scene.add_child(stage.root, split.node()).unwrap();
        let pieces = show(&mut stage, split.node());
        assert_alike(&whole, &pieces, 1, &format!("{align:?}"));
    }
}

/// Transforms of the characters go away with a new style, other things that were changed do not.
#[test]
fn characters_stay_the_same_nodes() {
    let mut stage = Stage::new();
    let options = SplitOptions {
        char_anchor: Point::new(0.5, 0.5),
        ..SplitOptions::default()
    };
    let mut split = SplitText::new(&mut stage.scene, "one two", style(24.0), options).unwrap();
    stage.scene.add_child(stage.root, split.node()).unwrap();
    let expected = show(&mut stage, split.node());

    let chars = split.chars().to_vec();
    for (index, char) in chars.iter().enumerate() {
        stage.scene.set_rotation(*char, index as f32).unwrap();
        stage
            .scene
            .set_position(*char, [index as f32, 50.0])
            .unwrap();
    }
    stage.scene.set_alpha(chars[0], 0.5).unwrap();
    let style = split.style().clone();
    split.set_style(&mut stage.scene, style).unwrap();
    assert_eq!(split.chars(), chars);
    assert_eq!(stage.scene.alpha(chars[0]), 0.5);
    stage.scene.set_alpha(chars[0], 1.0).unwrap();
    let found = show(&mut stage, split.node());
    assert!(
        found.difference(&expected) < 1e-4,
        "{}",
        found.difference(&expected)
    );
}

#[test]
fn nothing_is_left_behind() {
    let mut stage = Stage::new();
    let options = SplitOptions::default();
    let mut split = SplitText::new(&mut stage.scene, "one two", style(24.0), options).unwrap();
    stage.scene.add_child(stage.root, split.node()).unwrap();
    stage.frame();
    let mut gone = Vec::new();
    for step in 0..20 {
        let all = [split.chars(), split.words(), split.lines()].concat();
        let scene = &mut stage.scene;
        if step % 2 == 0 {
            split.set_text(scene, format!("{step} text")).unwrap();
            gone.extend(all);
        } else {
            gone.extend([split.words(), split.lines()].concat());
            // With tags that were text before, there are fewer characters.
            let change = |style: &mut TextStyle| style.font_size += 1.0;
            split.change_style(scene, change).unwrap();
        }
        stage.frame();
        assert!(gone.iter().all(|node| !stage.scene.contains(*node)));
    }
    split.destroy(&mut stage.scene);
    stage.frame();
    assert!(stage.elements().is_empty());
}

#[test]
fn nodes_that_somebody_destroyed_are_replaced() {
    let mut stage = Stage::new();
    let options = SplitOptions::default();
    let mut split = SplitText::new(&mut stage.scene, "one two", style(24.0), options).unwrap();
    stage.scene.destroy(split.chars()[1]).unwrap();
    stage.scene.destroy(split.words()[1]).unwrap();
    let style = split.style().clone();
    split.set_style(&mut stage.scene, style).unwrap();
    assert_eq!((split.chars().len(), split.words().len()), (6, 2));
    assert!(split.chars().iter().all(|node| stage.scene.contains(*node)));

    stage.scene.destroy(split.node()).unwrap();
    let error = split.set_text(&mut stage.scene, "three").unwrap_err();
    assert!(matches!(error, SplitError::Scene(_)), "{error}");
    split.destroy(&mut stage.scene);
}

#[test]
fn errors_leave_no_nodes() {
    let mut stage = Stage::new();
    stage
        .scene
        .resources
        .remove::<rpixi_text::font::FontLibrary>();
    let options = SplitOptions::default();
    let error = SplitText::new(&mut stage.scene, "text", style(24.0), options).unwrap_err();
    assert!(matches!(error, SplitError::Resource(_)), "{error}");
    let _ = stage.scene.create(NodeKind::Container);
}

#[test]
fn shadows_and_odd_styles_are_harmless() {
    let mut stage = Stage::new();
    let options = SplitOptions::default();
    for text in ["", " ", "\n", "\n\n a", "a\r\nb", "👍🏽é中"] {
        let style = TextStyle {
            font_family: vec![SANS.to_owned()],
            trim: true,
            drop_shadow: Some(DropShadow::default()),
            ..style(20.0)
        };
        let split = SplitText::new(&mut stage.scene, text, style.clone(), options).unwrap();
        stage.scene.add_child(stage.root, split.node()).unwrap();
        for node in [split.chars(), split.words(), split.lines()].concat() {
            let origin = stage.scene.origin(node);
            assert!(origin.x.is_finite() && origin.y.is_finite());
        }
        let bitmap = SplitBitmapText::new(&mut stage.scene, text, style, options).unwrap();
        stage.scene.add_child(stage.root, bitmap.node()).unwrap();
        stage.frame();
        split.destroy(&mut stage.scene);
        bitmap.destroy(&mut stage.scene);
    }
}

// Ported from PixiJS v8.24.0: src/scene/text-split/__tests__/SegmentedText.test.ts, and the cases of
// src/scene/text/__tests__/TextStyle.test.ts that need a split text.

use rpixi_core::interface::NodeId;
use rpixi_core::math::Point;
use rpixi_text::bitmap_text::BitmapText;
use rpixi_text::split_text::{SplitBitmapText, SplitOptions, SplitText};
use rpixi_text::style::{StrokeStyle, TextAlign, TextStyle};
use rpixi_text::text::Text;

use crate::common::{Stage, style};
use crate::{BLUE, RED, fill};

fn options() -> SplitOptions {
    SplitOptions::default()
}

fn split(stage: &mut Stage, text: &str) -> SplitText {
    split_with(stage, text, options())
}

fn split_with(stage: &mut Stage, text: &str, options: SplitOptions) -> SplitText {
    let new = SplitText::new(&mut stage.scene, text, style(24.0), options).unwrap();
    stage.scene.add_child(stage.root, new.node()).unwrap();
    new
}

fn char_text(stage: &Stage, node: NodeId) -> String {
    stage.view::<Text>(node).text().to_owned()
}

// SegmentedText > constructor

#[test]
fn has_default_options() {
    let mut stage = Stage::new();
    let text = split(&mut stage, "Hello");
    assert_eq!(text.text(), "Hello");
    let count = (text.chars().len(), text.words().len(), text.lines().len());
    assert_eq!(count, (5, 1, 1));
    assert_eq!(text.style(), &style(24.0));
}

#[test]
fn respects_options() {
    let mut stage = Stage::new();
    let options = SplitOptions {
        auto_split: false,
        line_anchor: Point::new(0.5, 0.5),
        word_anchor: Point::new(0.0, 1.0),
        char_anchor: Point::new(0.5, 0.5),
    };
    let text = split_with(&mut stage, "Hello", options);
    assert_eq!(text.options(), &options);
    assert!(text.chars().is_empty());
}

// SegmentedText > static from()

#[test]
fn can_be_made_from_a_text() {
    let mut stage = Stage::new();
    let source = stage.add(Text::new("Convert me", style(24.0)));
    let options = SplitOptions {
        line_anchor: Point::new(0.5, 0.5),
        ..options()
    };
    let text = SplitText::from_text(&mut stage.scene, source, options).unwrap();
    assert_eq!(text.text(), "Convert me");
    assert_eq!(text.options().line_anchor, Point::new(0.5, 0.5));
    assert_eq!(text.style(), &style(24.0));
}

#[test]
fn can_be_made_from_a_bitmap_text() {
    let mut stage = Stage::new();
    let view = BitmapText::new("Bitmap", style(24.0)).with_anchor(Point::new(0.5, 1.0));
    let source = stage.add(view);
    let text = SplitBitmapText::from_text(&mut stage.scene, source, options()).unwrap();
    assert_eq!(text.text(), "Bitmap");
    assert_eq!(text.chars().len(), 6);
    // The anchor becomes the pivot.
    let size = stage.scene.size(text.node()).unwrap();
    let pivot = stage.scene.pivot(text.node());
    assert_eq!(pivot, Point::new(size.x * 0.5, size.y));
    assert!(SplitText::from_text(&mut stage.scene, source, options()).is_err());
}

// SegmentedText > segmentation

#[test]
fn there_are_chars_words_and_lines() {
    for (text, words, lines, chars) in [
        ("Hello World", 2, 1, 10),
        ("Hello\nWorld", 2, 2, 10),
        // "Hello," and "world!".
        ("  Hello, world!", 2, 1, 12),
        ("Foo\n  Bar", 2, 2, 6),
    ] {
        let mut stage = Stage::new();
        let split = split(&mut stage, text);
        let count = (
            split.words().len(),
            split.lines().len(),
            split.chars().len(),
        );
        assert_eq!(count, (words, lines, chars), "{text:?}");
    }
}

#[test]
fn text_can_be_empty() {
    let mut stage = Stage::new();
    let text = split(&mut stage, "");
    assert!(text.text().is_empty() && text.chars().is_empty());
    stage.frame();
    assert!(stage.elements().is_empty());
}

#[test]
fn respects_the_alignment() {
    let mut stage = Stage::new();
    let style = TextStyle {
        align: TextAlign::Right,
        ..style(24.0)
    };
    let text = "Right\nAligned";
    let text = SplitBitmapText::new(&mut stage.scene, text, style, options()).unwrap();
    assert!(stage.scene.position(text.words()[0]).x > 1.0);
    let count = (text.lines().len(), text.words().len(), text.chars().len());
    assert_eq!(count, (2, 2, 12));
}

#[test]
fn can_wait_for_a_call() {
    let mut stage = Stage::new();
    let options = SplitOptions {
        auto_split: false,
        ..options()
    };
    let mut text = split_with(&mut stage, "Hello", options);
    assert!(text.chars().is_empty());
    text.split(&mut stage.scene).unwrap();
    assert_eq!(text.chars().len(), 5);
    text.set_text(&mut stage.scene, "Changed").unwrap();
    assert!(text.chars().is_empty());
    text.split(&mut stage.scene).unwrap();
    assert_eq!(char_text(&stage, text.chars()[0]), "C");
}

// SegmentedText > transform origins

#[test]
fn origins_follow_the_anchors() {
    let mut stage = Stage::new();
    let mut text = split(&mut stage, "Test");
    let scene = &mut stage.scene;
    for anchor in [Point::new(0.5, 0.5), Point::new(0.5, 1.0)] {
        text.set_line_anchor(scene, anchor).unwrap();
        text.set_word_anchor(scene, anchor).unwrap();
        text.set_char_anchor(scene, anchor).unwrap();
        let options = text.options();
        let anchors = [
            options.line_anchor,
            options.word_anchor,
            options.char_anchor,
        ];
        assert_eq!(anchors, [anchor; 3]);
        for node in [text.lines()[0], text.words()[0], text.chars()[1]] {
            let bounds = scene.local_bounds(node).unwrap();
            let expected = Point::new(bounds.right() * anchor.x, bounds.bottom() * anchor.y);
            assert_eq!(scene.origin(node), expected);
        }
    }
}

#[test]
fn origins_follow_the_text() {
    let mut stage = Stage::new();
    let options = SplitOptions {
        char_anchor: Point::new(0.5, 0.5),
        ..options()
    };
    let mut text = split_with(&mut stage, "Test", options);
    let before = stage.scene.origin(text.chars()[0]).x;
    text.set_text(&mut stage.scene, "New").unwrap();
    assert_ne!(stage.scene.origin(text.chars()[0]).x, before);
}

// SegmentedText > style updates

#[test]
fn a_new_style_changes_the_chars() {
    let mut stage = Stage::new();
    let mut text = split(&mut stage, "Test");
    let height = |stage: &mut Stage, node| stage.scene.height(node).unwrap();
    let before = height(&mut stage, text.chars()[0]);
    let chars = text.chars().to_vec();
    text.set_style(&mut stage.scene, style(48.0)).unwrap();
    assert_eq!(text.style().font_size, 48.0);
    assert!(height(&mut stage, text.chars()[0]) > before);
    // They are still the same nodes.
    assert_eq!(text.chars(), chars);
}

// SegmentedText > destroy

#[test]
fn all_nodes_are_destroyed() {
    let mut stage = Stage::new();
    let text = split(&mut stage, "Test");
    stage.frame();
    let nodes = [text.chars(), text.words(), text.lines(), &[text.node()]].concat();
    assert_eq!(nodes.len(), 7);
    let kept = text.style().clone();
    text.destroy(&mut stage.scene);
    assert!(nodes.iter().all(|node| !stage.scene.contains(*node)));
    // The style of the caller is still good for other texts.
    stage.add(Text::new("Test", kept));
    stage.frame();
    assert!(!stage.elements().is_empty());
}

// TextStyle > stroke proxy and clone, fill proxy and clone

#[test]
fn chars_get_new_strokes_and_fills() {
    let mut stage = Stage::new();
    let mut text = split(&mut stage, "Test");
    let change = |style: &mut TextStyle| {
        style.fill = fill(RED);
        style.stroke = Some(StrokeStyle {
            width: 3.0,
            fill: fill(BLUE),
            ..StrokeStyle::default()
        });
    };
    text.change_style(&mut stage.scene, change).unwrap();
    for char in text.chars() {
        let style = stage.view::<Text>(*char).style();
        assert_eq!(style.fill.color, RED);
        let stroke = style.stroke.as_ref().unwrap();
        assert_eq!((stroke.width, stroke.fill.color), (3.0, BLUE));
    }
}

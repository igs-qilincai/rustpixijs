// Ported from PixiJS v8.24.0: src/scene/text-bitmap/__tests__/BitmapFontManager.test.ts

use rpixi_text::bitmap_layout::BitmapTextLayout;
use rpixi_text::bitmap_library::BitmapFontLibrary;
use rpixi_text::bitmap_text::BitmapText;
use rpixi_text::dynamic_font::{CharacterSet, DynamicBitmapFont, DynamicFontOptions};
use rpixi_text::style::{StrokeStyle, TextStyle};

use super::bitmap_font::install;
use crate::common::{Stage, fonts, style};

// BitmapFontManager

#[test]
fn installs_a_font_that_is_accessible() {
    let mut stage = Stage::new();
    let chars = [CharacterSet::Each("ABCDEFGHIJKLMNOPQRSTUVWXYZ")];
    install(&mut stage, &chars, |options| {
        options.name = "cool-font";
        options.drawing.resolution = 2.0;
    })
    .unwrap();
    assert!(stage.bitmap_fonts().find("cool-font").is_some());
}

/// Also if its only character is empty.
#[test]
fn uninstalls_a_font() {
    for chars in [" ", "a"] {
        let mut stage = Stage::new();
        install(&mut stage, &[CharacterSet::Each(chars)], |_| {}).unwrap();
        assert!(stage.bitmap_fonts().find("foo").is_some());
        let mut library = stage
            .scene
            .resources
            .get_mut::<BitmapFontLibrary>()
            .unwrap();
        library.uninstall("foo", &mut stage.scene.textures);
        assert!(library.find("foo").is_none());
        assert!(library.is_empty() && stage.scene.textures.is_empty());
    }
}

/// The font for a style, with the characters of a text.
fn font_with(text: &str, style: &TextStyle) -> DynamicBitmapFont {
    let mut fonts = fonts();
    let options = DynamicFontOptions::default();
    let mut font = DynamicBitmapFont::for_all_sizes(&mut fonts, style, options).unwrap();
    font.ensure_characters(&mut fonts, text).unwrap();
    font
}

#[test]
fn returns_a_layout_for_text_containing_emoji() {
    let (text, style) = ("foo👍", style(26.0));
    let font = font_with(text, &style);
    let mut layout = BitmapTextLayout::default();
    assert!(layout.update(font.face(), text, &style));
    assert!(layout.width > 0.0);
}

#[test]
fn measures_trailing_spaces_if_they_are_not_trimmed() {
    let style = style(26.0);
    let font = font_with("foo ", &style);
    let width = |text: &str, is_trimmed: bool| {
        let mut layout = BitmapTextLayout::default();
        if is_trimmed {
            layout.update(font.face(), text, &style);
        } else {
            layout.update_untrimmed(font.face(), text, &style);
        }
        layout.width
    };
    assert_eq!(width("foo    ", true), width("foo", true));
    assert!(width("foo    ", false) > width("foo", true));
}

/// Finding the font of a style with a stroke must not look like a change of the style.
#[test]
fn finding_a_font_does_not_change_the_style() {
    let mut stage = Stage::new();
    let style = TextStyle {
        stroke: Some(StrokeStyle {
            width: 1.0,
            ..StrokeStyle::default()
        }),
        ..style(16.0)
    };
    let node = stage.add(BitmapText::new("hello", style.clone()));
    stage.frame();
    assert_eq!(stage.view::<BitmapText>(node).style(), &style);
    stage.change(node, |_: &mut BitmapText| {});
    let report = stage.frame();
    assert!(report.rebuilt_groups.is_empty());
    assert_eq!(stage.recording().changed_elements, 0);
}

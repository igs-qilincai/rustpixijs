// Ported from PixiJS v8.24.0: src/scene/text-bitmap/__tests__/BitmapText.test.ts
//
// The cases about characters that a font does not have are in `tests/bitmap_layout.rs`, and the one about the shader of
// distance fields is in `crates/rpixi-render/tests/gpu/text.rs`.

use rpixi_core::interface::{NodeId, Texture, TextureDescriptor};
use rpixi_text::bitmap_font::BitmapFontData;
use rpixi_text::bitmap_library::BitmapFontLibrary;
use rpixi_text::bitmap_text::BitmapText;
use rpixi_text::layout::layout_text;
use rpixi_text::style::{DropShadow, TextStyle};

use crate::common::{Stage, fonts, style};

/// A font file for "A" to "H" and a space.
fn font_file(page: &str) -> String {
    let mut text =
        "info face=\"font\" size=24\ncommon lineHeight=27 base=18\npage id=0 file=\"font.png\"\n\
         char id=32 x=0 y=0 width=0 height=0 xoffset=0 yoffset=0 xadvance=6\n"
            .to_owned();
    for letter in 'A'..='H' {
        let id = u32::from(letter);
        text += &format!(
            "char id={id} x=2 y=2 width=20 height=20 xoffset=0 yoffset=0 xadvance=20{page}\n"
        );
    }
    text
}

fn add_font(stage: &mut Stage, page: &str) {
    let textures = &mut stage.scene.textures;
    let pixels = vec![255; 32 * 32 * 4];
    let texture = textures
        .create(TextureDescriptor::new(32, 32), pixels)
        .unwrap();
    let data = BitmapFontData::parse(&font_file(page)).unwrap();
    let mut library = stage
        .scene
        .resources
        .get_mut::<BitmapFontLibrary>()
        .unwrap();
    library.add(["font"], &data, vec![Texture::from(texture)], textures);
}

fn in_font(text: &str) -> BitmapText {
    let style = TextStyle {
        font_family: vec!["font".to_owned()],
        font_size: 24.0,
        ..BitmapText::default_style()
    };
    BitmapText::new(text, style)
}

fn width(stage: &mut Stage, node: NodeId) -> f32 {
    let bounds = stage.bounds(node);
    bounds.right() - bounds.left()
}

// BitmapText

#[test]
fn renders_text_even_if_there_are_unsupported_characters() {
    let mut stage = Stage::new();
    let node = stage.add(BitmapText::new("ABCDEFG\u{E123}", style(26.0)));
    stage.frame();
    let id = stage.view::<BitmapText>(node).font().unwrap();
    assert_eq!(stage.bitmap_fonts().get(id).unwrap().pages().len(), 1);
}

#[test]
fn defaults_to_a_white_fill() {
    assert_eq!(BitmapText::default_style().fill.color, [1.0; 3]);
    // Unlike that of other texts.
    assert_eq!(TextStyle::default().fill.color, [0.0; 3]);
}

#[test]
fn applies_the_defaults_of_shadows() {
    assert_eq!(BitmapText::default_style().drop_shadow, None);
    let shadow = DropShadow::default();
    assert_eq!(shadow.alpha, 1.0);
    assert_eq!(shadow.angle, std::f32::consts::FRAC_PI_6);
    assert_eq!(shadow.blur, 0.0);
    assert_eq!(shadow.color, [0.0; 3]);
    assert_eq!(shadow.distance, 5.0);
}

#[test]
fn supports_fonts_without_page_reference() {
    for page in ["", " page=0"] {
        let mut stage = Stage::new();
        add_font(&mut stage, page);
        let node = stage.add(in_font("A"));
        let bounds = stage.bounds(node);
        assert_eq!([bounds.right(), bounds.bottom()], [20.0, 27.0]);
        stage.frame();
        assert_eq!(stage.elements().len(), 1);
    }
}

/// The upstream test has a `Text` here.
#[test]
fn breaks_lines_on_spaces() {
    let mut stage = Stage::new();
    add_font(&mut stage, "");
    let node = stage.add(in_font("A B C D E F G H"));
    let limit = width(&mut stage, node);
    stage.change(node, |text: &mut BitmapText| {
        text.style_mut().word_wrap = true;
        text.style_mut().word_wrap_width = limit;
        text.set_text("A B C D E F G H F G");
    });
    assert!(width(&mut stage, node) <= limit);
    assert_eq!(stage.view::<BitmapText>(node).layout().lines.len(), 2);
}

#[test]
fn letter_spacing_adds_space_between_characters() {
    let mut stage = Stage::new();
    add_font(&mut stage, "");
    let node = stage.add(in_font("ABCD zz DCBA"));
    let before = width(&mut stage, node);
    stage.change(node, |text: &mut BitmapText| {
        text.style_mut().letter_spacing = 10.0;
    });
    assert!(width(&mut stage, node) > before);
}

#[test]
fn updates_when_the_style_changes() {
    let mut stage = Stage::new();
    let node = stage.add(BitmapText::new("123ABCabc", style(26.0)));
    stage.frame();
    let before = (width(&mut stage, node), stage.elements());
    stage.change(node, |text: &mut BitmapText| {
        text.style_mut().font_size = 20.0
    });
    stage.frame();
    assert_ne!(width(&mut stage, node), before.0);
    assert_ne!(stage.elements(), before.1);
}

#[test]
fn updates_when_the_text_changes() {
    let mut stage = Stage::new();
    add_font(&mut stage, "");
    let node = stage.add(in_font("ABC"));
    stage.frame();
    let before = (width(&mut stage, node), stage.elements());
    stage.change(node, |text: &mut BitmapText| text.set_text("F"));
    stage.frame();
    assert_ne!(width(&mut stage, node), before.0);
    assert_ne!(stage.elements(), before.1);
}

#[test]
fn padding_does_not_change_the_bounds() {
    let mut stage = Stage::new();
    let [without, with] = [0.0, 10.0].map(|padding| {
        let style = TextStyle {
            padding,
            ..style(26.0)
        };
        let node = stage.add(BitmapText::new("HI", style));
        stage.bounds(node)
    });
    assert_eq!(without.right() - without.left(), with.right() - with.left());
    assert_eq!(without.bottom() - without.top(), with.bottom() - with.top());
}

#[test]
fn has_the_bounds_of_other_texts_with_a_line_height() {
    let mut stage = Stage::new();
    let style = TextStyle {
        line_height: 200.0,
        ..style(32.0)
    };
    // Not "Lorem", because fonts for all sizes also apply the kerning of "ro" to "or". See `docs/DEVIATIONS.md`.
    let text = "Hello ipsum\nHello\nHello";
    let expected = layout_text(&mut fonts(), text, &style).unwrap();
    let node = stage.add(BitmapText::new(text, style));
    let bounds = stage.bounds(node);
    let close = |a: f32, b: f32| assert!((a - b).abs() < 0.01, "{a} is not {b}");
    close(bounds.right() - bounds.left(), expected.width);
    close(bounds.bottom() - bounds.top(), expected.height);
}

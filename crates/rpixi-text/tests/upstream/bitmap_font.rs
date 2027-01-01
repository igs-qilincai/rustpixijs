// Ported from PixiJS v8.24.0: src/scene/text-bitmap/__tests__/BitmapFont.test.ts
//
// Instead of a cache with keys such as `foo-bitmap`, fonts are looked up in the `BitmapFontLibrary` by their name.

use rpixi_core::interface::{Texture, TextureDescriptor, TextureFrame};
use rpixi_core::math::GroupD8;
use rpixi_core::shapes::Rectangle;
use rpixi_text::TextError;
use rpixi_text::bitmap_font::BitmapFontData;
use rpixi_text::bitmap_library::{BitmapFontId, BitmapFontInstallOptions, BitmapFontLibrary};
use rpixi_text::bitmap_text::BitmapText;
use rpixi_text::dynamic_font::CharacterSet;
use rpixi_text::font::FontLibrary;
use rpixi_text::style::TextStyle;

use crate::common::{Stage, style};

/// Installs a font with some characters under the name "foo".
pub fn install(
    stage: &mut Stage,
    chars: &[CharacterSet<'_>],
    change: impl FnOnce(&mut BitmapFontInstallOptions<'_>),
) -> Result<BitmapFontId, TextError> {
    let mut options = BitmapFontInstallOptions::new("foo", style(100.0));
    options.chars = chars;
    change(&mut options);
    let mut library = stage
        .scene
        .resources
        .get_mut::<BitmapFontLibrary>()
        .unwrap();
    let mut fonts = stage.scene.resources.get_mut::<FontLibrary>().unwrap();
    library.install(&options, &mut fonts, &mut stage.scene.textures)
}

fn characters(stage: &Stage, id: BitmapFontId) -> Vec<String> {
    let library = stage.bitmap_fonts();
    let glyphs = library.get(id).unwrap().face().glyphs();
    glyphs.iter().map(|glyph| glyph.text.to_string()).collect()
}

// BitmapFont > from

#[test]
fn registers_the_font_if_a_name_is_provided() {
    let mut stage = Stage::new();
    assert!(stage.bitmap_fonts().find("foo").is_none());
    let id = install(&mut stage, &rpixi_text::dynamic_font::ALPHANUMERIC, |_| {}).unwrap();
    assert_eq!(stage.bitmap_fonts().find("foo"), Some(id));
}

#[test]
fn returns_the_same_font_with_get_font() {
    let mut stage = Stage::new();
    let texts = [0; 2].map(|_| stage.add(BitmapText::new("foo", style(26.0))));
    stage.frame();
    let [first, second] = texts.map(|text| stage.view::<BitmapText>(text).font());
    assert!(first.is_some());
    assert_eq!(first, second);
}

#[test]
fn draws_all_characters_in_a_provided_range() {
    let mut stage = Stage::new();
    let id = install(&mut stage, &[CharacterSet::Range('a', 'z')], |_| {}).unwrap();
    assert_eq!(characters(&stage, id).len(), 26);
}

#[test]
fn draws_emojis() {
    let mut stage = Stage::new();
    let id = install(
        &mut stage,
        &[CharacterSet::Each("🔥🌏😀")],
        |options| {
            options.style.font_family = vec!["Rpixi Test Emoji".to_owned()];
        },
    );
    assert_eq!(characters(&stage, id.unwrap()), ["🔥", "🌏", "😀"]);
}

/// A range with three ends, which is the other invalid range upstream, does not compile.
#[test]
fn an_invalid_range_is_an_error() {
    let mut stage = Stage::new();
    assert!(install(&mut stage, &[CharacterSet::Range('z', 'a')], |_| {}).is_err());
}

/// The base size is 100, so this is the size for the resolution 1.
#[test]
fn renders_resolution_with_proportional_size() {
    let mut stage = Stage::new();
    for resolution in [1.0, 2.0] {
        let id = install(&mut stage, &[CharacterSet::Each("a")], |options| {
            options.drawing.resolution = resolution;
        });
        let library = stage.bitmap_fonts();
        let font = library.get(id.unwrap()).unwrap();
        let texture = font.glyph_texture("a", &stage.scene.textures).unwrap();
        let source = stage.scene.textures.get(texture.source()).unwrap();
        assert_eq!(source.descriptor().resolution, resolution);
    }
}

#[test]
fn overrides_and_replaces_a_font() {
    let mut stage = Stage::new();
    for chars in ["a", "bc"] {
        install(&mut stage, &[CharacterSet::Each(chars)], |_| {}).unwrap();
        let id = stage.bitmap_fonts().find("foo").unwrap();
        assert_eq!(characters(&stage, id).concat(), chars);
    }
    assert_eq!(stage.bitmap_fonts().len(), 1);
    assert_eq!(stage.scene.textures.len(), 1);
}

#[test]
fn no_characters_are_an_error() {
    let mut stage = Stage::new();
    assert!(install(&mut stage, &[], |_| {}).is_err());
    assert!(stage.bitmap_fonts().is_empty());
}

/// The texture of "a" in a font whose page is a part of a texture.
fn letter_of_page(frame: TextureFrame, letter: [u32; 4]) -> Texture {
    let mut stage = Stage::new();
    let textures = &mut stage.scene.textures;
    let pixels = vec![0; 200 * 200 * 4];
    let source = textures
        .create(TextureDescriptor::new(200, 200), pixels)
        .unwrap();
    let [x, y, width, height] = letter;
    let data = BitmapFontData::parse(&format!(
        "info face=\"font\" size=10\ncommon lineHeight=12\npage id=0 file=\"\"\n\
         char id=97 page=0 x={x} y={y} width={width} height={height} xoffset=0 yoffset=0 xadvance=0\n"
    ));
    let mut library = stage
        .scene
        .resources
        .get_mut::<BitmapFontLibrary>()
        .unwrap();
    let pages = vec![Texture::new(source, frame)];
    let id = library.add(["font"], &data.unwrap(), pages, textures);
    let font = library.get(id).unwrap();
    font.glyph_texture("a", textures).unwrap()
}

#[test]
fn uses_a_sub_texture_as_font_texture() {
    let page = TextureFrame {
        frame: Some(Rectangle::new(10.0, 20.0, 100.0, 100.0)),
        ..TextureFrame::default()
    };
    let letter = letter_of_page(page, [0, 0, 10, 10]);
    let frame = letter.frame().frame.unwrap();
    assert_eq!([frame.x, frame.y], [10.0, 20.0]);
}

#[test]
fn orients_the_texture_in_the_font() {
    let page = TextureFrame {
        frame: Some(Rectangle::new(10.0, 20.0, 100.0, 100.0)),
        rotate: GroupD8::S,
        ..TextureFrame::default()
    };
    let letter = letter_of_page(page, [11, 12, 21, 22]);
    assert_eq!(letter.frame().rotate, GroupD8::S);
    let frame = letter.frame().frame.unwrap();
    assert_eq!([frame.width, frame.height], [22.0, 21.0]);
    assert_eq!(
        [frame.x, frame.y],
        [100.0 - 12.0 - 22.0 + 10.0, 11.0 + 20.0]
    );
    let orig = letter.frame().orig.unwrap();
    assert_eq!([orig.width, orig.height], [21.0, 22.0]);
}

#[test]
fn styles_without_a_family_use_any_font() {
    let mut stage = Stage::new();
    let id = install(&mut stage, &[CharacterSet::Each("a")], |options| {
        options.style = TextStyle::default();
    });
    assert_eq!(characters(&stage, id.unwrap()), ["a"]);
}

//! Bitmap texts in a scene.

mod common;

use common::{SANS, Stage, style};
use rpixi_core::interface::{MaterialId, Texture, TextureDescriptor, TextureFrame, TextureRegion};
use rpixi_core::math::{GroupD8, Point};
use rpixi_core::scene::Sprite;
use rpixi_core::shapes::Rectangle;
use rpixi_text::bitmap_font::BitmapFontData;
use rpixi_text::bitmap_library::{BitmapFontInstallOptions, BitmapFontLibrary};
use rpixi_text::bitmap_text::BitmapText;
use rpixi_text::dynamic_font::{CharacterSet, DynamicFontOptions};
use rpixi_text::style::{DropShadow, FillStyle, StrokeStyle, TextStyle};

const FONT: &str = "info face=\"Blocks\" size=10
common lineHeight=12 base=10 scaleW=32 scaleH=16 pages=1
page id=0 file=\"blocks.png\"
chars count=3
char id=65 x=0 y=0 width=8 height=10 xoffset=1 yoffset=2 xadvance=10 page=0
char id=66 x=8 y=0 width=6 height=10 xoffset=0 yoffset=2 xadvance=8 page=0
char id=32 x=0 y=0 width=0 height=0 xoffset=0 yoffset=0 xadvance=5 page=0
";

fn named(family: &str, font_size: f32) -> TextStyle {
    TextStyle {
        font_family: vec![family.to_owned()],
        font_size,
        ..BitmapText::default_style()
    }
}

fn stroked(width: f32) -> TextStyle {
    TextStyle {
        stroke: Some(StrokeStyle {
            width,
            fill: FillStyle {
                color: [1.0, 0.0, 0.0],
                ..FillStyle::default()
            },
            ..StrokeStyle::default()
        }),
        ..style(20.0)
    }
}

/// Adds the font in `FONT`. A is red and B green.
fn add_blocks(stage: &mut Stage, name: &str, texture: impl FnOnce(Texture) -> Texture) {
    let textures = &mut stage.scene.textures;
    let mut pixels = vec![0; 32 * 16 * 4];
    for (index, pixel) in pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        *pixel = match index % 32 {
            0..8 => [255, 0, 0, 255],
            8..14 => [0, 255, 0, 255],
            _ => [0; 4],
        };
    }
    let page = textures
        .create(TextureDescriptor::new(32, 16), pixels)
        .unwrap();
    let data = BitmapFontData::parse(FONT).unwrap();
    let mut library = stage
        .scene
        .resources
        .get_mut::<BitmapFontLibrary>()
        .unwrap();
    library.add([name], &data, vec![texture(page.into())], textures);
}

#[test]
fn letters_of_a_loaded_font_are_where_they_belong() {
    let mut stage = Stage::new();
    add_blocks(&mut stage, "Blocks", |page| page);
    let text = BitmapText::new("AB A", named("Blocks", 20.0));
    let node = stage.add(text);
    stage.frame();
    let element = &stage.elements()[0];
    assert_eq!(stage.elements().len(), 1);
    assert_eq!(element.material, MaterialId::DEFAULT);
    // Twice as large as in the file. As in PixiJS, the offset of the base line (2) is added to that of the letter.
    assert_eq!(
        element.positions[..4],
        [[2.0, 8.0], [18.0, 8.0], [18.0, 28.0], [2.0, 28.0]]
    );
    assert_eq!(element.positions[4], [20.0, 8.0]);
    assert_eq!(element.positions[8], [48.0, 8.0]);
    assert_eq!(element.uvs[4..6], [[0.25, 0.0], [0.4375, 0.0]]);
    let bounds = stage.bounds(node);
    assert_eq!([bounds.right(), bounds.bottom()], [66.0, 24.0]);

    stage.change(node, |text: &mut BitmapText| {
        text.set_anchor(Point::new(0.5, 1.0));
        text.style_mut().fill.color = [0.0, 1.0, 1.0];
    });
    let report = stage.frame();
    assert!(report.rebuilt_groups.is_empty());
    let element = &stage.elements()[0];
    assert_eq!(element.positions[0], [-31.0, -20.0]);
    assert_eq!(element.colors[0], [0.0, 1.0, 1.0, 1.0]);
    assert!(
        stage
            .scene
            .view_contains(node, Point::new(-33.0, -24.0))
            .unwrap()
    );
    assert!(
        !stage
            .scene
            .view_contains(node, Point::new(0.0, 1.0))
            .unwrap()
    );
    assert!(
        !stage
            .scene
            .view_contains(node, Point::new(-34.0, -1.0))
            .unwrap()
    );
}

#[test]
fn pages_can_be_parts_of_textures_and_turned() {
    for (rotate, expected) in [
        // The page begins at 4, 2.
        (
            GroupD8::E,
            [[12.0, 2.0], [18.0, 2.0], [18.0, 12.0], [12.0, 12.0]],
        ),
        // Turned to the right: what was on the left is above.
        (
            GroupD8::S,
            [[20.0, 10.0], [20.0, 16.0], [10.0, 16.0], [10.0, 10.0]],
        ),
    ] {
        let mut stage = Stage::new();
        let frame = match rotate {
            GroupD8::E => Rectangle::new(4.0, 2.0, 20.0, 12.0),
            _ => Rectangle::new(8.0, 2.0, 12.0, 14.0),
        };
        let orig = match rotate {
            GroupD8::E => Rectangle::new(0.0, 0.0, 20.0, 12.0),
            _ => Rectangle::new(0.0, 0.0, 14.0, 12.0),
        };
        add_blocks(&mut stage, "Blocks", |page| {
            let frame = TextureFrame {
                frame: Some(frame),
                orig: Some(orig),
                trim: None,
                rotate,
            };
            Texture::new(page.source(), frame)
        });
        stage.add(BitmapText::new("B", named("Blocks", 10.0)));
        let id = stage.bitmap_fonts().find("Blocks").unwrap();
        let textures = &stage.scene.textures;
        let image = stage
            .bitmap_fonts()
            .get(id)
            .unwrap()
            .glyph_texture("B", textures);
        let sprite = stage.add(Sprite::new(image.unwrap()));
        assert_eq!(stage.scene.size(sprite).unwrap(), Point::new(6.0, 10.0));
        stage.frame();
        let elements = stage.elements();
        assert_eq!(elements.len(), 2);
        for element in &elements {
            let uvs = element.uvs.iter().map(|uv| [uv[0] * 32.0, uv[1] * 16.0]);
            assert!(uvs.eq(expected), "{rotate:?}: {:?}", element.uvs);
        }
    }
}

#[test]
fn trimmed_pages_use_the_packed_extent_for_every_orientation() {
    // B is (8, 0, 6, 10) in the 16 × 12 page. PixiJS uses the frame, even when
    // a larger original size and an offset for drawing the whole page are given.
    let cases = [
        (
            GroupD8::E,
            [[12.0, 2.0], [18.0, 2.0], [18.0, 12.0], [12.0, 12.0]],
        ),
        (
            GroupD8::S,
            [[16.0, 10.0], [16.0, 16.0], [6.0, 16.0], [6.0, 10.0]],
        ),
        (
            GroupD8::W,
            [[12.0, 14.0], [6.0, 14.0], [6.0, 4.0], [12.0, 4.0]],
        ),
        (
            GroupD8::N,
            [[4.0, 10.0], [4.0, 4.0], [14.0, 4.0], [14.0, 10.0]],
        ),
        (
            GroupD8::MIRROR_VERTICAL,
            [[12.0, 12.0], [18.0, 12.0], [18.0, 2.0], [12.0, 2.0]],
        ),
    ];
    for index in 0..16 {
        let rotate = GroupD8::from_index(index).unwrap();
        let mut stage = Stage::new();
        let textures = &mut stage.scene.textures;
        let descriptor = TextureDescriptor {
            resolution: 2.0,
            ..TextureDescriptor::new(128, 64)
        };
        let source = textures
            .create(descriptor, vec![255; 128 * 64 * 4])
            .unwrap();
        let (w, h) = if rotate.is_vertical() {
            (12.0, 16.0)
        } else {
            (16.0, 12.0)
        };
        let page = Texture::new(
            source,
            TextureFrame {
                frame: Some(Rectangle::new(4.0, 2.0, w, h)),
                orig: Some(Rectangle::new(0.0, 0.0, 32.0, 16.0)),
                trim: Some(Rectangle::new(3.0, 1.0, 16.0, 12.0)),
                rotate,
            },
        );
        let data = BitmapFontData::parse(FONT).unwrap();
        let mut fonts = stage
            .scene
            .resources
            .get_mut::<BitmapFontLibrary>()
            .unwrap();
        let id = fonts.add(["Blocks"], &data, vec![page], textures);
        let glyph = fonts.get(id).unwrap().glyph_texture("B", textures).unwrap();
        drop(fonts);
        stage.add(BitmapText::new("B", named("Blocks", 10.0)));
        stage.add(Sprite::new(glyph));
        stage.frame();
        let elements = stage.elements();
        assert_eq!(elements.len(), 2);
        assert_eq!(elements[0].uvs, elements[1].uvs, "{rotate:?}");
        if let Some((_, expected)) = cases.iter().find(|(angle, _)| *angle == rotate) {
            let uvs = elements[0]
                .uvs
                .iter()
                .map(|uv| [uv[0] * 64.0, uv[1] * 32.0]);
            assert!(uvs.eq(*expected), "{rotate:?}: {:?}", elements[0].uvs);
        }
    }
}

#[test]
fn distance_fields_and_pages_can_change() {
    let mut stage = Stage::new();
    let textures = &mut stage.scene.textures;
    let descriptor = TextureDescriptor::new(32, 16);
    let page = textures.create(descriptor, vec![255; 32 * 16 * 4]).unwrap();
    let font = FONT.to_owned() + "distanceField fieldType=sdf distanceRange=4\n";
    let data = BitmapFontData::parse(&font).unwrap();
    let resources = &stage.scene.resources;
    let mut library = resources.get_mut::<BitmapFontLibrary>().unwrap();
    library.add(["Fields"], &data, vec![page.into()], textures);
    drop(library);
    let node = stage.add(BitmapText::new("AB", named("Fields", 20.0)));
    let drawn = |stage: &mut Stage| {
        stage.frame();
        let element = stage.elements().remove(0);
        assert_eq!(element.material, MaterialId::DISTANCE_FIELD);
        let distances = element.extras.as_chunks::<4>().0.to_vec();
        let distances: Vec<f32> = distances.into_iter().map(f32::from_ne_bytes).collect();
        (distances, element.uvs[5])
    };
    assert_eq!(drawn(&mut stage), (vec![8.0; 8], [0.4375, 0.0]));
    stage.change(node, |text: &mut BitmapText| {
        text.style_mut().font_size = 5.0;
    });
    assert_eq!(drawn(&mut stage), (vec![2.0; 8], [0.4375, 0.0]));
    // Now the font is only for a half of it.
    stage.scene.textures.set_resolution(page, 2.0).unwrap();
    assert_eq!(drawn(&mut stage), (vec![2.0; 8], [0.875, 0.0]));
}

#[test]
fn texts_share_the_font_of_their_family() {
    let mut stage = Stage::new();
    stage.add(BitmapText::new("abc", style(20.0)));
    let small = stage.add(BitmapText::new("cab", style(10.0)));
    let report = stage.frame();
    assert_eq!(report.counters.glyph_rasterizations, 3);
    assert_eq!(stage.scene.textures.len(), 1);
    assert_eq!(stage.bitmap_fonts().len(), 1);
    let elements = stage.elements();
    assert_eq!(elements[0].texture, elements[1].texture);

    // Only the new letter is drawn, and only its part of the page is uploaded.
    stage.change(small, |text: &mut BitmapText| text.set_text("cad"));
    let report = stage.frame();
    assert_eq!(report.counters.glyph_rasterizations, 1);
    assert!(report.rebuilt_groups.is_empty());
    assert_eq!(stage.recording().uploads.len(), 1);

    // Nothing to do.
    stage.change(small, |text: &mut BitmapText| text.set_text("cad"));
    stage.frame();
    assert_eq!(stage.recording().changed_elements, 0);
}

#[test]
fn letters_have_the_size_and_color_of_the_text() {
    let mut stage = Stage::new();
    let text = BitmapText::new(
        "H",
        TextStyle {
            fill: FillStyle {
                color: [0.0, 0.5, 1.0],
                ..FillStyle::default()
            },
            ..style(100.0)
        },
    );
    stage.add(text);
    stage.frame();
    let picture = stage.picture(120, 140);
    let [left, top, right, bottom] = picture.ink().unwrap();
    // 73 units high in the font.
    assert!((70..76).contains(&(bottom - top)), "{top} to {bottom}");
    assert!((40..70).contains(&(right - left)), "{left} to {right}");
    let inside = picture.at(left + 3, (top + bottom) / 2);
    assert_eq!(inside, [0.0, 0.5, 1.0, 1.0]);
}

#[test]
fn fonts_with_strokes_have_their_own_colors() {
    let mut stage = Stage::new();
    let node = stage.add(BitmapText::new("l", stroked(4.0)));
    stage.frame();
    let element = &stage.elements()[0];
    assert_eq!(element.colors[0], [1.0; 4]);
    let picture = stage.picture(40, 40);
    let [left, top, _, bottom] = picture.ink().unwrap();
    let row = (top + bottom) / 2;
    let [red, green, ..] = picture.at(left + 1, row);
    assert!(red > 0.9 && green < 0.1, "the edge is {red} {green}");
    let whitest = (0..40).map(|x| picture.at(x, row)[1]).fold(0.0, f32::max);
    assert!(whitest > 0.5, "the middle is {whitest}");

    // Another width needs another font. Those that nobody uses are freed, except for a few.
    for width in 5..30 {
        stage.change(node, |text: &mut BitmapText| {
            text.set_style(stroked(width as f32));
        });
        stage.frame();
    }
    stage.frame();
    assert_eq!(stage.bitmap_fonts().len(), 9);
    assert_eq!(stage.scene.textures.len(), 9);
    stage.scene.destroy(node).unwrap();
    stage.frame();
    assert_eq!(stage.bitmap_fonts().len(), 8);
}

#[test]
fn shadows_are_behind_the_letters() {
    let mut stage = Stage::new();
    let text = TextStyle {
        drop_shadow: Some(DropShadow {
            color: [0.0, 0.0, 1.0],
            alpha: 0.5,
            angle: 0.0,
            blur: 0.0,
            distance: 4.0,
        }),
        ..style(40.0)
    };
    stage.add(BitmapText::new("l", text));
    stage.frame();
    let picture = stage.picture(60, 60);
    let [left, top, right, bottom] = picture.ink().unwrap();
    let row = (top + bottom) / 2;
    assert_eq!(picture.at(left + 1, row), [1.0; 4]);
    let [red, green, blue, alpha] = picture.at(right - 2, row);
    assert_eq!([red, green], [0.0; 2]);
    assert!((blue - 0.5).abs() < 0.02 && (alpha - 0.5).abs() < 0.02);
}

#[test]
fn emoji_cast_shadows_and_fade_with_the_fill() {
    let mut stage = Stage::new();
    let mut text = TextStyle {
        drop_shadow: Some(DropShadow {
            color: [0.0, 0.0, 1.0],
            alpha: 1.0,
            angle: std::f32::consts::FRAC_PI_2,
            blur: 0.0,
            distance: 40.0,
        }),
        ..style(30.0)
    };
    text.fill.alpha = 0.5;
    stage.add(BitmapText::new("😀", text));
    stage.frame();
    let picture = stage.picture(60, 120);
    let [left, top, right, bottom] = picture.ink().unwrap();
    let middle = [(left + right) / 2, (top + bottom - 40) / 2];
    let emoji = picture.at(middle[0], middle[1]);
    let shadow = picture.at(middle[0], middle[1] + 40);
    assert!((emoji[3] - 0.5).abs() < 0.02, "{emoji:?}");
    let expected = [0.0, 0.0, 0.5, 0.5].into_iter().zip(shadow);
    assert!(
        expected.into_iter().all(|(a, b)| (a - b).abs() < 0.02),
        "{shadow:?}"
    );
}

#[test]
fn shadows_do_not_cover_letters_of_other_pages() {
    let mut stage = Stage::new();
    let shadow = TextStyle {
        drop_shadow: Some(DropShadow::default()),
        ..style(30.0)
    };
    for (name, style, expected) in [("Plain", style(30.0), 2), ("Shadow", shadow, 4)] {
        let mut options = BitmapFontInstallOptions::new(name, style);
        options.chars = &[CharacterSet::Each("ab")];
        options.drawing.page_size = 32;
        let id = stage.install(&options);
        assert!(stage.bitmap_fonts().get(id).unwrap().pages().len() > 1);
        let node = stage.add(BitmapText::new("abab", named(name, 30.0)));
        stage.frame();
        // Letters of one page are only drawn together if that looks the same.
        let elements = stage.elements();
        assert_eq!(elements.len(), expected, "{name}");
        let letters = || {
            elements
                .iter()
                .flat_map(|element| element.positions.chunks(4))
        };
        assert_eq!(letters().count(), 4);
        assert_eq!(
            letters().is_sorted_by_key(|letter| letter[0][0] as i32),
            expected == 4
        );
        stage.scene.destroy(node).unwrap();
    }
}

#[test]
fn installed_fonts_are_found_by_name_and_can_be_replaced() {
    let mut stage = Stage::new();
    let node = stage.add(BitmapText::new("a", named("Mine", 20.0)));
    // Like upstream, this falls back to a vector font.
    stage.frame();
    let before = stage.elements()[0].texture;
    stage.install(&BitmapFontInstallOptions::new("Mine", stroked(6.0)));
    stage.frame();
    let installed = stage.elements()[0].texture;
    assert_ne!(installed, before);

    let mut options = BitmapFontInstallOptions::new("Mine", style(20.0));
    options.chars = &[];
    let resources = &stage.scene.resources;
    let mut library = resources.get_mut::<BitmapFontLibrary>().unwrap();
    let mut fonts = resources.get_mut().unwrap();
    let textures = &mut stage.scene.textures;
    assert!(library.install(&options, &mut fonts, textures).is_err());
    drop((library, fonts));
    stage.install(&BitmapFontInstallOptions::new("Mine", style(20.0)));
    stage.frame();
    let element = &stage.elements()[0];
    assert!(element.texture.is_some() && element.texture != installed);
    assert!(!stage.scene.textures.contains(installed.unwrap()));

    let textures = &mut stage.scene.textures;
    let mut library = stage
        .scene
        .resources
        .get_mut::<BitmapFontLibrary>()
        .unwrap();
    assert!(library.uninstall("Mine", textures) && !library.uninstall("Mine", textures));
    drop(library);
    stage.frame();
    assert_eq!(stage.elements()[0].texture, before);
    stage.scene.destroy(node).unwrap();
}

#[test]
fn fonts_follow_the_vector_fonts() {
    let mut stage = Stage::new();
    let node = stage.add(BitmapText::new("a", named("Rpixi Test Variable", 50.0)));
    stage.frame();
    let before = stage.bounds(node).right();
    let data = common::font_file("RpixiTestVariable.ttf");
    let mut fonts = stage
        .scene
        .resources
        .get_mut::<rpixi_text::font::FontLibrary>()
        .unwrap();
    fonts.add(data, &Default::default()).unwrap();
    drop(fonts);
    stage.frame();
    assert_ne!(stage.bounds(node).right(), before);
}

#[test]
fn texts_without_a_font_are_reported() {
    let mut stage = Stage::new();
    let node = stage.add(BitmapText::new("a", style(20.0)));
    stage
        .scene
        .resources
        .insert(rpixi_text::font::FontLibrary::new());
    assert_eq!(stage.update().errors.len(), 1);
    assert_eq!(stage.bounds(node).right(), 0.0);
    stage.scene.resources.insert(common::fonts());
    stage.frame();
    assert!(stage.bounds(node).right() > 0.0);

    stage.scene.resources.remove::<BitmapFontLibrary>();
    assert!(!stage.update().errors.is_empty());
}

#[test]
fn glyphs_are_drawn_by_their_cells_only() {
    // Small pages, so that there are several.
    let mut stage = Stage::new();
    let drawing = DynamicFontOptions {
        page_size: 64,
        ..DynamicFontOptions::default()
    };
    let mut options = BitmapFontInstallOptions::new("Small", style(30.0));
    options.drawing = drawing;
    let id = stage.install(&options);
    assert!(stage.bitmap_fonts().get(id).unwrap().pages().len() > 5);
    let node = stage.add(BitmapText::new("The quick brown fox", named("Small", 30.0)));
    stage.frame();
    let small = stage.picture(300, 50);
    // Glyphs of the same page are drawn together.
    let pages = stage.elements().len();
    assert!((2..16).contains(&pages), "{pages} for 16 letters");
    stage.change(node, |text: &mut BitmapText| {
        text.set_style(named("Large", 30.0));
    });
    stage.install(&BitmapFontInstallOptions::new("Large", style(30.0)));
    stage.frame();
    assert_eq!(stage.elements().len(), 1);
    assert!(stage.picture(300, 50).difference(&small) < 0.01);

    // A glyph that is larger than its page is cut off.
    let mut options = BitmapFontInstallOptions::new("Tiny", style(200.0));
    options.drawing.page_size = 16;
    stage.install(&options);
}

#[test]
fn patterns_need_pixels() {
    let mut stage = Stage::new();
    let textures = &mut stage.scene.textures;
    let checks: Vec<u8> = [[255, 0, 0, 255], [0, 0, 255, 255]].concat().repeat(2);
    let pattern = textures
        .create(TextureDescriptor::new(2, 2), checks)
        .unwrap();
    let target = textures
        .create_target(TextureDescriptor::new(2, 2))
        .unwrap();
    let filled = |texture| TextStyle {
        fill: FillStyle {
            paint: rpixi_core::interface::Paint::Pattern(std::rc::Rc::new(
                rpixi_core::interface::Pattern::new(Texture::from(texture)),
            )),
            ..FillStyle::default()
        },
        ..style(100.0)
    };
    let node = stage.add(BitmapText::new("l", filled(pattern)));
    stage.frame();
    let picture = stage.picture(60, 120);
    let [left, top, _, bottom] = picture.ink().unwrap();
    let pair = [left + 3, left + 4].map(|x| picture.at(x, (top + bottom) / 2));
    let sum: Vec<f32> = pair[0].iter().zip(pair[1]).map(|(a, b)| a + b).collect();
    assert_eq!(sum, [1.0, 0.0, 1.0, 2.0], "{pair:?}");

    // It is not known what such a texture shows.
    stage.change(node, |text: &mut BitmapText| text.set_style(filled(target)));
    stage.frame();
    assert_eq!(stage.picture(60, 120).ink(), None);
    let region = TextureRegion::default();
    assert!(stage.scene.textures.write(target, region, &[]).is_err());
}

#[test]
fn numbers_can_be_shown() {
    let mut text = BitmapText::new(42, named(SANS, 10.0)).with_anchor(Point::new(1.0, 0.0));
    assert_eq!(text.text(), "42");
    text.set_text(-1.5);
    assert_eq!((text.text(), text.anchor().x), ("-1.5", 1.0));
}

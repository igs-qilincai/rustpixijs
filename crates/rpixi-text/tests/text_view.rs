//! Texts in a scene.

mod common;

use std::rc::Rc;

use common::{Picture, SANS, Stage, TC, style};
use rpixi_core::interface::{
    BlendMode, ColorStop, Gradient, GradientKind, GradientOptions, NodeKind, Paint, SamplerStyle,
    ScaleMode, SharedResource, WrapMode,
};
use rpixi_core::math::Point;
use rpixi_text::atlas::GlyphAtlas;
use rpixi_text::layout::layout_text;
use rpixi_text::style::{DropShadow, FillStyle, StrokeStyle, TagStyle, TextStyle};
use rpixi_text::text::Text;

fn stroked(width: f32, color: [f32; 3]) -> Option<StrokeStyle> {
    Some(StrokeStyle {
        width,
        fill: FillStyle {
            color,
            ..FillStyle::default()
        },
        ..StrokeStyle::default()
    })
}

fn gradient() -> FillStyle {
    let stop = |offset, color| ColorStop { offset, color };
    let kind = GradientKind::Linear {
        start: Point::ZERO,
        end: Point::new(0.0, 1.0),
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

fn draw(text: Text) -> Picture {
    let mut stage = Stage::new();
    let node = stage.add(text);
    stage.scene.set_position(node, [20.0, 20.0]).unwrap();
    stage.frame();
    stage.picture(200, 120)
}

#[test]
fn texts_share_a_page_and_an_element_with_others() {
    let mut stage = Stage::new();
    stage.add(Text::new(
        "Latin 中文😀",
        TextStyle {
            font_family: vec![SANS.to_owned(), TC.to_owned()],
            ..style(20.0)
        },
    ));
    stage.add(Text::new("more", style(30.0)));
    let report = stage.frame();
    // Two of the letters "t", "n" and so on come twice, but not in the same size.
    assert_eq!(report.counters.glyph_rasterizations, 12);
    let elements = stage.elements();
    assert_eq!(elements.len(), 2);
    assert_eq!(elements[0].texture, elements[1].texture);
    assert_eq!(stage.scene.textures.len(), 1);
    assert_eq!(stage.frame().counters.glyph_rasterizations, 0);
}

/// With a texture of its own, a text is painted as a whole. Otherwise its glyphs are drawn one by one, or as a whole as well
/// if that is the only way.
#[test]
fn glyphs_look_like_the_picture_of_the_whole_text() {
    let nearest = SamplerStyle::new(WrapMode::default(), ScaleMode::Nearest);
    let shadow = |color, alpha, blur, distance| {
        Some(DropShadow {
            color,
            alpha,
            blur,
            distance,
            ..DropShadow::default()
        })
    };
    let red = [1.0, 0.0, 0.0];
    let styles = [
        style(24.0),
        TextStyle {
            fill: FillStyle {
                color: [0.2, 0.4, 1.0],
                alpha: 0.6,
                ..FillStyle::default()
            },
            ..style(24.0)
        },
        TextStyle {
            stroke: stroked(3.0, red),
            ..style(24.0)
        },
        TextStyle {
            stroke: stroked(5.0, red),
            drop_shadow: shadow([0.0; 3], 1.0, 0.0, 6.0),
            letter_spacing: -3.0,
            ..style(24.0)
        },
        TextStyle {
            drop_shadow: shadow([0.0, 1.0, 0.0], 1.0, 0.0, 8.0),
            ..style(24.0)
        },
        TextStyle {
            drop_shadow: shadow([0.0; 3], 0.5, 3.0, 8.0),
            ..style(24.0)
        },
        TextStyle {
            fill: gradient(),
            ..style(24.0)
        },
    ];
    for (index, style) in styles.iter().enumerate() {
        for anchor in [Point::ZERO, Point::new(0.5, 0.25)] {
            let text = Text::new("Ag fi😀\nj中", style.clone()).with_anchor(anchor);
            let found = draw(text);
            let mut text = Text::new("Ag fi😀\nj中", style.clone()).with_anchor(anchor);
            text.set_texture_style(nearest);
            let expected = draw(text);
            assert!(expected.sum(3) > 200.0);
            // Between two pixels, edges that cover each other are filtered before they are put together, or after that.
            let limit = if anchor == Point::ZERO {
                3.5 / 255.0
            } else {
                0.26
            };
            let difference = found.difference(&expected);
            assert!(difference < limit, "{index}, {anchor:?}: {difference}");
            let (found, expected) = (found.sum(3), expected.sum(3));
            assert!((found / expected - 1.0).abs() < 0.01, "{found}, {expected}");
        }
    }
}

#[test]
fn transparent_texts_are_drawn_as_a_whole() {
    let mut stage = Stage::new();
    let text = TextStyle {
        stroke: stroked(4.0, [1.0, 0.0, 0.0]),
        drop_shadow: Some(DropShadow::default()),
        ..style(30.0)
    };
    let node = stage.add(Text::new("Half", text));
    stage.frame();
    let whole = stage.picture(120, 60);
    let quads = |stage: &Stage| stage.elements()[0].positions.len() / 4;
    assert!(quads(&stage) > 4);

    stage.scene.set_alpha(node, 0.5).unwrap();
    assert!(stage.frame().counters.glyph_rasterizations > 0);
    let half = stage.picture(120, 60);
    for (whole, half) in whole
        .pixels
        .iter()
        .flatten()
        .zip(half.pixels.iter().flatten())
    {
        assert!((whole / 2.0 - half).abs() < 1.5 / 255.0);
    }
    // Only the alpha changes from now on.
    stage.scene.set_alpha(node, 0.25).unwrap();
    assert!(stage.frame().rebuilt_groups.is_empty());

    // The picture is gone again.
    stage.scene.set_alpha(node, 1.0).unwrap();
    stage.frame();
    assert_eq!(stage.picture(120, 60), whole);
    stage.scene.set_blend(node, BlendMode::Add).unwrap();
    stage.frame();
    let elements = stage.elements();
    let shown = elements[0].positions.as_chunks::<4>().0.iter();
    assert_eq!(shown.filter(|quad| quad[0] != quad[2]).count(), 1);
}

/// What painting would cost in every frame.
#[test]
fn fading_neither_paints_nor_uploads() {
    let covered = || TextStyle {
        stroke: stroked(4.0, [1.0, 0.0, 0.0]),
        drop_shadow: Some(DropShadow::default()),
        ..style(30.0)
    };
    let painted = || TextStyle {
        fill: gradient(),
        ..style(20.0)
    };
    let mut stage = Stage::new();
    let group = stage.scene.create(NodeKind::Container);
    stage.scene.add_child(stage.root, group).unwrap();
    let nodes = [covered(), painted()].map(|style| {
        let node = stage.scene.create_view(Text::new("Fade😀", style));
        stage.scene.add_child(group, node).unwrap();
        node
    });
    let expect_work = |stage: &mut Stage, is_expected: bool, what: &str| {
        let rasterized = stage.frame().counters.glyph_rasterizations;
        let uploads = &stage.recording().uploads;
        assert!(
            is_expected || rasterized == 0,
            "{what}: {rasterized} glyphs"
        );
        assert_eq!(!uploads.is_empty(), is_expected, "{what}: {uploads:?}");
    };
    expect_work(&mut stage, true, "the first frame");
    stage.scene.set_alpha(group, 0.5).unwrap();
    expect_work(&mut stage, true, "the first transparent frame");

    // Also through 1, where the letters are drawn one by one.
    let alphas = (0..100).map(|frame| ((frame as f32 * 0.2).sin() * 1.5).clamp(0.0, 1.0));
    let mut wholes = 0;
    for alpha in alphas {
        wholes += u32::from(alpha == 1.0);
        stage.scene.set_alpha(group, alpha).unwrap();
        expect_work(&mut stage, false, "another alpha of the parent");
        stage.scene.set_alpha(group, 1.0).unwrap();
        for node in nodes {
            stage.scene.set_alpha(node, alpha).unwrap();
        }
        expect_work(&mut stage, false, "another alpha");
    }
    assert!(wholes > 20, "{wholes}");
    for node in nodes {
        stage.scene.set_alpha(node, 1.0).unwrap();
    }
    for blend in [BlendMode::Add, BlendMode::Normal, BlendMode::Multiply] {
        stage.scene.set_blend(group, blend).unwrap();
        expect_work(&mut stage, false, "another blend mode");
    }
    stage.scene.set_blend(group, BlendMode::Normal).unwrap();
    stage.scene.set_alpha(group, 0.5).unwrap();
    for node in nodes {
        stage.change(node, |text: &mut Text| {
            text.set_anchor(Point::new(0.5, 0.5))
        });
    }
    expect_work(&mut stage, false, "another anchor");

    // Something else is painted once, also if it changes while the letters are drawn one by one.
    for alpha in [0.5, 1.0] {
        stage.scene.set_alpha(group, alpha).unwrap();
        stage.scene.set_alpha(nodes[0], 1.0).unwrap();
        stage.frame();
        let size = 31.0 + alpha;
        stage.change(nodes[0], |text: &mut Text| {
            text.style_mut().font_size = size
        });
        expect_work(&mut stage, true, "another size");
        stage.scene.set_alpha(group, 0.25).unwrap();
        expect_work(&mut stage, alpha == 1.0, "the new size becomes transparent");
        stage.scene.set_alpha(group, 0.5).unwrap();
        expect_work(&mut stage, false, "the alpha after that");
        let found = stage.picture_of(140, 60, |node| node == nodes[0]);

        let mut new = Stage::new();
        let text = TextStyle {
            font_size: size,
            ..covered()
        };
        let node = new.add(Text::new("Fade😀", text).with_anchor(Point::new(0.5, 0.5)));
        new.scene.set_alpha(node, 0.5).unwrap();
        new.frame();
        assert_eq!(found, new.picture(140, 60));
    }
}

/// Texts keep their pictures for the case that they become transparent again, but not at any price.
#[test]
fn pictures_that_are_not_shown_make_room() {
    let mut stage = Stage::new();
    let style = TextStyle {
        stroke: stroked(4.0, [1.0, 0.0, 0.0]),
        ..style(40.0)
    };
    let nodes: Vec<_> = (0..500)
        .map(|index| stage.add(Text::new(format_args!("Number {index}"), style.clone())))
        .collect();
    stage.frame();
    let pages = |stage: &Stage| {
        let atlas = stage.scene.resources.get::<GlyphAtlas>().unwrap();
        atlas.page_count()
    };
    let before = pages(&stage);
    for alpha in [0.5, 1.0] {
        for node in &nodes {
            stage.scene.set_alpha(*node, alpha).unwrap();
        }
        stage.frame();
    }
    let most = pages(&stage);
    stage.frame();
    stage.frame();
    assert!(most > before + 2, "{most} pages");
    assert!(pages(&stage) <= before + 2, "{} pages", pages(&stage));

    // One that is gone is painted again.
    let found = |stage: &mut Stage, alpha: f32| {
        stage.scene.set_alpha(nodes[0], alpha).unwrap();
        stage.frame();
        stage.picture_of(200, 60, |node| node == nodes[0])
    };
    let whole = found(&mut stage, 1.0);
    let half = found(&mut stage, 0.5);
    for (whole, half) in whole.pixels.iter().zip(&half.pixels) {
        assert!((whole[3] / 2.0 - half[3]).abs() < 1.5 / 255.0);
    }
    for node in nodes {
        stage.scene.destroy(node).unwrap();
    }
    for index in 0..500 {
        let node = stage.add(Text::new(format_args!("Number {index}"), style.clone()));
        stage.scene.set_alpha(node, 0.5).unwrap();
        stage.frame();
        stage.scene.set_alpha(node, 1.0).unwrap();
        if index % 2 == 0 {
            stage.change(node, |text: &mut Text| text.set_text("Other"));
        }
        stage.frame();
        stage.scene.destroy(node).unwrap();
    }
    stage.frame();
    stage.frame();
    assert!(pages(&stage) <= 2, "{} pages", pages(&stage));
}

#[test]
fn overlapping_letters_of_transparent_texts_do_not_add_up() {
    let mut stage = Stage::new();
    let style = TextStyle {
        letter_spacing: -6.0,
        ..style(30.0)
    };
    let node = stage.add(Text::new("HHHH", style));
    stage.scene.set_alpha(node, 0.5).unwrap();
    stage.frame();
    let picture = stage.picture(120, 60);
    let most = picture
        .pixels
        .iter()
        .map(|pixel| pixel[3])
        .fold(0.0, f32::max);
    assert!((most - 0.5).abs() < 0.01, "{most}");
}

#[test]
fn bounds_are_those_of_the_layout() {
    let mut stage = Stage::new();
    let text = Text::new("Bounds\n2", style(20.0)).with_anchor(Point::new(0.5, 1.0));
    let node = stage.add(text);
    let expected = {
        let mut fonts = common::fonts();
        layout_text(&mut fonts, "Bounds\n2", &style(20.0)).unwrap()
    };
    let bounds = stage.bounds(node);
    assert_eq!(
        (bounds.min_x, bounds.max_x),
        (-0.5 * expected.width, 0.5 * expected.width)
    );
    assert_eq!((bounds.min_y, bounds.max_y), (-expected.height, 0.0));
    let mut contains = |x, y| stage.scene.view_contains(node, Point::new(x, y)).unwrap();
    assert!(contains(0.0, -1.0) && contains(-0.4 * expected.width, -expected.height + 1.0));
    assert!(!contains(0.0, 1.0) && !contains(0.6 * expected.width, -1.0));
}

#[test]
fn trimmed_texts_begin_with_their_ink() {
    for anchor in [Point::ZERO, Point::new(1.0, 1.0)] {
        let style = TextStyle {
            trim: true,
            ..style(40.0)
        };
        let mut stage = Stage::new();
        let node = stage.add(Text::new("x", style).with_anchor(anchor));
        stage.scene.set_position(node, [50.0, 50.0]).unwrap();
        let bounds = stage.bounds(node);
        let (width, height) = (bounds.max_x - bounds.min_x, bounds.max_y - bounds.min_y);
        assert!(width < 30.0 && height < 30.0, "{width} x {height}");
        stage.frame();
        let [left, top, right, bottom] = stage.picture(100, 100).ink().unwrap();
        let expected = [bounds.min_x, bounds.min_y, bounds.max_x, bounds.max_y];
        for (found, expected) in [left, top, right, bottom].into_iter().zip(expected) {
            assert!((found as f32 - 50.0 - expected).abs() <= 1.0);
        }
    }
}

#[test]
fn a_higher_resolution_has_more_pixels_but_not_more_size() {
    let mut stage = Stage::new();
    stage.resolution = 2.0;
    let node = stage.add(Text::new("A", style(40.0)));
    let size = |stage: &Stage| {
        let element = &stage.elements()[0];
        let [u, v] = [0, 1].map(|axis| element.uvs[2][axis] - element.uvs[0][axis]);
        let [x, y] = [0, 1].map(|axis| element.positions[2][axis] - element.positions[0][axis]);
        ([u * 512.0, v * 512.0], [x, y])
    };
    stage.frame();
    let (pixels, units) = size(&stage);
    assert!((pixels[0] - units[0] * 2.0).abs() < 0.01 && (pixels[1] - units[1] * 2.0).abs() < 0.01);
    stage.change(node, |text: &mut Text| text.set_resolution(Some(1.0)));
    stage.frame();
    let (pixels, units) = size(&stage);
    assert!((pixels[0] - units[0]).abs() < 0.01 && (pixels[1] - units[1]).abs() < 0.01);
    // The resolution of the renderer does not matter any more.
    stage.resolution = 3.0;
    assert_eq!(stage.frame().counters.glyph_rasterizations, 0);
}

#[test]
fn colors_of_tags_need_no_second_element() {
    let mut stage = Stage::new();
    let tag = TagStyle {
        fill: Some(FillStyle {
            color: [1.0, 0.0, 0.0],
            ..FillStyle::default()
        }),
        ..TagStyle::default()
    };
    let style = TextStyle {
        tag_styles: Some(Rc::new([("red".to_owned(), tag)])),
        ..style(20.0)
    };
    stage.add(Text::new("a<red>b</red>c", style));
    stage.frame();
    let elements = stage.elements();
    assert_eq!(elements.len(), 1);
    let colors: Vec<_> = (0..3).map(|glyph| elements[0].colors[glyph * 4]).collect();
    assert_eq!(colors, [[1.0; 4], [1.0, 0.0, 0.0, 1.0], [1.0; 4]]);
}

#[test]
fn glyphs_without_a_text_make_room_for_others() {
    let mut stage = Stage::new();
    let kept = stage.add(Text::new("kept", style(50.0)));
    let changing = stage.add(Text::new("", style(10.0)));
    stage.frame();
    let before = stage.picture_of(150, 60, |node| node == kept);
    for step in 0..400 {
        stage.change(changing, |text: &mut Text| {
            text.style_mut().font_size = 30.0 + step as f32 * 0.25;
            text.set_text("Size of the text");
        });
        stage.frame();
    }
    let atlas = |stage: &Stage| {
        let atlas = stage.scene.resources.get::<GlyphAtlas>().unwrap();
        atlas.page_count()
    };
    assert!(atlas(&stage) <= 3, "{} pages", atlas(&stage));
    assert_eq!(stage.picture_of(150, 60, |node| node == kept), before);

    // A lot of glyphs, most of which are not needed any more.
    stage.change(changing, |text: &mut Text| {
        let letters: String = (0..12)
            .map(|size| format!("<s{size}>AaBbCcDdEeFf</s{size}>"))
            .collect();
        let tag = |size: u32| TagStyle {
            font_size: Some(100.0 + size as f32),
            ..TagStyle::default()
        };
        let tags: Vec<_> = (0..12)
            .map(|size| (format!("s{size}"), tag(size)))
            .collect();
        text.style_mut().tag_styles = Some(tags.into());
        text.set_text(letters);
    });
    stage.frame();
    let most = atlas(&stage);
    stage.scene.destroy(changing).unwrap();
    stage.frame();
    stage.frame();
    assert!(
        atlas(&stage) < most && atlas(&stage) <= 2,
        "{} of {most}",
        atlas(&stage)
    );
    assert_eq!(stage.picture_of(150, 60, |node| node == kept), before);
    assert_eq!(stage.scene.textures.len(), atlas(&stage));

    stage.scene.destroy(kept).unwrap();
    stage.frame();
    assert!(atlas(&stage) <= 2);
}

/// Moving everything to fewer pages means new vertices for all texts and a new upload of the pages.
#[test]
fn a_small_text_that_changes_moves_nothing() {
    let letters = String::from_utf8(common::font_file("characters-tc.txt")).unwrap();
    let ideographs = letters
        .chars()
        .filter(|letter| ('\u{4e00}'..='\u{9fff}').contains(letter));
    let letters: Vec<char> = ideographs.take(500).collect();
    let chinese = TextStyle {
        font_family: vec![TC.to_owned()],
        ..style(18.0)
    };

    // These need a page and a part of the next one.
    let mut stage = Stage::new();
    for part in letters.chunks(20) {
        stage.add(Text::new(String::from_iter(part), chinese.clone()));
    }
    let counter = stage.add(Text::new("", style(18.0)));
    stage.frame();
    let version = |stage: &Stage| {
        let atlas = stage.scene.resources.get::<GlyphAtlas>().unwrap();
        (atlas.page_count(), atlas.version())
    };
    for step in 0..20 {
        stage.change(counter, |text: &mut Text| text.set_text(step * 7));
        stage.frame();
    }
    let before = version(&stage);
    assert_eq!(before.0, 2);
    for step in 0..50 {
        stage.change(counter, |text: &mut Text| text.set_text(step * 7));
        stage.frame();
    }
    assert_eq!(version(&stage), before);
}

/// Glyphs that come and go all the time do not make the atlas forget in which order others were used.
#[test]
fn the_oldest_glyphs_go_first() {
    let mut stage = Stage::new();
    let node = stage.add(Text::new("", style(200.0)));
    let mut show = |text: &str| {
        stage.change(node, |view: &mut Text| view.set_text(text));
        stage.frame().counters.glyph_rasterizations
    };
    show("ABCDEFG");
    for _ in 0..200 {
        show(".");
        show(",");
    }
    for text in ["HKLMNOP", "QRSTUVX", "abcdefg", "hkmnopq"] {
        assert_eq!(show(text), 7);
    }
    show("");
    assert_eq!(show("hkmnopq"), 0);
    assert_eq!(show("ABCDEFG"), 7);
}

#[test]
fn pictures_use_their_place_again() {
    let mut stage = Stage::new();
    let style = TextStyle {
        fill: gradient(),
        ..style(30.0)
    };
    let node = stage.add(Text::new("Score: 888", style));
    stage.frame();
    for step in 0..50 {
        stage.change(node, |text: &mut Text| {
            text.set_text(format_args!("Score: {step}"))
        });
        stage.frame();
        assert_eq!(stage.scene.textures.len(), 1);
    }
    // A large one has a texture of its own, and gives it back.
    stage.change(node, |text: &mut Text| text.style_mut().font_size = 200.0);
    stage.frame();
    assert_eq!(stage.scene.textures.len(), 2);
    stage.scene.destroy(node).unwrap();
    stage.frame();
    stage.frame();
    assert_eq!(stage.scene.textures.len(), 1);
}

#[test]
fn huge_and_odd_texts_are_harmless() {
    let mut stage = Stage::new();
    let text = TextStyle {
        fill: gradient(),
        ..style(3000.0)
    };
    let node = stage.add(Text::new("Huge", text));
    stage.frame();
    let element = stage.elements().remove(0);
    let source = stage.scene.textures.get(element.texture.unwrap()).unwrap();
    assert!(source.descriptor().width <= 8192 && source.descriptor().height <= 8192);
    assert!(element.positions[2][0] > 3000.0);
    stage.change(node, |text: &mut Text| text.set_style(style(3000.0)));
    stage.frame();
    assert!(!stage.elements().is_empty());
    for value in [f32::NAN, f32::INFINITY, -1.0, 0.0, f32::MAX] {
        for change in [
            (|style, value| style.font_size = value) as fn(&mut TextStyle, f32),
            |style, value| style.padding = value,
            |style, value| style.letter_spacing = value,
            |style, value| {
                style.drop_shadow = Some(DropShadow {
                    blur: value,
                    distance: value,
                    ..DropShadow::default()
                });
            },
            |style, value| {
                style.stroke = Some(StrokeStyle {
                    width: value,
                    ..StrokeStyle::default()
                });
            },
        ] {
            stage.change(node, |text: &mut Text| {
                let mut style = style(20.0);
                change(&mut style, value);
                text.set_style(style);
            });
            stage.frame();
        }
        stage.change(node, |text: &mut Text| text.set_resolution(Some(value)));
        stage.frame();
        stage.change(node, |text: &mut Text| text.set_resolution(None));
    }
}

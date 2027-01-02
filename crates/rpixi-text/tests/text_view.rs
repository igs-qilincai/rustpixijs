//! Texts in a scene.

mod common;

use std::collections::HashSet;
use std::rc::Rc;

use common::{Picture, SANS, Stage, TC, style};
use rpixi_core::interface::{
    BlendMode, ColorStop, Filter, FilterProgram, FilterResolution, Gradient, GradientKind,
    GradientOptions, NodeKind, Paint, SamplerStyle, ScaleMode, Shader, ShaderSource,
    SharedResource, TextureContent, TextureDescriptor, TextureSpace, WrapMode,
};
use rpixi_core::math::Point;
use rpixi_text::atlas::GlyphAtlas;
use rpixi_text::layout::layout_text;
use rpixi_text::style::{DropShadow, FillStyle, StrokeStyle, TagStyle, TextBaseline, TextStyle};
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
            stroke: stroked(3.0, red).map(|stroke| StrokeStyle {
                fill: FillStyle {
                    alpha: 0.5,
                    ..stroke.fill
                },
                ..stroke
            }),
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
    let close = TextStyle {
        letter_spacing: -12.0,
        ..style(30.0)
    };
    let low = TextStyle {
        line_height: 12.0,
        ..style(30.0)
    };
    for (text, style) in [("HHHH", close), ("H\nH", low)] {
        let mut stage = Stage::new();
        let node = stage.add(Text::new(text, style));
        let most = |stage: &Stage| {
            let picture = stage.picture(120, 80);
            let alphas = picture.pixels.iter().map(|pixel| pixel[3]);
            alphas.fold(0.0, f32::max)
        };
        // The letters do overlap: two quads or more cover a pixel.
        stage.frame();
        let quads: Vec<_> = stage
            .elements()
            .iter()
            .flat_map(|one| one.positions.as_chunks::<4>().0.to_vec())
            .collect();
        let meets = |a: &[[f32; 2]; 4], b: &[[f32; 2]; 4]| {
            (0..2).all(|axis| a[0][axis] + 2.0 < b[2][axis] && b[0][axis] + 2.0 < a[2][axis])
        };
        assert!(meets(&quads[0], &quads[1]), "{text}");
        stage.scene.set_alpha(node, 0.5).unwrap();
        stage.frame();
        let most = most(&stage);
        assert!((most - 0.5).abs() < 0.01, "{text}: {most}");
    }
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

/// PixiJS draws a text into a canvas of whole pixels. The anchor is a part of that, except for the padding.
#[test]
fn anchors_are_parts_of_whole_pixels() {
    for (font_size, padding, resolution) in [
        (21.0, 0.0, 1.0),
        (21.0, 3.3, 1.0),
        (22.0, 3.3, 1.3),
        (23.0, 0.0, 2.7),
        (24.3, 0.0, 4.0),
    ] {
        let corner = |anchor| {
            let style = TextStyle {
                padding,
                ..style(font_size)
            };
            let text = Text::new("Anchor", style).with_anchor(anchor);
            let mut stage = Stage::new();
            let node = stage.add(text.with_resolution(resolution));
            stage.frame();
            let layout = stage.view::<Text>(node).layout();
            let size = [layout.width, layout.height];
            (size, stage.elements()[0].positions[0])
        };
        let (size, start) = corner(Point::ZERO);
        let (_, moved) = corner(Point::new(0.5, 1.0));
        for (axis, anchor) in [0.5, 1.0].into_iter().enumerate() {
            let units = (size[axis] + 2.0 * padding).ceil();
            let canvas = (units * resolution).ceil() / resolution;
            let expected = -anchor * (canvas - 2.0 * padding);
            let found = moved[axis] - start[axis];
            assert!((found - expected).abs() < 1e-3, "{found}, {expected}");
        }
    }
}

#[test]
fn clipping_changes_only_the_quads_and_keeps_their_texture_coordinates_in_step() {
    for (size, padding, resolution) in [(16.0, 0.0, 1.0), (24.25, 2.25, 1.3), (32.0, 1.0, 2.0)] {
        for picture in [false, true] {
            for trim in [false, true] {
                for anchor in [Point::ZERO, Point::new(0.25, 0.5), Point::splat(1.0)] {
                    let mut stage = Stage::new();
                    let mut text = Text::new(
                        "g",
                        TextStyle {
                            trim,
                            padding,
                            text_baseline: TextBaseline::Top,
                            ..style(size)
                        },
                    )
                    .with_anchor(anchor)
                    .with_resolution(resolution);
                    if picture {
                        text.set_texture_style(SamplerStyle::new(
                            WrapMode::default(),
                            ScaleMode::Nearest,
                        ));
                    }
                    assert!(!text.clip_to_canvas());
                    let node = stage.add(text);
                    stage.frame();
                    let bounds = stage.bounds(node);
                    let before = &stage.elements()[0];
                    let texture_count = stage.scene.textures.len();
                    stage.change(node, |text: &mut Text| text.set_clip_to_canvas(true));
                    assert_eq!(stage.frame().counters.glyph_rasterizations, 0);
                    assert_eq!(stage.bounds(node), bounds);
                    assert_eq!(stage.scene.children(stage.root), [node]);
                    assert_eq!(stage.scene.textures.len(), texture_count);
                    let after = &stage.elements()[0];
                    assert_eq!(before.texture, after.texture);
                    assert!(
                        after.positions[2][1] < before.positions[2][1],
                        "size={size}, trim={trim}, picture={picture}"
                    );
                    if !trim {
                        let layout = stage.view::<Text>(node).layout();
                        let height = ((layout.height + padding * 2.0).ceil() * resolution).ceil()
                            / resolution;
                        let bottom = (height - padding) - anchor.y * (height - 2.0 * padding);
                        assert!((after.positions[2][1] - bottom).abs() < 0.002);
                    }
                    for axis in 0..2 {
                        let first = before.positions[0][axis];
                        let span = before.positions[2][axis] - first;
                        let uv = before.uvs[0][axis];
                        let range = before.uvs[2][axis] - uv;
                        for i in 0..4 {
                            let fraction = (after.positions[i][axis] - first) / span;
                            let expected = uv + fraction * range;
                            assert!((expected - after.uvs[i][axis]).abs() < 1e-6);
                        }
                    }
                    stage.change(node, |text: &mut Text| text.set_clip_to_canvas(false));
                    assert_eq!(stage.frame().counters.glyph_rasterizations, 0);
                    let restored = &stage.elements()[0];
                    assert_eq!(before.positions, restored.positions);
                    assert_eq!(before.uvs, restored.uvs);
                }
            }
        }
    }
}

/// A texture begins in the corner of the canvas, which has the padding around the text.
#[test]
fn textures_begin_outside_of_the_padding() {
    for padding in [0.0, 3.0] {
        let mut stage = Stage::new();
        let pixels = [[255, 0, 0, 255], [0, 0, 255, 255]].map(|color| [color; 4]);
        let descriptor = TextureDescriptor::new(8, 1);
        let pixels = pixels.as_flattened().as_flattened().to_vec();
        let texture = stage.scene.textures.create(descriptor, pixels).unwrap();
        let fill = FillStyle {
            paint: Paint::Texture {
                texture: texture.into(),
                matrix: None,
                space: TextureSpace::Global,
            },
            ..FillStyle::default()
        };
        let style = TextStyle {
            fill,
            padding,
            ..style(100.0)
        };
        stage.add(Text::new("H", style));
        stage.frame();
        let picture = stage.picture(80, 120);
        // The bar of the letter is opaque.
        let rows = (0..120).filter(|y| (20..50).all(|x| picture.at(x, *y)[3] > 0.99));
        let bar = rows.min().unwrap();
        for x in 20..50 {
            let is_red = (x + padding as usize) % 8 < 4;
            let [red, _, blue, _] = picture.at(x, bar);
            assert_eq!(is_red, red > blue, "{x}, {padding}");
        }
    }
}

/// Strokes lie under all letters, also if these do not fit into the same texture.
#[test]
fn letters_in_several_textures_are_drawn_in_order() {
    let plain = style(450.0);
    let style = TextStyle {
        stroke: stroked(40.0, [1.0, 0.0, 0.0]),
        letter_spacing: -60.0,
        ..plain.clone()
    };
    let draw = |text: Text| {
        let mut stage = Stage::new();
        // The last letters share a texture with the first strokes, but not with their own ones.
        stage.add(Text::new("EF", plain.clone()));
        let node = stage.add(text);
        stage.frame();
        let textures: HashSet<_> = stage.elements().iter().map(|one| one.texture).collect();
        let picture = stage.picture_of(1500, 600, |shown| shown == node);
        (picture, textures.len())
    };
    let (found, textures) = draw(Text::new("ABCDEF", style.clone()));
    assert!(textures > 1);
    let mut text = Text::new("ABCDEF", style);
    text.set_auto_generate_mipmaps(true);
    let (expected, _) = draw(text);
    let difference = found.difference(&expected);
    assert!(difference < 3.5 / 255.0, "{difference}");
}

#[test]
fn trimmed_texts_begin_with_their_ink() {
    for anchor in [Point::ZERO, Point::new(1.0, 1.0)] {
        let style = TextStyle {
            trim: true,
            ..style(40.0)
        };
        let mut stage = Stage::new();
        let node = stage.add(Text::new("  x", style).with_anchor(anchor));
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
    // The page stays because of this one.
    let other = stage.add(Text::new("other", common::style(20.0)));
    let node = stage.add(Text::new("Score: 888", style.clone()));
    stage.frame();
    for step in 0..50 {
        stage.change(node, |text: &mut Text| {
            text.set_text(format_args!("Score: {step}"))
        });
        stage.frame();
        assert_eq!(stage.scene.textures.len(), 1);
    }
    let mut node = node;
    for step in 0..200 {
        stage.scene.destroy(node).unwrap();
        let score = format!("Score: {step}");
        node = stage.add(Text::new(score, style.clone()));
        stage.frame();
        assert_eq!(stage.scene.textures.len(), 1);
    }
    // A large one has a texture of its own, and gives it back.
    stage.change(node, |text: &mut Text| text.style_mut().font_size = 200.0);
    stage.frame();
    assert_eq!(stage.scene.textures.len(), 2);
    let atlas = stage.scene.resources.get::<GlyphAtlas>().unwrap();
    assert_eq!(atlas.version(), 0);
    drop(atlas);
    stage.scene.destroy(other).unwrap();
    stage.scene.destroy(node).unwrap();
    stage.frame();
    stage.frame();
    assert_eq!(stage.scene.textures.len(), 1);
}

#[test]
fn a_small_picture_does_not_keep_the_place_of_a_large_one() {
    let mut stage = Stage::new();
    let painted = TextStyle {
        fill: gradient(),
        ..style(200.0)
    };
    // So large that it has a texture of its own.
    let node = stage.add(Text::new("Large text", painted));
    let mut texture_at = |font_size: f32| {
        stage.change(node, |text: &mut Text| {
            text.style_mut().font_size = font_size
        });
        stage.frame();
        stage.elements()[0].texture
    };
    let large = texture_at(200.0);
    assert_eq!(texture_at(180.0), large);
    assert_ne!(texture_at(20.0), large);
}

/// They would show up in the mipmaps.
#[test]
fn nothing_is_left_of_an_older_and_larger_picture() {
    let mut stage = Stage::new();
    let mut text = Text::new("HHHH", style(40.0));
    text.set_auto_generate_mipmaps(true);
    let node = stage.add(text);
    stage.frame();
    let texture = stage.elements()[0].texture;
    stage.change(node, |text: &mut Text| text.set_text("HHH"));
    stage.frame();
    let element = stage.elements().remove(0);
    assert_eq!(element.texture, texture);

    let source = stage.scene.textures.get(texture.unwrap()).unwrap();
    let TextureContent::Pixels(levels) = source.content() else {
        panic!("no pixels");
    };
    let width = source.descriptor().width as usize;
    let right = (element.uvs[2][0] * width as f32).round() as usize;
    let rows = levels[0].chunks(width * 4);
    let (shown, others): (Vec<_>, Vec<_>) = rows.map(|row| row.split_at(right * 4)).unzip();
    assert!(others[0].len() > 4 * 10);
    assert!(shown.concat().iter().any(|value| *value > 0));
    assert!(others.concat().iter().all(|value| *value == 0));
}

#[test]
fn images_of_glyphs_for_pictures_are_not_kept_forever() {
    let mut stage = Stage::new();
    let painted = TextStyle {
        fill: gradient(),
        ..style(200.0)
    };
    let node = stage.add(Text::new("", painted));
    let mut show = |text: &str, font_size: f32| {
        stage.change(node, |view: &mut Text| {
            view.set_text(text);
            view.style_mut().font_size = font_size;
        });
        stage.frame().counters.glyph_rasterizations
    };
    assert_eq!(show("ABC", 200.0), 3);
    show("DEF", 200.0);
    assert_eq!(show("ABC", 200.0), 0);
    // About 6 MB. Some are needed twice, because the others are dropped while a text is painted.
    for step in 0..30 {
        assert!(show("DEFHKLMN", 201.0 + step as f32) >= 8);
    }
    assert_eq!(show("ABC", 200.0), 3);
}

/// A canvas blurs the shadow of a whole line. If each letter had a shadow of its own, they would cover each other.
#[test]
fn blurred_shadows_of_letters_add_up() {
    let shadow = |text: &str| {
        let style = TextStyle {
            drop_shadow: Some(DropShadow {
                alpha: 1.0,
                angle: std::f32::consts::FRAC_PI_2,
                blur: 8.0,
                distance: 60.0,
                ..DropShadow::default()
            }),
            ..style(20.0)
        };
        let picture = draw(Text::new(text, style));
        // Below the letters.
        let pixels = &picture.pixels[60 * picture.width..];
        pixels.iter().map(|pixel| pixel[3]).sum::<f32>()
    };
    let (one, four) = (shadow("I"), shadow("IIII"));
    assert!((four / one / 4.0 - 1.0).abs() < 0.03, "{one}, {four}");
}

/// The application applies them, see its tests.
#[test]
fn pictures_with_filters_wait_until_these_are_applied() {
    let filter = || {
        let program = FilterProgram::Shader(Shader::new(ShaderSource::new("", "")));
        Filter {
            padding: 5.0,
            ..Filter::new(program)
        }
    };
    let waiting = |stage: &mut Stage| {
        stage.frame();
        std::mem::take(&mut stage.unfiltered)
    };
    let mut stage = Stage::new();
    stage.resolution = 2.0;
    let filters: Rc<[Filter]> = Rc::new([filter(), filter()]);
    let filtered = TextStyle {
        filters: Some(Rc::clone(&filters)),
        ..style(30.0)
    };
    let node = stage.add(Text::new("888", filtered));
    let first = waiting(&mut stage);
    assert_eq!(first.len(), 1);
    assert!(Rc::ptr_eq(&first[0].filters, &filters));
    let element = &stage.elements()[0];
    assert_eq!(element.texture, Some(first[0].target));
    // The canvas of PixiJS, with the padding of both filters. They have a resolution of 1, and the text one of 2.
    let layout = stage.view::<Text>(node).layout();
    let size = [layout.width, layout.height].map(|length| (length + 20.0).ceil());
    let descriptor = |id| stage.scene.textures.get(id).unwrap().descriptor().clone();
    let (painted, target) = (descriptor(first[0].texture), descriptor(first[0].target));
    assert_eq!(
        [painted.width, painted.height].map(|side| side as f32 / 2.0),
        size
    );
    assert_eq!([target.width, target.height].map(|side| side as f32), size);
    assert_eq!((painted.resolution, target.resolution), (2.0, 1.0));
    assert_eq!(element.positions[0], [-10.0, -10.0]);
    assert_eq!(element.positions[2], [size[0] - 10.0, size[1] - 10.0]);

    assert!(waiting(&mut stage).is_empty());
    // As large as before.
    stage.change(node, |text: &mut Text| text.set_text("808"));
    let second = waiting(&mut stage);
    assert_eq!(second.len(), 1);
    assert_eq!(
        (second[0].texture, second[0].target),
        (first[0].texture, first[0].target)
    );
    let others: Rc<[Filter]> = Rc::new([filter(), filter()]);
    stage.change(node, |text: &mut Text| {
        text.style_mut().filters = Some(Rc::clone(&others));
    });
    let changed = waiting(&mut stage);
    assert!(changed.len() == 1 && Rc::ptr_eq(&changed[0].filters, &others));
    assert_eq!(changed[0].target, first[0].target);
    stage.change(node, |text: &mut Text| text.set_text("8888"));
    let third = waiting(&mut stage);
    assert_eq!(third.len(), 1);
    assert_ne!(third[0].target, first[0].target);
    stage.frame();
    assert_eq!(stage.scene.textures.len(), 2);

    // A new device needs all of them again, but only once.
    for times in [1, 2] {
        for _ in 0..times {
            let mut atlas = stage.scene.resources.get_mut::<GlyphAtlas>().unwrap();
            atlas.filter_again();
        }
        assert_eq!(waiting(&mut stage).len(), 1);
    }

    // Without an enabled one, there is nothing to do.
    let disabled = Filter {
        enabled: false,
        ..filter()
    };
    stage.change(node, |text: &mut Text| {
        text.style_mut().filters = Some(Rc::new([disabled]));
    });
    assert!(waiting(&mut stage).is_empty());
    stage.frame();
    // It is with the glyphs now.
    assert_eq!(stage.scene.textures.len(), 1);

    stage.change(node, |text: &mut Text| {
        text.style_mut().filters = Some(filters)
    });
    stage.scene.destroy(node).unwrap();
    assert!(waiting(&mut stage).is_empty());
}

/// The filters do nothing here, so that only the way through the two textures is tested.
#[test]
fn pictures_with_filters_have_the_place_of_those_without() {
    let filter = |resolution| -> Rc<[Filter]> {
        let program = FilterProgram::Shader(Shader::new(ShaderSource::new("", "")));
        Rc::new([Filter {
            resolution,
            ..Filter::new(program)
        }])
    };
    let mut stage = Stage::new();
    let nodes = [
        None,
        Some(filter(FilterResolution::Inherit)),
        Some(filter(FilterResolution::Fixed(1.0))),
    ]
    .map(|filters| {
        let mut text = Text::new(
            "",
            TextStyle {
                filters,
                ..style(20.0)
            },
        );
        // So that it is a picture in any case.
        text.set_auto_generate_mipmaps(true);
        let node = stage.add(text);
        stage.scene.set_position(node, [10.0, 10.0]).unwrap();
        node
    });
    let compare = |stage: &mut Stage, text: &str, size: f32, resolution: f32| {
        stage.resolution = resolution;
        for node in nodes {
            stage.change(node, |view: &mut Text| {
                view.set_text(text);
                view.style_mut().font_size = size;
            });
        }
        stage.frame();
        let [plain, inherit, fixed] =
            nodes.map(|node| stage.picture_of(160, 120, |other| other == node));
        for filtered in [inherit, fixed] {
            let difference = filtered.difference(&plain);
            let what = format!("{text} {size} {resolution}: {difference}");
            assert!(difference < 1e-3, "{what}");
        }
        for picture in &stage.unfiltered {
            let painted = stage.scene.textures.get(picture.texture).unwrap();
            assert_eq!(painted.descriptor().resolution, resolution);
        }
    };
    for (text, size, resolution) in [
        ("888", 20.0, 1.0),
        ("808", 20.0, 1.0),
        ("808", 20.0, 1.5),
        ("8", 23.0, 1.5),
    ] {
        compare(&mut stage, text, size, resolution);
    }
    // Some of these have as many pixels at one resolution as at the other.
    for size in 10..30 {
        compare(&mut stage, "HI", size as f32, 2.0);
        compare(&mut stage, "HI", size as f32 * 2.0, 1.0);
    }
    // A smaller picture could take the place of a larger one, but not that of one with filters.
    for node in nodes {
        stage.change(node, |view: &mut Text| view.style_mut().filters = None);
    }
    compare(&mut stage, "HI", 50.0, 1.0);
    assert!(stage.unfiltered.is_empty());
}

/// Filters see what is at the edges of the picture, so these have to be those of PixiJS.
#[test]
fn trimmed_pictures_with_filters_end_with_their_ink() {
    let program = FilterProgram::Shader(Shader::new(ShaderSource::new("", "")));
    for padding in [0.0, 3.0] {
        let mut stage = Stage::new();
        let node = stage.add(Text::new(
            "HI",
            TextStyle {
                trim: true,
                padding,
                filters: Some(Rc::new([Filter::new(program.clone())])),
                ..style(30.0)
            },
        ));
        stage.frame();
        let bounds = stage.bounds(node);
        let element = &stage.elements()[0];
        assert_eq!(element.positions[0], [-padding; 2]);
        let end = [bounds.max_x + padding, bounds.max_y + padding];
        assert_eq!(element.positions[2], end);
    }
}

#[test]
fn a_picture_follows_its_style_and_resolution() {
    let mut stage = Stage::new();
    let node = stage.add(Text::new("Ag", style(30.0)));
    let nearest = SamplerStyle::new(WrapMode::default(), ScaleMode::Nearest);
    let mut height = 0;
    for (sampler, has_mipmaps, resolution) in [
        (nearest, false, 1.0),
        (nearest, true, 1.0),
        (SamplerStyle::default(), true, 1.0),
        (SamplerStyle::default(), true, 3.0),
    ] {
        stage.change(node, |text: &mut Text| {
            text.set_texture_style(sampler);
            text.set_auto_generate_mipmaps(has_mipmaps);
            text.set_resolution(Some(resolution));
        });
        stage.frame();
        let texture = stage.elements()[0].texture.unwrap();
        let descriptor = stage.scene.textures.get(texture).unwrap().descriptor();
        assert_eq!(descriptor.style, sampler);
        assert_eq!(descriptor.generate_mipmaps, has_mipmaps);
        assert_eq!(resolution > 1.0, height > 0 && descriptor.height > height);
        height = descriptor.height;
    }
}

#[test]
fn huge_and_odd_texts_are_harmless() {
    let mut stage = Stage::new();
    let text = TextStyle {
        fill: gradient(),
        ..style(3000.0)
    };
    let node = stage.add(Text::new("Huge", text).with_resolution(1.0));
    stage.frame();
    let element = stage.elements().remove(0);
    let source = stage.scene.textures.get(element.texture.unwrap()).unwrap();
    let (width, height) = (source.descriptor().width, source.descriptor().height);
    assert!(width <= 8192 && height <= 8192 && width * height < 4200 * 4200);
    let found = element.positions[2][0] - element.positions[0][0];
    let expected = stage.view::<Text>(node).layout().width;
    assert!((found / expected - 1.0).abs() < 0.08, "{found}, {expected}");
    // No letter is too large, but all of them together are.
    let lines = ["Huge"; 6].join("\n");
    stage.change(node, |text: &mut Text| {
        text.set_text(&lines);
        text.style_mut().font_size = 1200.0;
    });
    stage.frame();
    let element = stage.elements().remove(0);
    let source = stage.scene.textures.get(element.texture.unwrap()).unwrap();
    let (width, height) = (source.descriptor().width, source.descriptor().height);
    assert!(width.max(height) <= 8192 && width * height < 4200 * 4200);
    let found = element.positions[2][1] - element.positions[0][1];
    let expected = stage.view::<Text>(node).layout().height;
    assert!((found / expected - 1.0).abs() < 0.08, "{found}, {expected}");

    stage.change(node, |text: &mut Text| {
        text.set_text("Huge");
        text.set_style(style(3000.0));
    });
    stage.frame();
    let elements = stage.elements();
    let quads = elements
        .iter()
        .flat_map(|one| one.positions.as_chunks::<4>().0);
    let heights = quads.map(|corners| corners[2][1] - corners[0][1]);
    assert_eq!(heights.filter(|height| *height > 1000.0).count(), 4);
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

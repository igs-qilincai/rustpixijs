// Ported from PixiJS v8.24.0: src/scene/text/__tests__/Text.test.ts, and the cases of
// src/scene/text/__tests__/TextStyle.test.ts that need a text.
//
// The cases about a lost device are in `crates/rpixi-render/tests/gpu/text.rs`. PixiJS has a global default for mipmaps;
// here they are off unless a text asks for them.

use rpixi_core::interface::{NodeId, NodeKind, SamplerStyle, ScaleMode, WrapMode};
use rpixi_core::math::Point;
use rpixi_text::bitmap_text::BitmapText;
use rpixi_text::layout::layout_text;
use rpixi_text::style::{DropShadow, StrokeStyle, TagStyle, TextAlign, TextStyle};
use rpixi_text::text::Text;

use crate::common::{SANS, Stage, fonts, style};
use crate::{BLUE, RED, fill};

fn filled(color: [f32; 3]) -> TextStyle {
    TextStyle {
        fill: fill(color),
        ..style(26.0)
    }
}

fn foo() -> Text {
    Text::new("foo", style(26.0))
}

fn width(stage: &mut Stage, node: NodeId) -> f32 {
    stage.scene.width(node).unwrap()
}

/// Pixels of the texture for each unit of the text.
fn pixels_per_unit(stage: &Stage) -> f32 {
    let element = &stage.elements()[0];
    let source = stage.scene.textures.get(element.texture.unwrap()).unwrap();
    let pixels = (element.uvs[2][0] - element.uvs[0][0]) * source.descriptor().width as f32;
    pixels / (element.positions[2][0] - element.positions[0][0])
}

// Text > properties

#[test]
fn size_can_be_modified() {
    let mut stage = Stage::new();
    let node = stage.add(foo());
    stage.scene.set_width(node, 200.0).unwrap();
    stage.scene.set_height(node, 300.0).unwrap();
    let size = stage.scene.size(node).unwrap();
    assert!((size.x - 200.0).abs() < 0.01 && (size.y - 300.0).abs() < 0.01);
}

#[test]
fn width_follows_the_text() {
    let mut stage = Stage::new();
    let node = stage.add(Text::new("", style(26.0)));
    assert_eq!(width(&mut stage, node), 0.0);
    stage.change(node, |text: &mut Text| text.set_text("hello"));
    let expected = layout_text(&mut fonts(), "hello", &style(26.0)).unwrap();
    assert!(expected.width > 50.0);
    assert!((width(&mut stage, node) - expected.width).abs() < 0.01);
}

#[test]
fn resolution_is_kept() {
    assert_eq!(foo().with_resolution(3.0).resolution(), Some(3.0));
}

#[test]
fn resolution_is_that_of_the_renderer() {
    let mut stage = Stage::new();
    stage.resolution = 2.0;
    stage.add(foo());
    stage.frame();
    assert!((pixels_per_unit(&stage) - 2.0).abs() < 1e-3);
}

#[test]
fn resolution_can_be_another_one() {
    let mut stage = Stage::new();
    stage.resolution = 2.0;
    stage.add(foo().with_resolution(3.0));
    stage.frame();
    assert!((pixels_per_unit(&stage) - 3.0).abs() < 1e-3);
}

#[test]
fn resolution_changes_after_a_text_is_gone() {
    let mut stage = Stage::new();
    let node = stage.add(foo());
    stage.frame();
    stage.scene.destroy(node).unwrap();
    stage.resolution = 3.0;
    stage.frame();
    assert!(stage.elements().is_empty());
}

// Text > destroy

#[test]
fn children_are_destroyed_as_well() {
    for (keep_children, is_kept) in [(false, false), (true, true)] {
        let mut stage = Stage::new();
        let node = stage.add(foo());
        let child = stage.scene.create(NodeKind::Container);
        stage.scene.add_child(node, child).unwrap();
        if keep_children {
            stage.scene.destroy_keeping_children(node).unwrap();
        } else {
            stage.scene.destroy(node).unwrap();
        }
        assert!(!stage.scene.contains(node));
        assert_eq!(stage.scene.contains(child), is_kept);
    }
}

#[test]
fn what_a_destroyed_text_used_is_freed() {
    let mut stage = Stage::new();
    let mut text = foo();
    text.set_auto_generate_mipmaps(true);
    let node = stage.add(text);
    stage.frame();
    assert_eq!(stage.scene.textures.len(), 1);
    stage.scene.destroy(node).unwrap();
    stage.frame();
    stage.frame();
    assert_eq!(stage.scene.textures.len(), 0);
}

#[test]
fn what_a_destroyed_bitmap_text_drew_is_gone() {
    let mut stage = Stage::new();
    let node = stage.add(BitmapText::new("foo", style(26.0)));
    stage.frame();
    assert!(!stage.elements().is_empty());
    stage.scene.destroy(node).unwrap();
    stage.frame();
    assert!(stage.elements().is_empty());
}

/// Styles are values here. A text never sees the changes of another one, and the last one does not free anything that the
/// others need.
#[test]
fn styles_of_other_texts_do_not_matter() {
    let mut stage = Stage::new();
    let shared = filled(RED);
    let first = stage.add(Text::new("foo", shared.clone()));
    let second = stage.add(Text::new("bar", shared.clone()));
    let bitmap = stage.add(BitmapText::new("bar", shared.clone()));
    stage.frame();
    let before = stage.picture_of(100, 50, |node| node == second);

    stage.change(first, |text: &mut Text| text.style_mut().fill.color = BLUE);
    assert_eq!(stage.view::<Text>(second).style(), &shared);
    assert_eq!(stage.view::<BitmapText>(bitmap).style(), &shared);
    assert_eq!(stage.frame().counters.glyph_rasterizations, 0);
    stage.scene.destroy(first).unwrap();
    stage.scene.destroy(bitmap).unwrap();
    stage.frame();
    assert_eq!(stage.picture(100, 50), before);
    assert_eq!(shared.fill.color, RED);
}

// Text > text

#[test]
fn text_is_empty_by_default() {
    assert_eq!(Text::default().text(), "");
    let mut stage = Stage::new();
    stage.add(Text::default());
    stage.add(Text::new("", style(26.0)));
    stage.frame();
    assert!(stage.elements().is_empty());
}

/// PixiJS converts numbers.
#[test]
fn numbers_are_texts() {
    assert_eq!(Text::new(0, style(26.0)).text(), "0");
    let mut text = foo();
    text.set_text(2.5);
    assert_eq!(text.text(), "2.5");
}

#[test]
fn size_can_be_set_at_the_start() {
    let mut stage = Stage::new();
    let node = stage.add(Text::new("food is so tasty", style(26.0)));
    stage.scene.set_size(node, [100.0, 100.0]).unwrap();
    let size = stage.scene.size(node).unwrap();
    assert!((size.x - 100.0).abs() < 0.01 && (size.y - 100.0).abs() < 0.01);
}

// Text

#[test]
fn padding_does_not_change_the_bounds() {
    let mut stage = Stage::new();
    let [without, with] = [0.0, 10.0].map(|padding| {
        let style = TextStyle {
            padding,
            ..style(26.0)
        };
        let node = stage.add(Text::new("HI", style));
        stage.scene.size(node).unwrap()
    });
    assert_eq!(without, with);
}

// Text > containsPoint

#[test]
fn points_inside_are_found() {
    let mut stage = Stage::new();
    let node = stage.add(Text::new("hello", style(30.0)));
    let contains = |stage: &mut Stage, x, y| {
        let point = Point::new(x, y);
        stage.scene.view_contains(node, point).unwrap()
    };
    assert!(contains(&mut stage, 10.0, 10.0));
    assert!(!contains(&mut stage, -10.0, 10.0));
    stage.change(node, |text: &mut Text| {
        text.set_anchor(Point::new(0.5, 0.5))
    });
    assert!(contains(&mut stage, -10.0, 10.0));
}

// Text > textureStyle

#[test]
fn scale_mode_is_that_of_the_text() {
    let mut stage = Stage::new();
    let mut text = foo();
    let nearest = SamplerStyle::new(WrapMode::default(), ScaleMode::Nearest);
    text.set_texture_style(nearest);
    stage.add(text);
    stage.add(foo());
    stage.frame();
    let styles = stage.elements().into_iter().map(|element| {
        let source = stage.scene.textures.get(element.texture.unwrap());
        source.unwrap().descriptor().style
    });
    assert_eq!(
        styles.collect::<Vec<_>>(),
        [nearest, SamplerStyle::default()]
    );
}

// Text > autoGenerateMipmaps

#[test]
fn mipmaps_are_made_if_the_text_wants_them() {
    assert!(!foo().auto_generate_mipmaps());
    for has_mipmaps in [true, false] {
        let mut stage = Stage::new();
        let mut text = foo();
        text.set_auto_generate_mipmaps(has_mipmaps);
        assert_eq!(text.auto_generate_mipmaps(), has_mipmaps);
        stage.add(text);
        stage.frame();
        let texture = stage.elements()[0].texture.unwrap();
        let source = stage.scene.textures.get(texture).unwrap();
        assert_eq!(source.descriptor().generate_mipmaps, has_mipmaps);
        assert_eq!(source.descriptor().mip_level_count > 1, has_mipmaps);
    }
}

// Text > word wrap width should not inflate text.width

#[test]
fn wrap_width_is_not_the_width() {
    fn widths<T: rpixi_core::interface::View>(make: impl Fn(&str, TextStyle) -> T) {
        let mut stage = Stage::new();
        for text in ["text center", "hello", "hello world"] {
            let mut of = |align| {
                let style = TextStyle {
                    word_wrap: true,
                    word_wrap_width: 800.0,
                    align,
                    ..style(36.0)
                };
                let node = stage.add(make(text, style));
                width(&mut stage, node)
            };
            let [left, center, right] =
                [TextAlign::Left, TextAlign::Center, TextAlign::Right].map(&mut of);
            assert!(left > 50.0 && left < 800.0);
            assert!((center - left).abs() < 0.5 && (right - left).abs() < 0.5);
        }
    }
    widths(|text, style| Text::new(text, style));
    widths(|text, style| BitmapText::new(text, style));
}

// Text > word wrap should not break text that fits

#[test]
fn text_as_wide_as_the_wrap_width_has_one_line() {
    let content = "p jdk f svzmrq";
    let metrics = layout_text(&mut fonts(), content, &style(8.0)).unwrap();
    let mut stage = Stage::new();
    let style = TextStyle {
        word_wrap: true,
        word_wrap_width: metrics.width.ceil() + 1.0,
        ..style(8.0)
    };
    let node = stage.add(Text::new(content, style));
    let height = stage.scene.height(node).unwrap();
    assert!((height - metrics.height).abs() < 0.5);
}

// TextStyle > stroke proxy and clone, fill proxy and clone

#[test]
fn stroke_and_fill_are_kept_when_a_style_is_assigned() {
    let style = TextStyle {
        stroke: Some(StrokeStyle {
            width: 5.0,
            fill: fill(BLUE),
            ..StrokeStyle::default()
        }),
        ..filled(RED)
    };
    let assigned = {
        let mut text = Text::new("test", TextStyle::default());
        text.set_style(style.clone());
        text
    };
    for text in [Text::new("test", style.clone()), assigned] {
        let stroke = text.style().stroke.clone().unwrap();
        assert_eq!((stroke.width, stroke.fill.color), (5.0, BLUE));
        assert_eq!(text.style().fill.color, RED);
        let mut stage = Stage::new();
        stage.add(text);
        stage.frame();
        let colors: Vec<_> = stage.elements()[0].colors.to_vec();
        let count = |[red, green, blue]: [f32; 3]| {
            let expected = [red, green, blue, 1.0];
            colors.iter().filter(|color| **color == expected).count()
        };
        // Four letters of four corners each.
        assert_eq!((count(RED), count(BLUE)), (16, 16));
    }
}

// src/scene/text/canvas/__tests__/CanvasTextGenerator.test.ts

#[test]
fn strokes_cast_colored_shadows_only() {
    let tag = TagStyle {
        font_weight: Some(700),
        ..TagStyle::default()
    };
    for (text, resolution) in [("YEAH,", 0.25), ("<b>YEAH</b>,", 0.25), ("YEAH,", 2.0)] {
        for alpha in [1.0, 0.99] {
            let style = TextStyle {
                font_family: vec![SANS.to_owned()],
                stroke: Some(StrokeStyle {
                    width: 10.0,
                    fill: fill([1.0, 1.0, 0.0]),
                    ..StrokeStyle::default()
                }),
                drop_shadow: Some(DropShadow {
                    color: RED,
                    alpha: 1.0,
                    blur: 0.0,
                    distance: 13.0,
                    angle: std::f32::consts::FRAC_PI_4,
                }),
                tag_styles: Some([("b".to_owned(), tag.clone())].into()),
                ..style(100.0)
            };
            let mut stage = Stage::new();
            stage.resolution = resolution;
            let node = stage.add(Text::new(text, style));
            // Less than 1, and the whole text becomes a picture.
            stage.scene.set_alpha(node, alpha).unwrap();
            stage.frame();
            let (mut black, mut red) = (0, 0);
            let size = [420.0, 160.0].map(|length| (length * resolution) as usize);
            for pixel in stage.picture(size[0], size[1]).pixels {
                let [r, g, b, a] = pixel;
                let [r, g, b] = [r, g, b].map(|channel| channel / a);
                if a > 0.5 {
                    black += u32::from(r < 0.25 && g < 0.25 && b < 0.25);
                    red += u32::from(r > 0.75 && g < 0.25 && b < 0.25);
                }
            }
            assert!(
                black == 0 && red > 0,
                "{text} at {resolution}: {black}, {red}"
            );
        }
    }
}

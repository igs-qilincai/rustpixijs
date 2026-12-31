// Ported from PixiJS v8.24.0 src/scene/graphics/__tests__/Graphics.test.ts and the tests of toFillStyle and
// toStrokeStyle in src/scene/graphics/shared/utils/__tests__ (MIT, see THIRD_PARTY_NOTICES.md).

use std::f32::consts::{FRAC_PI_4, PI};
use std::rc::Rc;

use super::{contains, new_texture, number};
use crate::bounds::Bounds;
use crate::color::{Color, RgbColor};
use crate::graphics::{FillInput, GradientTextures, GraphicsContext, GraphicsPath, StrokeInput};
use crate::interface::{
    FillStyle, Gradient, GradientKind, GradientOptions, Paint, Pattern, Repetition, StrokeStyle,
    Texture, TextureLibrary, TextureSpace,
};
use crate::math::{Matrix, Point};

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn gradient(space: TextureSpace) -> Rc<Gradient> {
    let kind = GradientKind::Linear {
        start: Point::ZERO,
        end: Point::new(200.0, 0.0),
    };
    let options = GradientOptions {
        space,
        ..GradientOptions::default()
    };
    Rc::new(Gradient::new(kind, Vec::new(), options))
}

fn pattern() -> Rc<Pattern> {
    Rc::new(Pattern {
        texture: new_texture(&mut TextureLibrary::default(), 1, 1),
        repetition: Repetition::Repeat,
        transform: Matrix::IDENTITY,
    })
}

fn default_stroke() -> StrokeStyle {
    StrokeStyle {
        width: 5.0,
        ..StrokeStyle::default()
    }
}

/// Converts and checks that everything besides the fill is that of the default.
fn stroke(input: impl Into<StrokeInput>) -> FillStyle {
    let default = default_stroke();
    let style = input.into().into_style(&default).unwrap();
    let expected = StrokeStyle {
        fill: style.fill.clone(),
        ..default
    };
    assert_eq!(format!("{style:?}"), format!("{expected:?}"));
    style.fill
}

fn fill(input: impl Into<FillInput>) -> FillStyle {
    let default = FillStyle {
        color: [0.0; 3],
        ..FillStyle::default()
    };
    input.into().into_style(&default).unwrap()
}

fn assert_solid(style: &FillStyle, color: u32, alpha: f32) {
    assert_eq!(number(style.color), color);
    assert_eq!(style.alpha, alpha);
    assert!(matches!(style.paint, Paint::Solid));
}

fn assert_gradient(style: &FillStyle, gradient: &Rc<Gradient>, alpha: f32) {
    assert_eq!(style.color, [1.0; 3]);
    assert_eq!(style.alpha, alpha);
    assert!(matches!(&style.paint, Paint::Gradient(used) if Rc::ptr_eq(used, gradient)));
}

fn assert_pattern(style: &FillStyle, pattern: &Rc<Pattern>, alpha: f32) {
    assert_eq!(style.color, [1.0; 3]);
    assert_eq!(style.alpha, alpha);
    assert!(matches!(&style.paint, Paint::Pattern(used) if Rc::ptr_eq(used, pattern)));
}

#[test]
fn new_contexts_have_default_styles() {
    let context = GraphicsContext::new();
    assert_solid(&context.fill_style(), 0xffffff, 1.0);
    assert_solid(&context.stroke_style().fill, 0xffffff, 1.0);
    assert_eq!(context.stroke_style().width, 1.0);
}

#[test]
fn the_alpha_of_a_color_string_is_used() {
    assert_eq!(fill("#ff000080").alpha, 128.0 / 255.0);
}

#[test]
fn the_alpha_of_a_color_string_is_multiplied() {
    let style = fill(FillStyle::new("#ff000080", 0.5));
    assert_eq!(style.alpha, 128.0 / 255.0 * 0.5);
}

fn textured_style() -> (FillStyle, Texture) {
    let texture = new_texture(&mut TextureLibrary::default(), 1, 1);
    let style = FillStyle {
        color: [1.0, 0.0, 0.0],
        alpha: 0.5,
        paint: Paint::Texture {
            texture: texture.clone(),
            matrix: Some(Matrix::IDENTITY),
            space: TextureSpace::Local,
        },
    };
    (style, texture)
}

fn assert_textured(style: &FillStyle, expected: &Texture) {
    assert_eq!(number(style.color), 0xff0000);
    assert_eq!(style.alpha, 0.5);
    match &style.paint {
        Paint::Texture {
            texture,
            matrix: Some(Matrix::IDENTITY),
            space: TextureSpace::Local,
        } => assert!(texture.same_as(expected)),
        other => panic!("unexpected {other:?}"),
    }
}

#[test]
fn stroke_styles_with_texture_are_kept_until_they_are_replaced() {
    let context = GraphicsContext::new();
    let (fill, texture) = textured_style();
    context.set_stroke_style(StrokeStyle {
        fill,
        alignment: 1.0,
        ..StrokeStyle::default()
    });
    assert_textured(&context.stroke_style().fill, &texture);
    assert_eq!(context.stroke_style().alignment, 1.0);

    context.set_stroke_style(StrokeStyle::default());
    assert_solid(&context.stroke_style().fill, 0xffffff, 1.0);
    assert_eq!(context.stroke_style().alignment, 0.5);
}

#[test]
fn fill_styles_with_texture_are_kept_until_they_are_replaced() {
    let context = GraphicsContext::new();
    let (fill, texture) = textured_style();
    context.set_fill_style(fill);
    assert_textured(&context.fill_style(), &texture);

    context.set_fill_style(FillStyle::default());
    assert_solid(&context.fill_style(), 0xffffff, 1.0);
}

#[test]
fn all_methods_can_be_chained() {
    let texture = new_texture(&mut TextureLibrary::default(), 1, 1);
    let context = GraphicsContext::new();
    context
        .texture(&texture, "red", 0.0, 0.0, None, None)
        .begin_path()
        .cut()
        .arc(100.0, 100.0, 50.0, 0.0, PI, false)
        .arc_to(100.0, 100.0, 200.0, 200.0, 50.0)
        .arc_to_svg(50.0, 50.0, 0.0, true, false, 100.0, 100.0)
        .bezier_curve_to(100.0, 100.0, 200.0, 200.0, 300.0, 300.0, None)
        .close_path()
        .ellipse(100.0, 100.0, 50.0, 75.0)
        .circle(100.0, 100.0, 50.0)
        .path(&GraphicsPath::new())
        .set_stroke_style(StrokeStyle::new(1.0, &texture))
        .set_fill_style(&texture)
        .line_to(200.0, 200.0)
        .move_to(100.0, 100.0)
        .quadratic_curve_to(100.0, 100.0, 200.0, 200.0, None)
        .rect(100.0, 100.0, 200.0, 150.0)
        .round_rect(100.0, 100.0, 200.0, 150.0, 20.0)
        .poly([100.0, 100.0, 200.0, 200.0, 300.0, 300.0], true)
        .star(100.0, 100.0, 5, 70.0, 35.0, FRAC_PI_4)
        .svg("<svg></svg>")
        .unwrap()
        .restore()
        .save()
        .reset_transform()
        .rotate(FRAC_PI_4)
        .scale(1.5, 1.5)
        .set_transform(Matrix::IDENTITY)
        .transform(&Matrix::IDENTITY)
        .translate(100.0, 100.0)
        .clear();
    assert!(context.is_empty());
}

#[test]
fn clear_removes_everything() {
    let context = GraphicsContext::new();
    context.translate(50.0, 0.0);
    for start in [0.0, 1000.0, 2000.0] {
        context.rect(start, start, 1000.0, 1000.0);
    }
    context.fill(0).rect(0.0, 0.0, 1000.0, 1000.0).clear();
    assert!(context.instructions().is_empty());
    assert_eq!(context.bounds(), Bounds::new(0.0, 0.0, 0.0, 0.0));
    assert_eq!(context.current_transform(), Matrix::IDENTITY);
    context.rect(0.0, 0.0, 10.0, 10.0).fill(0);
    assert_eq!(context.bounds(), Bounds::new(0.0, 0.0, 10.0, 10.0));
    assert!(!contains(&context, 500.0, 500.0));
}

#[test]
fn strokes_can_be_a_color() {
    let mut color = Color::new(0xff0000).unwrap();
    color.set_alpha(0.5);
    assert_solid(&stroke(&color), 0xff0000, 0.5);
}

#[test]
fn strokes_can_be_a_color_object() {
    let color = RgbColor {
        r: 255.0,
        g: 0.0,
        b: 0.0,
    };
    assert_solid(&stroke(color), 0xff0000, 1.0);
}

#[test]
fn strokes_can_be_a_pattern() {
    let pattern = pattern();
    assert_pattern(&stroke(&pattern), &pattern, 1.0);
}

#[test]
fn strokes_can_be_a_global_gradient() {
    let gradient = gradient(TextureSpace::Global);
    assert_gradient(&stroke(&gradient), &gradient, 1.0);
}

#[test]
fn strokes_can_be_a_local_gradient() {
    let gradient = gradient(TextureSpace::Local);
    assert_gradient(&stroke(&gradient), &gradient, 1.0);
}

fn styled(fill: impl Into<FillInput>, alpha: f32) -> FillStyle {
    let style = StrokeStyle {
        fill: FillStyle::new(fill, alpha),
        ..default_stroke()
    };
    stroke(style)
}

#[test]
fn strokes_can_be_a_style() {
    assert_solid(&styled(0xff0000, 0.5), 0xff0000, 0.5);
    let style = StrokeInput::from(StrokeStyle::new(4.0, 0xff0000));
    assert_eq!(style.into_style(&default_stroke()).unwrap().width, 4.0);
}

#[test]
fn strokes_can_be_a_style_with_a_color() {
    let mut color = Color::new(0xff0000).unwrap();
    color.set_alpha(0.5);
    assert_solid(&styled(color, 0.5), 0xff0000, 0.25);
}

#[test]
fn strokes_can_be_a_style_with_a_pattern() {
    let pattern = pattern();
    assert_pattern(&styled(&pattern, 0.5), &pattern, 0.5);
}

#[test]
fn strokes_can_be_a_style_with_a_gradient() {
    let gradient = gradient(TextureSpace::Global);
    assert_gradient(&styled(&gradient, 0.5), &gradient, 0.5);
}

#[test]
fn a_gradient_is_only_drawn_once() {
    let mut library = TextureLibrary::default();
    let mut textures = GradientTextures::new();
    let gradient = gradient(TextureSpace::Local);
    fill(&gradient);
    let texture = textures.texture(&gradient, &mut library).unwrap();
    fill(&gradient);
    let again = textures.texture(&gradient, &mut library).unwrap();
    assert_eq!(texture, again);
    assert_eq!(library.len(), 1);
}

#[test]
fn fills_can_be_a_color() {
    assert_solid(&fill(0xff0000), 0xff0000, 1.0);
    assert_solid(&fill(Color::new(0x00ff00).unwrap()), 0x00ff00, 1.0);
    let color = RgbColor {
        r: 0.0,
        g: 0.0,
        b: 255.0,
    };
    assert_solid(&fill(color), 0x0000ff, 1.0);
}

#[test]
fn fills_can_be_a_texture() {
    let texture = new_texture(&mut TextureLibrary::default(), 1, 1);
    let style = fill(&texture);
    assert!(matches!(&style.paint, Paint::Texture { texture: used, .. } if used.same_as(&texture)));
}

#[test]
fn fills_can_be_a_pattern() {
    let pattern = pattern();
    assert_pattern(&fill(&pattern), &pattern, 1.0);
}

#[test]
fn fills_can_be_a_gradient() {
    let gradient = gradient(TextureSpace::Local);
    assert_gradient(&fill(&gradient), &gradient, 1.0);
}

#[test]
fn fills_can_be_a_style() {
    assert_solid(&fill(FillStyle::new(0xff0000, 0.5)), 0xff0000, 0.5);
}

#[test]
fn fills_can_be_a_style_with_a_pattern() {
    let pattern = pattern();
    assert_pattern(&fill(FillStyle::new(&pattern, 0.5)), &pattern, 0.5);
}

#[test]
fn fills_can_be_a_style_with_a_gradient() {
    let gradient = gradient(TextureSpace::Local);
    assert_gradient(&fill(FillStyle::new(&gradient, 0.5)), &gradient, 0.5);
}

// From here on not from PixiJS.

#[test]
fn invalid_colors_are_an_error_or_replaced_by_the_default() {
    let input = FillInput::from("no color");
    assert!(input.into_style(&FillStyle::default()).is_err());
    let context = GraphicsContext::new();
    context.rect(0.0, 0.0, 1.0, 1.0).fill("no color");
    assert_solid(&context.fill_style(), 0xffffff, 1.0);
}

#[test]
fn saved_styles_are_restored() {
    let context = GraphicsContext::new();
    context.set_fill_style("red").translate(5.0, 5.0).save();
    context.set_fill_style("blue").scale(2.0, 2.0).restore();
    assert_solid(&context.fill_style(), 0xff0000, 1.0);
    let expected = Matrix::new(1.0, 0.0, 0.0, 1.0, 5.0, 5.0);
    assert_eq!(context.current_transform(), expected);
}

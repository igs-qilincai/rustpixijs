// Ported from PixiJS v8.24.0 src/scene/graphics/__tests__/Graphics.test.ts and the tests of toFillStyle and
// toStrokeStyle in src/scene/graphics/shared/utils/__tests__ (MIT, see THIRD_PARTY_NOTICES.md).

use std::f32::consts::{FRAC_PI_4, PI};
use std::rc::Rc;

use super::{contains, new_texture, number};
use crate::bounds::Bounds;
use crate::color::{Color, RgbColor};
use crate::graphics::{
    FillInput, GradientTextures, GraphicsContext, GraphicsInstruction, GraphicsPath, StrokeInput,
    default_fill_style, default_stroke_style, gradient_matrix, set_default_fill_style,
    set_default_stroke_style,
};
use crate::interface::{
    FillStyle, Gradient, GradientKind, GradientOptions, Paint, Pattern, StrokeStyle, Texture,
    TextureLibrary, TextureSpace,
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
    let texture = new_texture(&mut TextureLibrary::default(), 1, 1);
    Rc::new(Pattern::new(texture))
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

/// As upstream
#[test]
fn colors_of_a_style_do_not_change_its_gradient() {
    let gradient = gradient(TextureSpace::Local);
    let context = GraphicsContext::new();
    context.rect(0.0, 0.0, 10.0, 10.0).fill(FillStyle {
        color: [1.0, 0.0, 0.0],
        paint: Paint::Gradient(Rc::clone(&gradient)),
        ..FillStyle::default()
    });
    assert_eq!(context.fill_style().color, [1.0; 3]);
    assert_gradient(&context.fill_style(), &gradient, 1.0);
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

#[test]
fn opaque_colors_keep_the_alpha_of_the_default() {
    let default = FillStyle {
        alpha: 0.5,
        ..FillStyle::default()
    };
    let alpha = |color: &str| FillInput::from(color).into_style(&default).unwrap().alpha;
    assert_eq!(alpha("red"), 0.5);
    assert_eq!(alpha("rgba(255, 0, 0, 0.2)"), 0.2);
}

/// Upstream copies everything from the default besides the texture.
#[test]
fn textures_lie_where_the_paint_of_the_default_was() {
    let texture = new_texture(&mut TextureLibrary::default(), 1, 1);
    let matrix = Matrix::new(2.0, 0.0, 0.0, 3.0, 4.0, 5.0);
    let pattern = Pattern {
        transform: matrix,
        ..(*pattern()).clone()
    };
    let gradient = gradient(TextureSpace::Global);
    let textured = Paint::Texture {
        texture: new_texture(&mut TextureLibrary::default(), 1, 1),
        matrix: Some(matrix),
        space: TextureSpace::Global,
    };
    let gradient_matrix = gradient_matrix(&gradient);
    assert_ne!(gradient_matrix, Matrix::IDENTITY);
    for (paint, expected_matrix, expected_space) in [
        (Paint::Solid, None, TextureSpace::Local),
        (textured, Some(matrix), TextureSpace::Global),
        (
            Paint::Pattern(pattern.into()),
            Some(matrix),
            TextureSpace::Global,
        ),
        (
            Paint::Gradient(gradient),
            Some(gradient_matrix),
            TextureSpace::Global,
        ),
    ] {
        let default = FillStyle {
            color: [1.0, 0.0, 0.0],
            alpha: 0.5,
            paint,
        };
        let style = FillInput::from(&texture).into_style(&default).unwrap();
        assert_eq!((number(style.color), style.alpha), (0xff0000, 0.5));
        let Paint::Texture {
            texture: used,
            matrix,
            space,
        } = style.paint
        else {
            panic!("unexpected {:?}", style.paint);
        };
        assert!(used.same_as(&texture));
        assert_eq!((matrix, space), (expected_matrix, expected_space));
    }
}

#[test]
fn the_default_styles_can_be_changed() {
    let old = GraphicsContext::new();
    set_default_fill_style(FillStyle::new("blue", 0.5));
    set_default_stroke_style(StrokeStyle {
        alignment: 1.0,
        fill: FillStyle::new("lime", 0.5),
        ..StrokeStyle::new(7.0, "white")
    });

    let context = GraphicsContext::new();
    assert_solid(&context.fill_style(), 0x0000ff, 0.5);
    assert_solid(&old.fill_style(), 0xffffff, 1.0);
    assert_eq!(context.stroke_style().width, 7.0);
    context.rect(0.0, 0.0, 1.0, 1.0).fill("red").stroke("red");
    assert_solid(&context.fill_style(), 0xff0000, 0.5);
    let stroke = context.stroke_style();
    assert_eq!([stroke.width, stroke.alignment], [7.0, 1.0]);
    assert_solid(&stroke.fill, 0xff0000, 0.5);
    context
        .set_fill_style("no color")
        .set_stroke_style("no color");
    assert_solid(&context.fill_style(), 0x0000ff, 0.5);
    assert_solid(&context.stroke_style().fill, 0x00ff00, 0.5);

    // What is given replaces the default.
    assert_solid(&FillStyle::new("red", 1.0), 0xff0000, 1.0);
    assert_solid(&FillStyle::new("rgba(255, 0, 0, 0.5)", 0.5), 0xff0000, 0.25);
    let stroke = StrokeStyle::new(2.0, "red");
    assert_eq!([stroke.width, stroke.alignment], [2.0, 1.0]);
    assert_solid(&stroke.fill, 0xff0000, 0.5);
    context.clear();
    context
        .svg(r#"<svg><rect width="1" height="1" stroke="red" fill="none"/></svg>"#)
        .unwrap();
    assert_eq!(context.stroke_style().width, 7.0);
    assert_solid(&context.stroke_style().fill, 0xff0000, 0.5);

    // A color in a style keeps the pattern of the default, but a color alone replaces it.
    let pattern = pattern();
    let default = FillStyle {
        paint: Paint::Pattern(pattern.clone()),
        ..FillStyle::default()
    };
    set_default_fill_style(default.clone());
    set_default_stroke_style(StrokeStyle {
        fill: default,
        ..StrokeStyle::default()
    });
    for style in [
        FillStyle::new("red", 1.0),
        StrokeStyle::new(1.0, "red").fill,
    ] {
        assert_eq!(number(style.color), 0xff0000);
        assert!(matches!(&style.paint, Paint::Pattern(used) if Rc::ptr_eq(used, &pattern)));
    }
    let context = GraphicsContext::new();
    context.rect(0.0, 0.0, 1.0, 1.0).fill("red");
    assert_solid(&context.fill_style(), 0xff0000, 1.0);

    set_default_fill_style(FillStyle::default());
    set_default_stroke_style(StrokeStyle::default());
    assert_solid(&default_fill_style(), 0xffffff, 1.0);
    assert_eq!(default_stroke_style().width, 1.0);
}

/// The number of instructions in the hole of every fill and stroke
fn holes(context: &GraphicsContext) -> Vec<usize> {
    let instructions = context.instructions();
    let holes = instructions.iter().map(|instruction| match instruction {
        GraphicsInstruction::Fill { hole, .. } | GraphicsInstruction::Stroke { hole, .. } => {
            hole.as_ref().map_or(0, |hole| hole.instructions().len())
        }
        GraphicsInstruction::Texture(_) => 0,
    });
    holes.collect()
}

#[test]
fn a_hole_belongs_to_the_last_fill_or_stroke_without_one() {
    let context = GraphicsContext::new();
    context.rect(0.0, 0.0, 30.0, 30.0).fill("red");
    context.rect(0.0, 0.0, 30.0, 30.0).stroke("red");
    context.rect(1.0, 1.0, 2.0, 2.0).cut();
    assert_eq!(holes(&context), [0, 2]);
    // A move, the shape, and in the stroke also the path of the second hole
    context.rect(5.0, 5.0, 2.0, 2.0).cut();
    assert_eq!(holes(&context), [2, 3]);
}

#[test]
fn a_stroke_after_a_hole_does_not_use_the_path_of_the_fill() {
    let stroked = |has_hole| {
        let context = GraphicsContext::new();
        context.rect(0.0, 0.0, 30.0, 30.0).fill("red");
        if has_hole {
            context.rect(1.0, 1.0, 2.0, 2.0).cut();
        }
        context.stroke("blue");
        let instructions = context.instructions();
        let GraphicsInstruction::Stroke { path, .. } = &instructions[1] else {
            panic!("there is no stroke");
        };
        path.shapes().shapes().len()
    };
    assert_eq!([stroked(false), stroked(true)], [1, 0]);
}

// Ported from PixiJS v8.24.0 src/scene/graphics/__tests__/Graphics.Drawing.test.ts (MIT, see THIRD_PARTY_NOTICES.md).

use std::f32::consts::PI;

use super::{line_points, number, path};
use crate::bounds::Bounds;
use crate::graphics::{Graphics, GraphicsContext, GraphicsInstruction, PathInstruction};
use crate::interface::{FillStyle, LineCap, LineJoin, Paint, StrokeStyle, TextureLibrary};
use crate::math::Point;
use crate::scene::Scene;

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

#[test]
fn an_arc_is_recorded() {
    let context = GraphicsContext::new();
    context.begin_path().arc(100.0, 30.0, 20.0, 0.0, PI, false);
    context.fill_with_current().close_path();
    let instructions = context.instructions();
    assert_eq!(instructions.len(), 1);
    assert!(matches!(
        path(&instructions[0]).instructions(),
        [PathInstruction::Arc {
            center: Point { x: 100.0, y: 30.0 },
            radius: 20.0,
            start_angle: 0.0,
            end_angle: PI,
            counterclockwise: false,
        }]
    ));
}

#[test]
fn an_arc_can_follow_other_shapes() {
    let context = GraphicsContext::new();
    context.set_stroke_style(StrokeStyle::new(4.0, 0xffd900));
    context
        .begin_path()
        .move_to(50.0, 50.0)
        .line_to(250.0, 50.0);
    context.line_to(100.0, 100.0).line_to(50.0, 50.0);
    context.fill(0xff3300).close_path();
    context.set_stroke_style(StrokeStyle::new(2.0, 0xff00ff));
    context
        .begin_path()
        .round_rect(150.0, 450.0, 300.0, 100.0, 15.0);
    context.fill(FillStyle::new(0xff00bb, 0.25)).close_path();
    context.set_stroke_style(StrokeStyle::new(4.0, 0x00ff00));
    context.begin_path().arc(300.0, 100.0, 20.0, 0.0, PI, false);
    context.fill_with_current().close_path();
    assert_eq!(context.instructions().len(), 3);
}

#[test]
fn two_triangles_are_filled() {
    let context = GraphicsContext::new();
    context.move_to(50.0, 50.0).line_to(250.0, 50.0);
    context
        .line_to(100.0, 100.0)
        .line_to(50.0, 50.0)
        .fill(0xffffff);
    context.move_to(250.0, 50.0).line_to(450.0, 50.0);
    context
        .line_to(300.0, 100.0)
        .line_to(250.0, 50.0)
        .fill(0xffffff);
    assert_eq!(context.instructions().len(), 2);
    let first = [50.0, 50.0, 250.0, 50.0, 100.0, 100.0, 50.0, 50.0];
    let second = [250.0, 50.0, 450.0, 50.0, 300.0, 100.0, 250.0, 50.0];
    assert_eq!(line_points(&context, 0), first);
    assert_eq!(line_points(&context, 1), second);
}

#[test]
fn a_stroke_divides_a_line() {
    let context = GraphicsContext::new();
    context.move_to(50.0, 50.0).line_to(250.0, 50.0);
    context.stroke(StrokeStyle::new(1.0, 0xffffff));
    context.line_to(100.0, 100.0).line_to(50.0, 50.0);
    context.stroke(StrokeStyle::new(2.0, 0xffffff));
    assert_eq!(context.instructions().len(), 2);
    assert_eq!(line_points(&context, 0), [50.0, 50.0, 250.0, 50.0]);
    let second = [250.0, 50.0, 100.0, 100.0, 50.0, 50.0];
    assert_eq!(line_points(&context, 1), second);
}

#[test]
fn a_polygon_is_recorded() {
    let context = GraphicsContext::new();
    let points = [0.0, 0.0, 10.0, 10.0, 20.0, 20.0];
    context.poly(points, true).fill_with_current();
    let instructions = context.instructions();
    assert_eq!(instructions.len(), 1);
    match &path(&instructions[0]).instructions()[0] {
        PathInstruction::Poly { polygon, .. } => assert_eq!(polygon.points, points),
        other => panic!("unexpected {other:?}"),
    }
}

#[test]
fn rectangles_and_polygons_have_the_same_bounds_for_any_alignment() {
    for alignment in [0.0, 0.2, 0.5, 1.0] {
        let style = StrokeStyle {
            alignment,
            ..StrokeStyle::new(10.0, 0xff0000)
        };
        let poly = GraphicsContext::new();
        poly.set_stroke_style(&style).begin_path();
        poly.poly([0.0, 0.0, 100.0, 0.0, 100.0, 100.0, 0.0, 100.0], true);
        let rect = GraphicsContext::new();
        rect.set_stroke_style(&style).begin_path();
        rect.rect(0.0, 0.0, 100.0, 100.0);
        poly.fill_with_current().close_path();
        rect.fill(0x0000ff).close_path();
        assert_eq!(poly.bounds(), rect.bounds(), "{alignment}");
    }
}

fn local_bounds(graphics: Graphics) -> Bounds {
    let mut scene = Scene::new();
    let node = scene.create_view(graphics);
    scene.local_bounds(node).unwrap()
}

#[test]
fn an_ellipse_is_measured() {
    let graphics = Graphics::new();
    graphics.ellipse(0.0, 0.0, 100.0, 50.0).fill(0xff0000);
    assert_eq!(local_bounds(graphics).width(), 200.0);
}

#[test]
fn local_bounds_are_updated_between_shapes() {
    let graphics = Graphics::new();
    let context = graphics.context().clone();
    let mut scene = Scene::new();
    let node = scene.create_view(graphics);
    context.rect(0.0, 0.0, 50.0, 50.0).fill(0xff0000);
    let bounds = scene.local_bounds(node).unwrap();
    assert_eq!([bounds.width(), bounds.height()], [50.0; 2]);
    context.rect(0.0, 0.0, 100.0, 100.0).fill(0xff0000);
    let bounds = scene.local_bounds(node).unwrap();
    assert_eq!([bounds.width(), bounds.height()], [100.0; 2]);
}

#[test]
fn a_stroke_style_can_be_changed() {
    let context = GraphicsContext::new();
    let mut style = context.stroke_style();
    style.width = 1.0;
    style.fill.color = [1.0, 0.0, 0.0];
    style.fill.alpha = 0.5;
    style.alignment = 1.0;
    context.set_stroke_style(style);
    let style = context.stroke_style();
    assert_eq!(style.width, 1.0);
    assert_eq!(number(style.fill.color), 0xff0000);
    assert_eq!(style.fill.alpha, 0.5);
    assert_eq!(style.alignment, 1.0);
}

#[test]
fn strokes_with_a_texture_are_white() {
    let mut library = TextureLibrary::default();
    let texture = super::new_texture(&mut library, 1, 1);
    let context = GraphicsContext::new();
    context.set_stroke_style(StrokeStyle::new(1.0, 0));
    assert_eq!(number(context.stroke_style().fill.color), 0);
    context.set_stroke_style(StrokeStyle::new(1.0, texture));
    assert_eq!(number(context.stroke_style().fill.color), 0xffffff);
}

fn assert_same(style: &StrokeStyle, other: &StrokeStyle) {
    assert_eq!(format!("{style:?}"), format!("{other:?}"));
}

#[test]
fn all_parts_of_a_stroke_style_are_kept() {
    let context = GraphicsContext::new();
    let style = StrokeStyle {
        fill: FillStyle::new(0xff0000, 0.25),
        width: 123.0,
        alignment: 2.0,
        cap: LineCap::Round,
        join: LineJoin::Round,
        miter_limit: 20.0,
        pixel_line: false,
    };
    context.set_stroke_style(&style);
    let kept = context.stroke_style();
    assert_same(&kept, &style);
    assert_eq!(number(kept.fill.color), 0xff0000);
    assert_eq!(kept.fill.alpha, 0.25);
    assert!(matches!(kept.fill.paint, Paint::Solid));

    context.set_stroke_style(StrokeStyle::default());
    assert_same(&context.stroke_style(), &StrokeStyle::default());
}

#[test]
fn strokes_accept_color_names() {
    let context = GraphicsContext::new();
    context.set_stroke_style(StrokeStyle::new(1.0, "red"));
    let style = context.stroke_style().fill;
    assert_eq!(number(style.color), 0xff0000);
    assert_eq!(style.alpha, 1.0);
}

#[test]
fn the_alpha_of_a_color_is_multiplied() {
    let context = GraphicsContext::new();
    context.set_stroke_style(StrokeStyle {
        fill: FillStyle::new("#ff000080", 0.5),
        ..StrokeStyle::default()
    });
    let style = context.stroke_style().fill;
    assert_eq!(number(style.color), 0xff0000);
    assert_eq!(style.alpha, 128.0 / 255.0 * 0.5);
}

#[test]
fn an_alpha_of_1_keeps_the_alpha_of_a_color() {
    let context = GraphicsContext::new();
    context.set_stroke_style(StrokeStyle {
        fill: FillStyle::new("#ff000080", 1.0),
        ..StrokeStyle::default()
    });
    let style = context.stroke_style().fill;
    assert_eq!(number(style.color), 0xff0000);
    assert_eq!(style.alpha, 128.0 / 255.0);
}

#[test]
fn a_line_with_square_caps_has_the_right_size() {
    let graphics = Graphics::new();
    graphics.move_to(0.0, 0.0).line_to(0.0, 10.0);
    graphics.stroke(StrokeStyle {
        cap: LineCap::Square,
        ..StrokeStyle::default()
    });
    let bounds = local_bounds(graphics);
    assert_eq!([bounds.width(), bounds.height()], [1.0, 11.0]);
}

#[test]
fn a_line_that_is_not_drawn_yet_does_not_change_bounds() {
    let context = GraphicsContext::new();
    context.begin_path().circle(50.0, 50.0, 50.0).fill(0xff0000);
    context.close_path();
    let size = || [context.bounds().width(), context.bounds().height()];
    assert_eq!(size(), [100.0; 2]);
    context.set_stroke_style(StrokeStyle::new(20.0, 0));
    context.move_to(25.0, 50.0).line_to(75.0, 50.0);
    assert_eq!(size(), [100.0; 2]);
}

#[test]
fn lines_are_recorded() {
    let context = GraphicsContext::new();
    context
        .move_to(0.0, 0.0)
        .line_to(0.0, 0.0)
        .line_to(10.0, 0.0);
    context.stroke_with_current();
    let instructions = context.instructions();
    assert_eq!(instructions.len(), 1);
    assert!(matches!(
        instructions[0],
        GraphicsInstruction::Stroke { .. }
    ));
    assert!(matches!(
        path(&instructions[0]).instructions(),
        [
            PathInstruction::MoveTo(_),
            PathInstruction::LineTo(_),
            PathInstruction::LineTo(_)
        ]
    ));
    assert_eq!(line_points(&context, 0), [0.0, 0.0, 0.0, 0.0, 10.0, 0.0]);
}

/// Contexts use the memory of old paths again.
#[test]
fn instructions_that_were_copied_do_not_change() {
    let context = GraphicsContext::new();
    context.rect(0.0, 0.0, 10.0, 10.0).fill("red");
    let copy = context.instructions()[0].clone();
    context.clear();
    context.circle(5.0, 5.0, 2.0).fill("red");
    let is_like = |instruction: &GraphicsInstruction, is_circle| {
        let [first] = path(instruction).instructions() else {
            return false;
        };
        matches!(first, PathInstruction::Circle { .. }) == is_circle
    };
    assert!(is_like(&context.instructions()[0], true));
    assert!(is_like(&copy, false));
}

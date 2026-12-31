// Ported from PixiJS v8.24.0 src/scene/graphics/__tests__/Graphics.Bounds.test.ts and
// src/scene/graphics/shared/__tests__/bounds.test.ts (MIT, see THIRD_PARTY_NOTICES.md).

use super::contains;
use crate::bounds::Bounds;
use crate::graphics::{Graphics, GraphicsContext};
use crate::interface::{LineJoin, StrokeStyle};
use crate::math::Matrix;
use crate::scene::Scene;

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn rect_with_stroke(alignment: f32) -> Bounds {
    let context = GraphicsContext::new();
    context.rect(10.0, 20.0, 100.0, 200.0).fill(0);
    context.stroke(StrokeStyle {
        alignment,
        ..StrokeStyle::new(4.0, 0xff0000)
    });
    context.bounds()
}

#[test]
fn bounds_without_stroke() {
    let context = GraphicsContext::new();
    context.rect(10.0, 20.0, 100.0, 200.0).fill(0);
    assert_eq!(context.bounds(), Bounds::new(10.0, 20.0, 110.0, 220.0));
}

#[test]
fn bounds_with_stroke_and_default_alignment() {
    let context = GraphicsContext::new();
    context.rect(10.0, 20.0, 100.0, 200.0).fill(0);
    context.stroke(StrokeStyle::new(4.0, 0xff0000));
    assert_eq!(context.bounds(), Bounds::new(8.0, 18.0, 112.0, 222.0));
}

#[test]
fn bounds_with_stroke_inside() {
    assert_eq!(rect_with_stroke(1.0), Bounds::new(10.0, 20.0, 110.0, 220.0));
}

#[test]
fn bounds_with_stroke_outside() {
    assert_eq!(rect_with_stroke(0.0), Bounds::new(6.0, 16.0, 114.0, 224.0));
}

fn sharp_corner(join: LineJoin) -> Bounds {
    let context = GraphicsContext::new();
    context
        .move_to(0.0, 0.0)
        .line_to(50.0, 100.0)
        .line_to(100.0, 0.0);
    context.stroke(StrokeStyle {
        join,
        ..StrokeStyle::new(10.0, 0xff0000)
    });
    context.bounds()
}

#[test]
fn miter_joins_of_sharp_corners_expand_bounds() {
    assert!(sharp_corner(LineJoin::Miter).max_y > 105.0);
}

#[test]
fn bevel_joins_of_sharp_corners_do_not_expand_bounds() {
    assert_eq!(sharp_corner(LineJoin::Bevel).max_y, 105.0);
}

#[test]
fn round_joins_of_sharp_corners_do_not_expand_bounds() {
    assert_eq!(sharp_corner(LineJoin::Round).max_y, 105.0);
}

fn node_bounds(graphics: Graphics) -> Bounds {
    let mut scene = Scene::new();
    let node = scene.create_view(graphics);
    scene.local_bounds(node).unwrap()
}

#[test]
fn bounds_of_empty_graphics_are_zero() {
    let rect = node_bounds(Graphics::new()).rectangle();
    assert_eq!([rect.x, rect.y, rect.width, rect.height], [0.0; 4]);
}

#[test]
fn bounds_after_clear_are_zero() {
    let graphics = Graphics::new();
    graphics.set_stroke_style(StrokeStyle::new(4.0, 0xff0000));
    graphics.begin_path().rect(10.0, 20.0, 100.0, 200.0).fill(0);
    graphics.close_path().clear();
    let rect = node_bounds(graphics).rectangle();
    assert_eq!([rect.x, rect.y, rect.width, rect.height], [0.0; 4]);
}

#[test]
fn a_filled_shape_contains_points_inside() {
    let context = GraphicsContext::new();
    context.rect(0.0, 0.0, 10.0, 10.0).fill_with_current();
    assert!(contains(&context, 1.0, 1.0));
}

#[test]
fn a_filled_shape_does_not_contain_points_outside() {
    let context = GraphicsContext::new();
    context.rect(0.0, 0.0, 10.0, 10.0).fill_with_current();
    assert!(!contains(&context, 20.0, 20.0));
}

#[test]
fn lines_do_not_contain_points_between_them() {
    let context = GraphicsContext::new();
    context.move_to(0.0, 0.0).line_to(0.0, 10.0);
    context
        .line_to(10.0, 10.0)
        .line_to(10.0, 0.0)
        .line_to(0.0, 0.0);
    context.stroke_with_current();
    assert!(!contains(&context, 5.0, 5.0));
}

#[test]
fn shapes_without_fill_contain_nothing() {
    let context = GraphicsContext::new();
    context.begin_path().rect(0.0, 0.0, 10.0, 10.0).close_path();
    assert!(!contains(&context, 1.0, 1.0));
}

#[test]
fn holes_contain_nothing() {
    let context = GraphicsContext::new();
    context.move_to(0.0, 0.0).line_to(10.0, 0.0);
    context.line_to(10.0, 10.0).line_to(0.0, 10.0);
    context.fill_with_current();
    context.move_to(2.0, 2.0).line_to(8.0, 2.0);
    context.line_to(8.0, 8.0).line_to(2.0, 8.0).cut();
    assert!(contains(&context, 1.0, 1.0));
    assert!(!contains(&context, 5.0, 5.0));
}

#[test]
fn hits_follow_the_transform() {
    let context = GraphicsContext::new();
    context.translate(0.0, 100.0).rect(0.0, 0.0, 10.0, 10.0);
    context.reset_transform().translate(200.0, 0.0);
    context.rect(0.0, 0.0, 10.0, 10.0);
    context.reset_transform().rect(30.0, 40.0, 10.0, 10.0);
    context.fill(0xff0000);
    assert!(!contains(&context, 5.0, 5.0));
    assert!(contains(&context, 5.0, 105.0));
    assert!(contains(&context, 205.0, 5.0));
    assert!(contains(&context, 35.0, 45.0));
}

fn stroked_ellipse(radius_x: f32, radius_y: f32, width: f32, alignment: f32) -> GraphicsContext {
    let context = GraphicsContext::new();
    context.ellipse(50.0, 50.0, radius_x, radius_y);
    context.stroke(StrokeStyle {
        width,
        alignment,
        ..StrokeStyle::default()
    });
    context
}

#[test]
fn strokes_wider_than_an_ellipse_are_hit_everywhere_inside() {
    let context = stroked_ellipse(10.0, 10.0, 40.0, 1.0);
    assert!(contains(&context, 50.0, 50.0));
    assert!(contains(&context, 56.0, 50.0));
    assert!(contains(&context, 50.0, 59.0));
    assert!(!contains(&context, 61.0, 50.0));
}

#[test]
fn strokes_that_cover_the_shorter_axis_of_an_ellipse_are_hit_everywhere_inside() {
    let context = stroked_ellipse(40.0, 10.0, 30.0, 0.5);
    assert!(contains(&context, 50.0, 50.0));
    assert!(contains(&context, 70.0, 50.0));
    assert!(contains(&context, 104.0, 50.0));
    assert!(!contains(&context, 106.0, 50.0));
}

#[test]
fn strokes_of_rounded_rectangles_with_a_clamped_radius_are_hit() {
    let context = GraphicsContext::new();
    context.round_rect(0.0, 0.0, 100.0, 40.0, 50.0);
    context.stroke(StrokeStyle::new(4.0, 0xffffff));
    assert!(contains(&context, 30.0, 0.0));
    assert!(contains(&context, 0.0, 20.0));
    assert!(!contains(&context, 20.0, 10.0));
}

#[test]
fn bounds_follow_every_change() {
    let context = GraphicsContext::new();
    context.clear();
    let empty = context.bounds();
    context.rect(0.0, 0.0, 10.0, 10.0).fill_with_current();
    assert_ne!(empty, context.bounds());
}

// From here on not from PixiJS.

#[test]
fn a_transformed_stroke_has_padded_bounds() {
    let context = GraphicsContext::new();
    context.set_transform(Matrix::new(0.0, 1.0, -1.0, 0.0, 100.0, 0.0));
    context.rect(0.0, 0.0, 20.0, 10.0);
    context.stroke(StrokeStyle::new(2.0, 0xffffff));
    assert_eq!(context.bounds(), Bounds::new(89.0, -1.0, 101.0, 21.0));
}

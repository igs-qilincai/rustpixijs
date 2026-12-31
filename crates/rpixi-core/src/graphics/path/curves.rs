// Ported from PixiJS v8.24.0 src/scene/graphics/shared/buildCommands/buildAdaptiveBezier.ts and
// buildAdaptiveQuadratic.ts (MIT, see THIRD_PARTY_NOTICES.md), which are adapted from adaptive-bezier-curve and
// adaptive-quadratic-curve and through them from Anti-Grain Geometry 2.4.

use std::cell::Cell;

use crate::graphics::affine::Vertex;

/// Two to the power of this is the largest number of points per curve.
const RECURSION_LIMIT: u32 = 8;
const COLLINEARITY_EPSILON: f64 = 1.192_092_90e-7;

thread_local! {
    static DEFAULT_SMOOTHNESS: Cell<f32> = const { Cell::new(0.5) };
}

/// The smoothness of curves that do not have their own.
pub fn default_bezier_smoothness() -> f32 {
    DEFAULT_SMOOTHNESS.get()
}

/// Changes how smooth curves without a smoothness of their own are, from 0 to 1. The initial value is 0.5.
///
/// It applies to paths that are not divided into lines yet.
pub fn set_default_bezier_smoothness(smoothness: f32) {
    DEFAULT_SMOOTHNESS.set(smoothness);
}

/// The square of the largest distance between curve and lines.
fn tolerance(smoothness: Option<f32>) -> f64 {
    let smoothness = f64::from(smoothness.unwrap_or_else(default_bezier_smoothness));
    // 1 would never be reached.
    let distance = 1.0 - smoothness.clamp(0.0, 0.99);
    distance * distance
}

fn middle(a: Vertex, b: Vertex) -> Vertex {
    [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0]
}

/// Twice the area of the triangle between `point` and a line in the direction `(dx, dy)` through `end`.
fn deviation(point: Vertex, end: Vertex, [dx, dy]: Vertex) -> f64 {
    (((point[0] - end[0]) * dy) - ((point[1] - end[1]) * dx)).abs()
}

fn is_near(a: Vertex, b: Vertex, tolerance: f64) -> bool {
    let (dx, dy) = (a[0] - b[0], a[1] - b[1]);
    (dx * dx) + (dy * dy) <= tolerance
}

/// Adds the points of a cubic curve without its first one.
pub(super) fn bezier(points: &mut Vec<Vertex>, curve: [Vertex; 4], smoothness: Option<f32>) {
    divide_bezier(points, curve, tolerance(smoothness), 0);
    points.push(curve[3]);
}

fn divide_bezier(
    points: &mut Vec<Vertex>,
    [p1, p2, p3, p4]: [Vertex; 4],
    tolerance: f64,
    level: u32,
) {
    if level > RECURSION_LIMIT {
        return;
    }
    let p12 = middle(p1, p2);
    let p23 = middle(p2, p3);
    let p34 = middle(p3, p4);
    let p123 = middle(p12, p23);
    let p234 = middle(p23, p34);
    let center = middle(p123, p234);

    if level > 0 {
        let line = [p4[0] - p1[0], p4[1] - p1[1]];
        let d2 = deviation(p2, p4, line);
        let d3 = deviation(p3, p4, line);
        let is_flat = match (d2 > COLLINEARITY_EPSILON, d3 > COLLINEARITY_EPSILON) {
            (false, false) => is_near(center, middle(p1, p4), tolerance),
            (above2, above3) => {
                let d = if above2 { d2 } else { 0.0 } + if above3 { d3 } else { 0.0 };
                d * d <= tolerance * ((line[0] * line[0]) + (line[1] * line[1]))
            }
        };
        if is_flat {
            points.push(center);
            return;
        }
    }
    divide_bezier(points, [p1, p12, p123, center], tolerance, level + 1);
    divide_bezier(points, [center, p234, p34, p4], tolerance, level + 1);
}

/// Adds the points of a quadratic curve without its first one.
pub(super) fn quadratic(points: &mut Vec<Vertex>, curve: [Vertex; 3], smoothness: Option<f32>) {
    divide_quadratic(points, curve, tolerance(smoothness), 0);
    points.push(curve[2]);
}

fn divide_quadratic(
    points: &mut Vec<Vertex>,
    [p1, p2, p3]: [Vertex; 3],
    tolerance: f64,
    level: u32,
) {
    if level > RECURSION_LIMIT {
        return;
    }
    let p12 = middle(p1, p2);
    let p23 = middle(p2, p3);
    let center = middle(p12, p23);

    let line = [p3[0] - p1[0], p3[1] - p1[1]];
    let d = deviation(p2, p3, line);
    let is_flat = if d > COLLINEARITY_EPSILON {
        d * d <= tolerance * ((line[0] * line[0]) + (line[1] * line[1]))
    } else {
        is_near(center, middle(p1, p3), tolerance)
    };
    if is_flat {
        points.push(center);
        return;
    }
    divide_quadratic(points, [p1, p12, center], tolerance, level + 1);
    divide_quadratic(points, [center, p23, p3], tolerance, level + 1);
}

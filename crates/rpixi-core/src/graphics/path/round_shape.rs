// Written from the geometry of tangent circles, with the results of roundShape.ts in PixiJS v8.24.0.

use std::f64::consts::{FRAC_PI_2, PI};

use super::RoundedPoint;
use super::shape_path::ShapePath;
use crate::graphics::affine::Vertex;

/// Edges that are shorter cannot be rounded.
const SHORTEST_EDGE: f64 = 1.0e-4;

fn position(point: &RoundedPoint) -> Vertex {
    [f64::from(point.x), f64::from(point.y)]
}

/// Direction and length of the way from `from` to `to`.
fn edge(from: Vertex, to: Vertex) -> (Vertex, f64) {
    let (x, y) = (to[0] - from[0], to[1] - from[1]);
    let length = ((x * x) + (y * y)).sqrt();
    ([x / length, y / length], length)
}

fn start_or_continue(path: &mut ShapePath, index: usize, point: Vertex) {
    if index == 0 {
        path.move_to(point);
    } else {
        path.line_to(point);
    }
}

/// The corner at `index` with its neighbors.
fn corner(points: &[RoundedPoint], index: usize) -> [Vertex; 3] {
    let count = points.len();
    [index + count - 1, index, index + 1].map(|index| position(&points[index % count]))
}

/// Replaces every corner with an arc that touches both edges.
pub(super) fn with_arcs(path: &mut ShapePath, points: &[RoundedPoint], radius: f32) {
    for (index, point) in points.iter().enumerate() {
        let mut radius = f64::from(point.radius.unwrap_or(radius));
        let [previous, at, next] = corner(points, index);
        let (back, back_length) = edge(at, previous);
        let (ahead, ahead_length) = edge(at, next);
        if radius <= 0.0 || back_length < SHORTEST_EDGE || ahead_length < SHORTEST_EDGE {
            start_or_continue(path, index, at);
            continue;
        }

        let cross = (back[0] * ahead[1]) - (back[1] * ahead[0]);
        let dot = (back[0] * ahead[0]) + (back[1] * ahead[1]);
        let between = cross.abs().atan2(dot);
        let half_tangent = (between / 2.0).tan();
        let mut distance = radius / half_tangent;
        let longest = (back_length / 2.0).min(ahead_length / 2.0);
        if distance > longest {
            distance = longest;
            radius = distance * half_tangent;
        }
        let counterclockwise = cross > 0.0;
        let side = if counterclockwise { -1.0 } else { 1.0 };
        let center = [
            at[0] + (ahead[0] * distance) - (ahead[1] * radius * side),
            at[1] + (ahead[1] * distance) + (ahead[0] * radius * side),
        ];
        let start = back[1].atan2(back[0]) + (FRAC_PI_2 * side);
        if index == 0 {
            let (sin, cos) = start.sin_cos();
            path.move_to([center[0] + (cos * radius), center[1] + (sin * radius)]);
        }
        path.sweep(center, radius, start, PI - between, counterclockwise);
    }
}

/// Replaces every corner with a quadratic curve. The first one is that of the second point, as upstream.
pub(super) fn with_curves(
    path: &mut ShapePath,
    points: &[RoundedPoint],
    radius: f32,
    smoothness: Option<f32>,
) {
    for index in 0..points.len() {
        let corner_index = (index + 1) % points.len();
        let radius = f64::from(points[corner_index].radius.unwrap_or(radius));
        let [previous, at, next] = corner(points, corner_index);
        if radius <= 0.0 {
            start_or_continue(path, index, at);
            continue;
        }
        let toward = |other: Vertex| {
            let (direction, length) = edge(at, other);
            if length < SHORTEST_EDGE {
                return at;
            }
            let distance = (length / 2.0).min(radius);
            [
                at[0] + (direction[0] * distance),
                at[1] + (direction[1] * distance),
            ]
        };
        start_or_continue(path, index, toward(previous));
        path.quadratic_curve_to(at, toward(next), smoothness);
    }
}

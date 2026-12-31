// Ported from PixiJS v8.24.0 src/maths/shapes/Polygon.ts and src/scene/graphics/shared/utils/getMaxMiterRatio.ts (MIT,
// see THIRD_PARTY_NOTICES.md).

//! The same tests as those of [`Polygon`](crate::shapes::Polygon), for points in `f64` that are a part of a list.

use crate::graphics::affine::Vertex;
use crate::math::{min, segment_distance_squared};
use crate::shapes::Rectangle;

pub(super) fn bounds(points: &[Vertex]) -> Rectangle {
    if points.is_empty() {
        return Rectangle::EMPTY;
    }
    let mut low = [f64::INFINITY; 2];
    let mut high = [f64::NEG_INFINITY; 2];
    for point in points {
        for axis in 0..2 {
            low[axis] = low[axis].min(point[axis]);
            high[axis] = high[axis].max(point[axis]);
        }
    }
    let [x, y, right, bottom] = [low[0], low[1], high[0], high[1]].map(|value| value as f32);
    Rectangle::new(x, y, right - x, bottom - y)
}

pub(super) fn contains(points: &[Vertex], [x, y]: Vertex) -> bool {
    let Some(&(mut last)) = points.last() else {
        return false;
    };
    let mut inside = false;
    for &point in points {
        let ([xi, yi], [xj, yj]) = (point, last);
        if (yi > y) != (yj > y) && x < ((xj - xi) * ((y - yi) / (yj - yi))) + xi {
            inside = !inside;
        }
        last = point;
    }
    inside
}

/// Whether all points of `inner` are inside, and how many of them were checked to find out.
pub(super) fn contains_all(outer: &[Vertex], inner: &[Vertex]) -> (bool, usize) {
    match inner.iter().position(|point| !contains(outer, *point)) {
        Some(index) => (false, index + 1),
        None => (true, inner.len()),
    }
}

/// -1 for clockwise points and 1 for others, as in [`orientation_of_points`](crate::math::orientation_of_points).
pub(crate) fn orientation(points: &[Vertex]) -> f64 {
    if points.len() < 3 {
        return 1.0;
    }
    let mut last = points[points.len() - 1];
    let mut area = 0.0;
    for &[x, y] in points {
        area += (x - last[0]) * (y + last[1]);
        last = [x, y];
    }
    if area < 0.0 { -1.0 } else { 1.0 }
}

pub(super) fn stroke_contains(
    points: &[Vertex],
    closed: bool,
    [x, y]: Vertex,
    width: f64,
    alignment: f64,
) -> bool {
    let alignment = if alignment == 0.5 {
        alignment
    } else {
        ((alignment - 0.5) * orientation(points)) + 0.5
    };
    let outer_width = width * alignment;
    let inner_width = width - outer_width;
    let edge_count = points.len().saturating_sub(usize::from(!closed));
    let ends = points.iter().skip(1).chain(points.first());
    points
        .iter()
        .zip(ends)
        .take(edge_count)
        .any(|(&[x1, y1], &[x2, y2])| {
            let side = ((x2 - x1) * (y - y1)) - ((y2 - y1) * (x - x1));
            let width = if side < 0.0 { outer_width } else { inner_width };
            segment_distance_squared([x, y, x1, y1, x2, y2]) <= width * width
        })
}

/// How much further than the edges the sharpest corner of a stroke with miter joins reaches, at least 1 and at
/// most `limit`.
pub(super) fn miter_ratio(points: &[Vertex], closed: bool, limit: f64) -> f64 {
    let count = points.len();
    let mut largest = 1.0;
    if count < 3 {
        return largest;
    }
    let corners = if closed { 0..count } else { 1..count - 1 };
    for index in corners {
        let [x1, y1] = points[index];
        let [x0, y0] = points[(index + count - 1) % count];
        let [x2, y2] = points[(index + 1) % count];
        let (dx0, dy0) = (x0 - x1, y0 - y1);
        let (dx1, dy1) = (x2 - x1, y2 - y1);
        let length0 = (dx0 * dx0) + (dy0 * dy0);
        let length1 = (dx1 * dx1) + (dy1 * dy1);
        if length0 < 1.0e-12 || length1 < 1.0e-12 {
            continue;
        }
        let cos = ((dx0 * dx1) + (dy0 * dy1)) / (length0 * length1).sqrt();
        let half_sin = ((1.0 - cos.clamp(-1.0, 1.0)) * 0.5).sqrt();
        if half_sin < 1.0e-6 {
            continue;
        }
        let ratio = min(1.0 / half_sin, limit);
        if ratio > largest {
            largest = ratio;
        }
    }
    largest
}

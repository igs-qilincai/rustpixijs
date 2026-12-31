// Ported from PixiJS v8.24.0 src/scene/graphics/shared/buildCommands/buildCircle.ts and buildRectangle.ts (MIT, see
// THIRD_PARTY_NOTICES.md).

use std::f64::consts::FRAC_PI_2;

use crate::graphics::affine::Vertex;
use crate::graphics::path::{MAX_SEGMENTS, Primitive, ShapePath};
use crate::math::{max, min};
use crate::shapes::{Rectangle, RoundedRectangle};

/// Adds the points around a shape. Returns `false` if there is nothing to draw.
pub(crate) fn outline(path: &ShapePath, shape: &Primitive, points: &mut Vec<Vertex>) -> bool {
    match shape {
        Primitive::Rectangle(rect) => rectangle(rect, points),
        Primitive::Circle(circle) => {
            let [x, y, radius] = [circle.x, circle.y, circle.radius].map(f64::from);
            radius > 0.0 && ring([x, y], [0.0; 2], [radius; 2], points)
        }
        Primitive::Ellipse(ellipse) => {
            let [x, y] = [ellipse.x, ellipse.y].map(f64::from);
            let radii = [ellipse.half_width, ellipse.half_height].map(f64::from);
            radii[0] > 0.0 && radii[1] > 0.0 && ring([x, y], [0.0; 2], radii, points)
        }
        Primitive::RoundedRectangle(rect) => rounded_rectangle(rect, points),
        Primitive::Polygon { points: range, .. } => {
            points.extend_from_slice(path.points(range));
            true
        }
    }
}

pub(super) fn rectangle(rect: &Rectangle, points: &mut Vec<Vertex>) -> bool {
    let [x, y, width, height] = [rect.x, rect.y, rect.width, rect.height].map(f64::from);
    let has_area = width > 0.0 && height > 0.0;
    if has_area {
        let (right, bottom) = (x + width, y + height);
        points.extend([[x, y], [right, y], [right, bottom], [x, bottom]]);
    }
    has_area
}

fn rounded_rectangle(rect: &RoundedRectangle, points: &mut Vec<Vertex>) -> bool {
    let half_width = f64::from(rect.width) / 2.0;
    let half_height = f64::from(rect.height) / 2.0;
    let center = [
        f64::from(rect.x) + half_width,
        f64::from(rect.y) + half_height,
    ];
    let radius = f64::from(rect.radius);
    let radius = max(0.0, min(radius, min(half_width, half_height)));
    let gap = [half_width - radius, half_height - radius];
    gap[0] >= 0.0 && gap[1] >= 0.0 && ring(center, gap, [radius; 2], points)
}

/// Adds an ellipse whose quarters are `dx` and `dy` away from the center.
pub(super) fn ring(
    [x, y]: Vertex,
    [dx, dy]: Vertex,
    [rx, ry]: Vertex,
    points: &mut Vec<Vertex>,
) -> bool {
    // The deviation from the ellipse is at most 0.029 or so.
    let count = (2.3 * (rx + ry).sqrt()).ceil();
    if !count.is_finite() {
        return false;
    }
    let count = count.min(MAX_SEGMENTS / 4.0) as usize;
    if count == 0 {
        let has_area = dx != 0.0 || dy != 0.0;
        if has_area {
            points.extend([
                [x + dx, y + dy],
                [x - dx, y + dy],
                [x - dx, y - dy],
                [x + dx, y - dy],
            ]);
        }
        return has_area;
    }

    let first = points.len();
    points.reserve((count + 1) * 4);
    points.push([dx + rx, dy]);
    points.extend((1..count).map(|index| {
        let (sin, cos) = (FRAC_PI_2 * (index as f64 / count as f64)).sin_cos();
        [dx + (cos * rx), dy + (sin * ry)]
    }));
    points.push([dx, dy + ry]);

    // The other quarters mirror the first one. Where two of them meet, one point is enough.
    let skip_x = usize::from(dx == 0.0);
    let skip_y = usize::from(dy == 0.0);
    for index in (0..=count - skip_x).rev() {
        let [px, py] = points[first + index];
        points.push([x - px, y + py]);
    }
    for index in skip_y..=count {
        let [px, py] = points[first + index];
        points.push([x - px, y - py]);
    }
    for index in (skip_y..=count - skip_x).rev() {
        let [px, py] = points[first + index];
        points.push([x + px, y - py]);
    }
    for [px, py] in &mut points[first..=first + count] {
        *px += x;
        *py += y;
    }
    true
}

/// Adds triangles around the middle of the points, which only works for convex outlines.
pub(super) fn fan(points: &[Vertex], out: &mut super::Triangles) {
    let count = points.len() as f64;
    let sum = points.iter().fold([0.0; 2], |sum, point| {
        [sum[0] + point[0], sum[1] + point[1]]
    });
    let center = out.next_index();
    out.positions
        .push([(sum[0] / count) as f32, (sum[1] / count) as f32]);
    out.positions
        .extend(points.iter().map(|point| point.map(|value| value as f32)));
    let last = center + points.len() as u32;
    for index in center + 2..=last {
        out.indices.extend([index, center, index - 1]);
    }
    out.indices.extend([center + 1, center, last]);
}

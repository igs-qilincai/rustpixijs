// `arc` is ported from PixiJS v8.24.0 src/scene/graphics/shared/buildCommands/buildArc.ts (MIT, see
// THIRD_PARTY_NOTICES.md). `arc_to` and `arc_to_svg` are written from the definitions of the HTML canvas and of
// SVG 2 (appendix B.2), and divide arcs like PixiJS does.

use std::f64::consts::{FRAC_PI_2, PI, TAU};

use super::curves::bezier;
use crate::graphics::affine::Vertex;

/// More are not visible, and huge circles and round joins must not use up the memory.
pub(crate) const MAX_SEGMENTS: f64 = 4096.0;

/// Adds the points of a circular arc, including the first one.
pub(super) fn arc(
    points: &mut Vec<Vertex>,
    [x, y]: Vertex,
    radius: f64,
    start: f64,
    end: f64,
    counterclockwise: bool,
) {
    let mut angle = (start - end).abs();
    if (!counterclockwise && start > end) || (counterclockwise && end > start) {
        angle = TAU - angle;
    }
    sweep(points, [x, y], radius, start, angle, counterclockwise);
}

pub(super) fn sweep(
    points: &mut Vec<Vertex>,
    [x, y]: Vertex,
    radius: f64,
    start: f64,
    angle: f64,
    counterclockwise: bool,
) {
    let steps = (6.0 * radius.powf(1.0 / 3.0) * (angle / PI)).floor();
    // Upstream adds nothing if the radius is negative or anything is NaN.
    if steps.is_nan() {
        return;
    }
    let steps = steps.clamp(6.0, MAX_SEGMENTS);
    let step = angle / steps * if counterclockwise { -1.0 } else { 1.0 };
    let mut angle = start;
    for _ in 0..=steps as usize {
        let (sin, cos) = angle.sin_cos();
        points.push([x + (cos * radius), y + (sin * radius)]);
        angle += step;
    }
}

/// Rounds the corner at `corner` on the way from the last point to `end`.
pub(super) fn arc_to(points: &mut Vec<Vertex>, corner: Vertex, end: Vertex, radius: f64) {
    let Some(&[from_x, from_y]) = points.last() else {
        return;
    };
    let before = [from_x - corner[0], from_y - corner[1]];
    let after = [end[0] - corner[0], end[1] - corner[1]];
    let cross = (before[0] * after[1]) - (before[1] * after[0]);
    // Upstream only has the absolute limit. The points were transformed with less precision here, and a tiny angle
    // could lead to a huge arc.
    let lengths = before[0].hypot(before[1]) * after[0].hypot(after[1]);
    if cross.abs() < 1.0e-8 || cross.abs() < 1.0e-6 * lengths || radius == 0.0 {
        if [from_x, from_y] != corner {
            points.push(corner);
        }
        return;
    }

    let unit = |[x, y]: Vertex| {
        let length = ((x * x) + (y * y)).sqrt();
        [x / length, y / length]
    };
    let (before, after) = (unit(before), unit(after));
    let sin = ((before[0] * after[1]) - (before[1] * after[0])).abs();
    let cos = (before[0] * after[0]) + (before[1] * after[1]);
    // Both tangent points have this distance from the corner. The center is on the bisector.
    let tangent = radius * (1.0 + cos) / sin;
    let to_center = radius / sin;
    let center = [0, 1].map(|axis| (before[axis] + after[axis]) * to_center);
    let angle_of = |direction: Vertex| {
        let [x, y] = [0, 1].map(|axis| (direction[axis] * tangent) - center[axis]);
        y.atan2(x)
    };
    arc(
        points,
        [corner[0] + center[0], corner[1] + center[1]],
        radius,
        angle_of(before),
        angle_of(after),
        cross > 0.0,
    );
}

/// An arc of an ellipse as in the `d` attribute of SVG.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct SvgArc {
    pub radii: Vertex,
    /// In degrees.
    pub rotation: f64,
    pub large: bool,
    pub sweep: bool,
    pub end: Vertex,
}

/// Adds an elliptical arc from the last point, converted to cubic curves.
pub(super) fn arc_to_svg(points: &mut Vec<Vertex>, arc: &SvgArc) {
    let Some(&start) = points.last() else {
        return;
    };
    for [control1, control2, end] in svg_arc_to_curves(start, arc) {
        let Some(&from) = points.last() else {
            return;
        };
        bezier(points, [from, control1, control2, end], None);
    }
}

/// The curves have at most a quarter of the ellipse each. An empty result means that there is nothing to draw.
pub(crate) fn svg_arc_to_curves(
    [x1, y1]: Vertex,
    arc: &SvgArc,
) -> impl Iterator<Item = [Vertex; 3]> + use<> {
    let [x2, y2] = arc.end;
    let [mut rx, mut ry] = arc.radii.map(f64::abs);
    let (sin, cos) = (arc.rotation * TAU / 360.0).sin_cos();

    // B.2.4 step 1: the start point, relative to the middle and to the axes of the ellipse
    // The number of curves for half an ellipse depends on rounding, so the order is that of PixiJS.
    let x = (cos * (x1 - x2) / 2.0) + (sin * (y1 - y2) / 2.0);
    let y = (-sin * (x1 - x2) / 2.0) + (cos * (y1 - y2) / 2.0);
    let is_visible = rx != 0.0 && ry != 0.0 && (x != 0.0 || y != 0.0);

    // B.2.5: radii that are too small grow until the ellipse reaches both points
    let excess = ((x * x) / (rx * rx)) + ((y * y) / (ry * ry));
    if excess > 1.0 {
        rx *= excess.sqrt();
        ry *= excess.sqrt();
    }

    // Steps 2 and 3: the center
    let (rx2, ry2, x_squared, y_squared) = (rx * rx, ry * ry, x * x, y * y);
    let rest = (rx2 * ry2) - (rx2 * y_squared) - (ry2 * x_squared);
    let distance = (rx2 * y_squared) + (ry2 * x_squared);
    let mut factor = (rest.max(0.0) / distance).sqrt();
    if arc.large == arc.sweep {
        factor = -factor;
    }
    let center = [factor * rx / ry * y, factor * -ry / rx * x];
    let center_x = (cos * center[0]) - (sin * center[1]) + ((x1 + x2) / 2.0);
    let center_y = (sin * center[0]) + (cos * center[1]) + ((y1 + y2) / 2.0);

    // Step 4: the angles on the unit circle
    let from = [(x - center[0]) / rx, (y - center[1]) / ry];
    let to = [(-x - center[0]) / rx, (-y - center[1]) / ry];
    let start = signed_angle([1.0, 0.0], from);
    let mut angle = signed_angle(from, to);
    if !arc.sweep && angle > 0.0 {
        angle -= TAU;
    } else if arc.sweep && angle < 0.0 {
        angle += TAU;
    }

    let mut quarters = angle.abs() / FRAC_PI_2;
    // Rounding must not divide a quarter once more.
    if (1.0 - quarters).abs() < 1.0e-7 {
        quarters = 1.0;
    }
    let count = if is_visible && angle.is_finite() {
        quarters.ceil().clamp(1.0, 4.0)
    } else {
        0.0
    };
    let angle = angle / count;
    let to_ellipse = move |x: f64, y: f64| {
        let (x, y) = (x * rx, y * ry);
        [
            (cos * x) - (sin * y) + center_x,
            (sin * x) + (cos * y) + center_y,
        ]
    };
    // Length of the control handles. PixiJS takes a better approximation for quarters from
    // https://spencermortensen.com/articles/bezier-circle/
    let handle = if angle.abs() == FRAC_PI_2 {
        0.551_915_024_494 * angle.signum()
    } else {
        4.0 / 3.0 * (angle / 4.0).tan()
    };
    let mut from = start;
    (0..count as u32).map(move |_| {
        let (sin1, cos1) = from.sin_cos();
        from += angle;
        let (sin2, cos2) = from.sin_cos();
        [
            to_ellipse(cos1 - (sin1 * handle), sin1 + (cos1 * handle)),
            to_ellipse(cos2 + (sin2 * handle), sin2 - (cos2 * handle)),
            to_ellipse(cos2, sin2),
        ]
    })
}

/// The angle between two unit vectors, with the sign of the turn.
fn signed_angle(a: Vertex, b: Vertex) -> f64 {
    let cross = (a[0] * b[1]) - (a[1] * b[0]);
    let dot = (a[0] * b[0]) + (a[1] * b[1]);
    let angle = dot.clamp(-1.0, 1.0).acos();
    if cross < 0.0 { -angle } else { angle }
}

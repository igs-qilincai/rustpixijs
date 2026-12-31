// Ported from PixiJS v8.24.0 src/scene/graphics/shared/buildCommands/buildLine.ts and buildPixelLine.ts (MIT, see
// THIRD_PARTY_NOTICES.md).

use std::f64::consts::{PI, TAU};

use super::Triangles;
use crate::graphics::affine::Vertex;
use crate::graphics::path::{MAX_SEGMENTS, orientation};
use crate::interface::{LineCap, LineJoin, StrokeStyle};

/// Paths whose ends are closer to each other count as closed.
const CLOSED_DISTANCE: f64 = 1.0e-4;
/// Triangles that are smaller are left out.
const SMALLEST_AREA: f64 = 1.0e-8;

/// Collects a triangle strip as a list of triangles.
struct Strip<'a> {
    out: &'a mut Triangles,
    count: usize,
    last: [Vertex; 2],
}

impl Strip<'_> {
    fn push(&mut self, x: f64, y: f64) {
        let [[x0, y0], [x1, y1]] = self.last;
        self.last = [[x1, y1], [x, y]];
        self.out.positions.push([x as f32, y as f32]);
        self.count += 1;
        let area = (x0 * (y1 - y)) + (x1 * (y - y0)) + (x * (y0 - y1));
        if self.count >= 3 && (area.abs() >= SMALLEST_AREA || area.is_nan()) {
            let index = self.out.next_index() - 3;
            self.out.indices.extend([index, index + 1, index + 2]);
        }
    }

    /// Adds the end of a line, or the way from one segment to the next.
    fn cap_square(&mut self, corner: &Corner, [nx, ny]: Vertex, is_start: bool) {
        let [x, y] = if is_start { [ny, -nx] } else { [-ny, nx] };
        let [inner, outer] = [corner.inner([nx, ny]), corner.outer([nx, ny])];
        self.push(inner[0] + x, inner[1] + y);
        self.push(outer[0] + x, outer[1] + y);
    }

    /// Adds a fan around `center`, from `start` to `end`.
    fn arc(&mut self, center: Vertex, start: Vertex, end: Vertex, clockwise: bool) {
        let [cx, cy] = center;
        let (dx, dy) = (start[0] - cx, start[1] - cy);
        let mut from = dx.atan2(dy);
        let mut to = (end[0] - cx).atan2(end[1] - cy);
        if clockwise && from < to {
            from += TAU;
        } else if !clockwise && from > to {
            to += TAU;
        }
        let angle = to - from;
        let radius = ((dx * dx) + (dy * dy)).sqrt();
        let count = 15.0 * angle.abs() * radius.sqrt() / PI;
        let count = if count.is_finite() {
            count.min(MAX_SEGMENTS) as u32 + 1
        } else {
            1
        };
        let step = angle / f64::from(count);

        let mut pair = |[x, y]: Vertex| {
            if clockwise {
                self.push(cx, cy);
                self.push(x, y);
            } else {
                self.push(x, y);
                self.push(cx, cy);
            }
        };
        pair(start);
        let mut angle = from;
        for _ in 1..count {
            angle += step;
            let (sin, cos) = angle.sin_cos();
            pair([cx + (sin * radius), cy + (cos * radius)]);
        }
        pair(end);
    }
}

/// A point of the path with the shares of the width on both sides.
struct Corner {
    at: Vertex,
    inner_weight: f64,
    outer_weight: f64,
}

impl Corner {
    /// The point on the inner side for the normal of a segment.
    fn inner(&self, [nx, ny]: Vertex) -> Vertex {
        let [x, y] = self.at;
        [x - (nx * self.inner_weight), y - (ny * self.inner_weight)]
    }

    fn outer(&self, [nx, ny]: Vertex) -> Vertex {
        let [x, y] = self.at;
        [x + (nx * self.outer_weight), y + (ny * self.outer_weight)]
    }

    /// The middle of the drawn line, which is off the path unless the alignment is 0.5.
    fn middle(&self, [nx, ny]: Vertex) -> Vertex {
        let [x, y] = self.at;
        let offset = (self.inner_weight - self.outer_weight) * 0.5;
        [x - (nx * offset), y - (ny * offset)]
    }
}

/// Normal of the segment from `a` to `b`, with half the line width as length.
fn normal([x0, y0]: Vertex, [x1, y1]: Vertex, half_width: f64) -> Vertex {
    let (x, y) = (-(y0 - y1), x0 - x1);
    let length = ((x * x) + (y * y)).sqrt();
    [x / length * half_width, y / length * half_width]
}

/// Adds the triangles of a line through `points`. A negative width is drawn like a positive one, except for
/// round caps and joins.
pub(super) fn stroke(points: &[Vertex], style: &StrokeStyle, closed: bool, out: &mut Triangles) {
    let (Some(&first), Some(&last)) = (points.first(), points.last()) else {
        return;
    };
    let mut alignment = f64::from(style.alignment);
    if alignment != 0.5 {
        alignment = ((alignment - 0.5) * orientation(points)) + 0.5;
    }

    let mut points = points;
    let mut middle = [0.0; 2];
    if closed {
        if is_near(first, last) {
            points = &points[..points.len() - 1];
        }
        let last = points.last().copied().unwrap_or([f64::NAN; 2]);
        middle = [0, 1].map(|axis| (first[axis] + last[axis]) * 0.5);
    }
    // A closed line starts and ends in the middle of an edge.
    let count = points.len() + if closed { 2 } else { 0 };
    let at = |index: usize| {
        let index = if closed { index.wrapping_sub(1) } else { index };
        points.get(index).copied().unwrap_or(middle)
    };

    let half_width = f64::from(style.width) / 2.0;
    let half_width_squared = half_width * half_width;
    let miter_limit = f64::from(style.miter_limit);
    let miter_limit_squared = miter_limit * miter_limit;
    let inner_weight = (1.0 - alignment) * 2.0;
    let outer_weight = alignment * 2.0;
    let corner = |at: Vertex| Corner {
        at,
        inner_weight,
        outer_weight,
    };

    out.positions.reserve(count * 2);
    out.indices.reserve(count * 6);
    let mut strip = Strip {
        out,
        count: 0,
        last: [[0.0; 2]; 2],
    };

    let mut previous = at(0);
    let mut current = if count > 1 { at(1) } else { [f64::NAN; 2] };
    let mut n0 = normal(previous, current, half_width);
    let start = corner(previous);
    if !closed {
        match style.cap {
            LineCap::Butt => {}
            LineCap::Round => {
                strip.arc(start.middle(n0), start.inner(n0), start.outer(n0), true);
            }
            LineCap::Square => strip.cap_square(&start, n0, true),
        }
    }
    let [x, y] = start.inner(n0);
    strip.push(x, y);
    let [x, y] = start.outer(n0);
    strip.push(x, y);

    for index in 1..count.saturating_sub(1) {
        // Round joins can have thousands of vertices each.
        if strip.out.is_full() {
            break;
        }
        let next = at(index + 1);
        let n1 = normal(current, next, half_width);
        join(
            &mut strip,
            &corner(current),
            [previous, next],
            [n0, n1],
            &Join {
                kind: style.join,
                half_width_squared,
                miter_limit_squared,
            },
        );
        previous = current;
        current = next;
        n0 = n1;
    }

    let end = corner(if count > 1 { current } else { previous });
    let [x, y] = end.inner(n0);
    strip.push(x, y);
    let [x, y] = end.outer(n0);
    strip.push(x, y);
    if !closed {
        match style.cap {
            LineCap::Butt => {}
            LineCap::Round => strip.arc(end.middle(n0), end.inner(n0), end.outer(n0), false),
            LineCap::Square => strip.cap_square(&end, n0, false),
        }
    }
}

fn is_near(a: Vertex, b: Vertex) -> bool {
    (a[0] - b[0]).abs() < CLOSED_DISTANCE && (a[1] - b[1]).abs() < CLOSED_DISTANCE
}

struct Join {
    kind: LineJoin,
    half_width_squared: f64,
    miter_limit_squared: f64,
}

fn join(
    strip: &mut Strip<'_>,
    corner: &Corner,
    [[x0, y0], [x2, y2]]: [Vertex; 2],
    [n0, n1]: [Vertex; 2],
    join: &Join,
) {
    let pair = |strip: &mut Strip<'_>, [a, b]: [Vertex; 2]| {
        strip.push(a[0], a[1]);
        strip.push(b[0], b[1]);
    };
    let [x1, y1] = corner.at;
    let (dx0, dy0) = (x1 - x0, y0 - y1);
    let (dx1, dy1) = (x1 - x2, y2 - y1);
    // Positive if the angle between the segments is below 90 degrees
    let dot = (dx0 * dx1) + (dy0 * dy1);
    let cross = (dy0 * dx1) - (dy1 * dx0);
    let clockwise = cross < 0.0;
    let before = [corner.inner(n0), corner.outer(n0)];
    let after = [corner.inner(n1), corner.outer(n1)];

    // The segments are nearly parallel.
    if cross.abs() < 0.001 * dot.abs() {
        pair(strip, before);
        // The line turns back.
        if dot >= 0.0 {
            if join.kind == LineJoin::Round {
                strip.arc([x1, y1], before[0], after[0], false);
            }
            let [nx, ny] = n1;
            let swapped = [
                [
                    x1 - (nx * corner.outer_weight),
                    y1 - (ny * corner.outer_weight),
                ],
                [
                    x1 + (nx * corner.inner_weight),
                    y1 + (ny * corner.inner_weight),
                ],
            ];
            pair(strip, swapped);
        }
        return;
    }

    // The point where the edges meet, relative to the corner
    let c1 = ((-n0[0] + x0) * (-n0[1] + y1)) - ((-n0[0] + x1) * (-n0[1] + y0));
    let c2 = ((-n1[0] + x2) * (-n1[1] + y1)) - ((-n1[0] + x1) * (-n1[1] + y2));
    let px = (((dx0 * c2) - (dx1 * c1)) / cross) - x1;
    let py = (((dy1 * c1) - (dy0 * c2)) / cross) - y1;
    let distance_squared = (px * px) + (py * py);
    let inner = [
        x1 + (px * corner.inner_weight),
        y1 + (py * corner.inner_weight),
    ];
    let outer = [
        x1 - (px * corner.outer_weight),
        y1 - (py * corner.outer_weight),
    ];

    // If the inside point is too far away, it would be a spike.
    let shorter_squared = ((dx0 * dx0) + (dy0 * dy0)).min((dx1 * dx1) + (dy1 * dy1));
    let inside_weight = if clockwise {
        corner.inner_weight
    } else {
        corner.outer_weight
    };
    let limit = shorter_squared + (inside_weight * inside_weight * join.half_width_squared);
    let miter = distance_squared / join.half_width_squared;

    // Goes around the corner on the outside.
    let turn = |strip: &mut Strip<'_>| {
        let side = usize::from(clockwise);
        strip.arc([x1, y1], before[side], after[side], clockwise);
    };
    if distance_squared <= limit {
        let [before, after] = if clockwise {
            [[inner, before[1]], [inner, after[1]]]
        } else {
            [[before[0], outer], [after[0], outer]]
        };
        if join.kind == LineJoin::Bevel || miter > join.miter_limit_squared {
            pair(strip, before);
            pair(strip, after);
        } else if join.kind == LineJoin::Round {
            pair(strip, before);
            turn(strip);
            pair(strip, after);
        } else {
            pair(strip, [inner, outer]);
        }
    } else {
        pair(strip, before);
        if join.kind == LineJoin::Round {
            turn(strip);
        } else if join.kind == LineJoin::Miter && miter <= join.miter_limit_squared {
            pair(strip, if clockwise { [outer; 2] } else { [inner; 2] });
        }
        pair(strip, after);
    }
}

/// Adds the lines that connect `points`, one pixel wide at every scale.
pub(super) fn pixel_line(points: &[Vertex], closed: bool, out: &mut Triangles) {
    let (Some(&first), Some(&last)) = (points.first(), points.last()) else {
        return;
    };
    let start = out.next_index();
    let count = points.len() as u32;
    let narrow = |point: &Vertex| point.map(|value| value as f32);
    out.positions.extend(points.iter().map(narrow));
    for index in start..start + count - 1 {
        out.indices.extend([index, index + 1]);
    }
    if closed || is_near(first, last) {
        out.indices.extend([start + count - 1, start]);
    }
}

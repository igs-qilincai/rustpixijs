//! Divides areas into trapezoids by a fill rule, also if their outlines cross.

use crate::graphics::affine::Vertex;

/// How often edges are looked at before giving up. Reached by thousands of edges that are next to each other.
const MOST_VISITS: usize = 1 << 25;
/// Crossings that are closer to each other are not told apart, in pixels.
const SMALLEST_STEP: f64 = 1.0e-3;

struct Edge {
    top: Vertex,
    bottom: Vertex,
    slope: f64,
    /// 1 if the outline goes down here, -1 if it goes up
    winding: i32,
}

impl Edge {
    fn x(&self, y: f64) -> f64 {
        if y >= self.bottom[1] {
            self.bottom[0]
        } else {
            self.top[0] + ((y - self.top[1]) * self.slope)
        }
    }
}

/// An area between two edges that goes on downwards.
#[derive(Clone, Copy)]
struct Span {
    left: usize,
    right: usize,
    top: f64,
}

/// The filled areas as polygons with 3 or 4 corners that do not overlap. `None` if there are too many edges.
pub(super) fn areas<'a>(
    outlines: impl Iterator<Item = &'a [Vertex]>,
    is_evenodd: bool,
) -> Option<Vec<Vec<Vertex>>> {
    let mut edges = Vec::new();
    let mut heights = Vec::new();
    for points in outlines {
        let ends = points.iter().skip(1).chain(points.first());
        for (a, b) in points.iter().zip(ends) {
            heights.push(a[1]);
            let (top, bottom, winding) = if a[1] < b[1] {
                (*a, *b, 1)
            } else {
                (*b, *a, -1)
            };
            if top[1] < bottom[1] {
                edges.push(Edge {
                    top,
                    bottom,
                    slope: (bottom[0] - top[0]) / (bottom[1] - top[1]),
                    winding,
                });
            }
        }
    }
    edges.sort_by(|a, b| a.top[1].total_cmp(&b.top[1]));
    heights.sort_by(f64::total_cmp);
    heights.dedup();

    let mut areas = Vec::new();
    let mut spans: Vec<Span> = Vec::new();
    let mut next_spans = Vec::new();
    // The edges at the current height with their place in the middle of the current strip
    let mut active: Vec<(f64, usize)> = Vec::new();
    let mut next_edge = 0;
    let mut visits = 0;
    for ends in heights.windows(2) {
        let (mut y, end) = (ends[0], ends[1]);
        active.retain(|(_, edge)| edges[*edge].bottom[1] > y);
        while edges.get(next_edge).is_some_and(|edge| edge.top[1] <= y) {
            active.push((0.0, next_edge));
            next_edge += 1;
        }
        while y < end {
            visits += active.len();
            if visits > MOST_VISITS {
                return None;
            }
            // The strip ends where edges cross. Those that change places first are next to each other.
            let place = |active: &mut Vec<(f64, usize)>, y: f64| {
                for (x, edge) in active.iter_mut() {
                    *x = edges[*edge].x(y);
                }
                active.sort_by(|a, b| a.0.total_cmp(&b.0));
            };
            let smallest = f64::min(SMALLEST_STEP, end - y);
            place(&mut active, y + (smallest / 2.0));
            let mut bottom = end;
            for pair in active.windows(2) {
                let [a, b] = [pair[0].1, pair[1].1].map(|edge| &edges[edge]);
                if a.x(bottom) > b.x(bottom) {
                    let crossing = y + ((b.x(y) - a.x(y)) / (a.slope - b.slope));
                    bottom = f64::min(bottom, f64::max(crossing, y + smallest));
                }
            }
            place(&mut active, f64::midpoint(y, bottom));

            next_spans.clear();
            let mut winding = 0;
            let mut left = None;
            // Where to look for the same area in the strip above
            let mut above = 0;
            for (_, index) in &active {
                winding += edges[*index].winding;
                let is_filled = if is_evenodd {
                    winding % 2 != 0
                } else {
                    winding != 0
                };
                match (left, is_filled) {
                    (None, true) => left = Some(*index),
                    (Some(start), false) => {
                        left = None;
                        let is_same = |span: &Span| span.left == start && span.right == *index;
                        let found = spans[above..].iter().position(is_same);
                        let top = found.map_or(y, |offset| {
                            above += offset + 1;
                            let top = spans[above - 1].top;
                            // Marks it as continued.
                            spans[above - 1].top = f64::INFINITY;
                            top
                        });
                        visits += found.unwrap_or(spans.len() - above);
                        next_spans.push(Span {
                            left: start,
                            right: *index,
                            top,
                        });
                    }
                    _ => {}
                }
            }
            finish(&edges, &spans, y, &mut areas);
            std::mem::swap(&mut spans, &mut next_spans);
            y = bottom;
        }
    }
    if let Some(end) = heights.last() {
        finish(&edges, &spans, *end, &mut areas);
    }
    Some(areas)
}

/// Adds the areas that end at `bottom`.
fn finish(edges: &[Edge], spans: &[Span], bottom: f64, areas: &mut Vec<Vec<Vertex>>) {
    for span in spans.iter().filter(|span| span.top < bottom) {
        let (left, right) = (&edges[span.left], &edges[span.right]);
        let mut corners = vec![
            [left.x(span.top), span.top],
            [right.x(span.top), span.top],
            [right.x(bottom), bottom],
            [left.x(bottom), bottom],
        ];
        corners.dedup();
        if corners.first() == corners.last() {
            corners.pop();
        }
        if corners.len() > 2 {
            areas.push(corners);
        }
    }
}

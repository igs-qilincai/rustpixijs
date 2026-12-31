//! Keeps polygons that cross themselves or have very many points from stopping the application.
//!
//! Earcut is fast as long as it finds ears. Where edges cross, it can run out of them, and then compares all pairs of
//! points with all edges to divide the rest. A few thousand points can take minutes like that.

use crate::graphics::affine::Vertex;

/// What all polygons of a drawing may take together, which was measured to be less than ten seconds without holes. With
/// many holes, it was up to 72 seconds in the worst case that was found, while most of them take less than one.
const MOST_EFFORT: f64 = (1_u64 << 40) as f64;
/// For comparing two edges
const PAIR_EFFORT: f64 = 1024.0;
/// For each hole and point, because the way from a hole to the outline is searched among all points, once by `Holes` and
/// once by earcut
const HOLE_EFFORT: f64 = 2048.0;
/// For each pair of points of a polygon without crossings, because there can be many points near each ear
const SIMPLE_EFFORT: f64 = 64.0;
/// For each pair of points as soon as there is a crossing, which can leave half of the points without an ear
const CROSSED_EFFORT: f64 = 128.0;
/// For each pair of points and each crossing. The ways to a hole and back count like one each, because those to many
/// holes can be so close to each other that there are no ears either.
const CROSSING_EFFORT: f64 = 4.0;
/// Polygons with fewer points are divided faster than checked.
const SMALL: usize = 64;

/// An edge as a box, whose first axis is the one that the edges are sorted by.
#[derive(Clone, Copy)]
struct Edge {
    low: Vertex,
    high: Vertex,
    /// Indices of points
    ends: [u32; 2],
    /// Its place in `Effort::crossings`
    index: u32,
}

pub(super) struct Effort {
    left: f64,
    has_warned: bool,
    edges: Vec<Edge>,
    active: Vec<Edge>,
    crossings: Vec<u32>,
}

impl Default for Effort {
    fn default() -> Self {
        Self {
            left: MOST_EFFORT,
            has_warned: false,
            edges: Vec::new(),
            active: Vec::new(),
            crossings: Vec::new(),
        }
    }
}

impl Effort {
    /// Has to be called for every drawing.
    pub fn reset(&mut self) {
        self.left = MOST_EFFORT;
        self.has_warned = false;
    }

    /// Whether there is enough effort left to divide a polygon, which is then used up.
    pub fn allows(&mut self, points: &[Vertex], holes: &[u32]) -> bool {
        if points.len() <= SMALL {
            return true;
        }
        let count = points.len() as f64;
        let effort = HOLE_EFFORT * count * holes.len() as f64;
        let is_allowed = effort <= self.left && {
            self.left -= effort;
            self.use_crossings(points, holes, count * count)
        };
        if !is_allowed && !self.has_warned {
            self.has_warned = true;
            log::warn!("a polygon with too many points or crossings was left out");
        }
        is_allowed
    }

    /// Finds the pairs of edges that cross or touch each other. Returns `false` if they need more than what is left.
    fn use_crossings(&mut self, points: &[Vertex], holes: &[u32], effort: f64) -> bool {
        let unknown = self.collect_edges(points, holes) + 2 * holes.len() as u32;
        self.crossings.clear();
        self.crossings.resize(self.edges.len(), 0);
        self.active.clear();
        let (mut pairs, mut most) = (0_u32, 0);
        // A single edge that crosses many others is no problem. Charts often end with one along their base line.
        let needed = |pairs: u32, most: u32| {
            effort
                * match pairs + unknown {
                    0 => SIMPLE_EFFORT,
                    all => CROSSED_EFFORT + CROSSING_EFFORT * f64::from(all - most),
                }
        };
        for edge in &self.edges {
            self.left -= PAIR_EFFORT * self.active.len() as f64;
            self.active.retain(|other| {
                if other.high[0] < edge.low[0] {
                    return false;
                }
                if other.low[1] <= edge.high[1]
                    && edge.low[1] <= other.high[1]
                    && are_crossing(points, edge.ends, other.ends)
                {
                    pairs += 1;
                    for index in [edge.index, other.index] {
                        let crossings = &mut self.crossings[index as usize];
                        *crossings += 1;
                        most = most.max(*crossings);
                    }
                }
                true
            });
            self.active.push(*edge);
            if needed(pairs, most) > self.left {
                return false;
            }
        }
        let needed = needed(pairs, most);
        let is_allowed = needed <= self.left;
        if is_allowed {
            self.left -= needed;
        }
        is_allowed
    }

    /// Sorts the edges along the axis on which fewer of them are beside each other. Returns how many have no place.
    fn collect_edges(&mut self, points: &[Vertex], holes: &[u32]) -> u32 {
        self.edges.clear();
        let mut unknown = 0;
        let mut low = [f64::INFINITY; 2];
        let mut high = [f64::NEG_INFINITY; 2];
        let mut lengths = [0.0; 2];
        for index in 0..=holes.len() {
            let boundary = |index: usize| holes.get(index).copied();
            let start = index.checked_sub(1).and_then(boundary).unwrap_or(0);
            let mut end = boundary(index).unwrap_or(points.len() as u32);
            if end <= start {
                continue;
            }
            while end > start + 1 && points[end as usize - 1] == points[start as usize] {
                end -= 1;
            }
            let mut from = start;
            for to in (start + 1..end).chain([start]) {
                let [a, b] = [from, to].map(|index| points[index as usize]);
                if a == b {
                    continue;
                }
                let ends = [from, to];
                from = to;
                if !a.iter().chain(&b).all(|value| value.is_finite()) {
                    unknown += 1;
                    continue;
                }
                let edge = Edge {
                    low: [a[0].min(b[0]), a[1].min(b[1])],
                    high: [a[0].max(b[0]), a[1].max(b[1])],
                    ends,
                    index: self.edges.len() as u32,
                };
                for axis in 0..2 {
                    low[axis] = low[axis].min(edge.low[axis]);
                    high[axis] = high[axis].max(edge.high[axis]);
                    lengths[axis] += edge.high[axis] - edge.low[axis];
                }
                self.edges.push(edge);
            }
        }
        if lengths[1] * (high[0] - low[0]) < lengths[0] * (high[1] - low[1]) {
            for Edge { low, high, .. } in &mut self.edges {
                low.swap(0, 1);
                high.swap(0, 1);
            }
        }
        self.edges
            .sort_unstable_by(|a, b| a.low[0].total_cmp(&b.low[0]));
        unknown
    }
}

fn are_crossing(points: &[Vertex], [a, b]: [u32; 2], [c, d]: [u32; 2]) -> bool {
    if a == d || b == c {
        return false;
    }
    let [a, b, c, d] = [a, b, c, d].map(|index| points[index as usize]);
    let side = |a: Vertex, b: Vertex, c: Vertex| {
        ((b[0] - a[0]) * (c[1] - a[1])) - ((b[1] - a[1]) * (c[0] - a[0]))
    };
    side(a, b, c) * side(a, b, d) <= 0.0 && side(c, d, a) * side(c, d, b) <= 0.0
}

#[cfg(test)]
mod tests {
    use std::f64::consts::TAU;

    use super::*;

    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test as test;

    fn effort(points: &[Vertex], holes: &[u32]) -> Option<f64> {
        let mut effort = Effort::default();
        effort
            .allows(points, holes)
            .then_some(MOST_EFFORT - effort.left)
    }

    /// Goes around the center `turns` times with a distance that depends on the angle.
    fn curve(count: u32, turns: f64, distance: impl Fn(f64) -> f64) -> Vec<Vertex> {
        let points = (0..count).map(|index| {
            let angle = f64::from(index) / f64::from(count) * turns * TAU;
            let (sin, cos) = angle.sin_cos();
            [cos * distance(angle), sin * distance(angle)]
        });
        points.collect()
    }

    #[test]
    fn usual_drawings_are_allowed() {
        assert!(effort(&curve(100_000, 1.0, |_| 100.0), &[]).is_some());
        assert!(
            effort(
                &curve(100_000, 1.0, |angle| 100.0 + (angle * 50.0).sin()),
                &[]
            )
            .is_some()
        );
        // A chart whose base line crosses most of the others
        let mut chart = curve(80_000, 1.0, |_| 100.0);
        for (index, point) in chart.iter_mut().enumerate() {
            *point = [index as f64, (index as f64 * 0.7).sin() * 100.0];
        }
        assert!(effort(&chart, &[]).is_some());
        // As a scribble that is filled
        assert!(
            effort(
                &curve(1000, 10.0, |angle| (angle * 0.37).sin() * 100.0),
                &[]
            )
            .is_some()
        );
    }

    #[test]
    fn only_some_crossings_are_allowed() {
        // Every edge of this star crosses all others.
        let star = |count: u32| curve(count, f64::from(count / 2), |_| 100.0);
        assert_eq!(
            effort(&star(65), &[]).map(f64::log2).map(f64::floor),
            Some(25.0)
        );
        assert_eq!(effort(&star(2001), &[]), None);
        assert_eq!(effort(&curve(200_000, 1.0, |_| 100.0), &[]), None);
    }

    #[test]
    fn a_point_that_closes_the_polygon_again_is_no_crossing() {
        let mut points = curve(100, 1.0, |_| 100.0);
        let expected = effort(&points, &[]);
        points.push(points[0]);
        points.insert(50, points[50]);
        points.insert(0, points[0]);
        let least = SIMPLE_EFFORT * points.len().pow(2) as f64;
        assert!(expected.is_some());
        assert!(effort(&points, &[]).is_some_and(|effort| effort < least * 2.0));
    }

    #[test]
    fn points_without_a_place_count_as_crossings() {
        for value in [f64::NAN, f64::INFINITY] {
            let points = |count: u32| -> Vec<_> {
                (0..count).map(|index| [value, f64::from(index)]).collect()
            };
            assert!(effort(&points(1000), &[]).is_some());
            assert_eq!(effort(&points(20_000), &[]), None);
        }
    }

    #[test]
    fn holes_are_allowed_as_long_as_there_are_not_too_many() {
        let squares = |count: u32| {
            let corners = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
            let outer = corners.map(|corner| corner.map(|value| (value * 2.0 - 1.0) * 1.0e6));
            let mut points = outer.to_vec();
            for index in 0..count {
                let [x, y] = [index % 200, index / 200].map(|value| f64::from(value) * 2.0);
                points.extend(corners.map(|corner| [x + corner[0], y + corner[1]]));
            }
            let holes: Vec<_> = (1..=count).map(|index| index * 4).collect();
            effort(&points, &holes).is_some()
        };
        assert!(squares(2000));
        assert!(!squares(3000));
    }

    /// Earcut can take more than a minute for these.
    #[test]
    fn many_points_and_holes_together_are_not_allowed() {
        let rings = |outline: u32, count: u32, size: u32| {
            let mut points = curve(outline, 1.0, |_| 100.0);
            let mut holes = Vec::new();
            for index in 0..count {
                holes.push(points.len() as u32);
                let hole = curve(size, 1.0, |_| 0.1);
                points.extend(hole.iter().map(|[x, y]| [x + f64::from(index) * 0.25, *y]));
            }
            effort(&points, &holes).is_some()
        };
        assert!(rings(30_000, 100, 5));
        assert!(rings(1000, 100, 200));
        assert!(!rings(1000, 250, 200));
    }

    #[test]
    fn the_effort_is_shared_by_all_polygons_of_a_drawing() {
        let points = curve(50_000, 1.0, |_| 100.0);
        let mut effort = Effort::default();
        let count = std::iter::from_fn(|| effort.allows(&points, &[]).then_some(())).count();
        assert_eq!(count, 6);
        assert!(effort.has_warned);
        // Small ones are always allowed.
        assert!(effort.allows(&points[..64], &[]));
        effort.reset();
        assert!(effort.allows(&points, &[]));
    }
}

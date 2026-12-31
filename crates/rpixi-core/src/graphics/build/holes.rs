// Ported from earcut v3.0.2 src/earcut.js (ISC, see THIRD_PARTY_NOTICES.md), as far as holes are concerned.

//! Finds the polygons whose holes keep earcut from ending, and cuts out these holes in another way.
//!
//! Earcut connects one hole after the other with the outline until a single ring is left. After each of them, it
//! removes points that are in line with their neighbors. That can include the point where the hole was connected, but
//! earcut goes on from there nevertheless. Mostly this has no effect, but it can also break the ring, so that earcut
//! never comes back to where it started. Small whole numbers are enough for that.

use std::cmp::Ordering;

use crate::graphics::affine::Vertex;

/// The standard library sorts up to so many by insertion, which works in any order.
const FEW: usize = 20;

struct Node {
    point: Vertex,
    /// Into the points of the polygon
    index: u32,
    /// Indices of nodes
    previous: u32,
    next: u32,
    /// A hole that is only a point, which is never removed
    is_single: bool,
}

/// Where a hole is connected, and what holes are sorted by
struct Hole {
    node: u32,
    point: Vertex,
    slope: f64,
}

impl Hole {
    /// In the order of earcut, which takes those for equal that cannot be compared.
    fn compare(&self, other: &Self) -> Option<Ordering> {
        for (own, other) in self.point.iter().zip(&other.point) {
            let order = own.partial_cmp(other)?;
            if order.is_ne() {
                return Some(order);
            }
        }
        self.slope.partial_cmp(&other.slope)
    }
}

#[derive(Default)]
pub(super) struct Holes {
    nodes: Vec<Node>,
    queue: Vec<Hole>,
}

impl Holes {
    /// Whether earcut can divide a polygon with these holes.
    pub fn are_safe(&mut self, points: &[Vertex], holes: &[u32]) -> bool {
        let Some(outline) = self.collect(points, holes) else {
            return true;
        };
        // More of them are sorted in a way that can panic if some cannot be compared.
        let have_order = self.queue.len() <= FEW
            || self
                .queue
                .is_sorted_by(|a, b| a.compare(b).is_some_and(Ordering::is_le));
        have_order && self.connect_all(outline, false).is_some()
    }

    /// Connects all holes with the outline. Returns the indices of the points of the ring that is left.
    pub fn connected(&mut self, points: &[Vertex], holes: &[u32]) -> impl Iterator<Item = u32> {
        let outline = self.collect(points, holes);
        let start = outline.and_then(|outline| self.connect_all(outline, true));
        // If more is cut out than there is, earcut would take the holes for the outline.
        let start = start.filter(|start| {
            let ring = self.ring(*start).map(|node| self.point(node));
            signed_area(ring) >= 0.0
        });
        let nodes = start.into_iter().flat_map(|start| self.ring(start));
        nodes.map(|node| self.nodes[node as usize].index)
    }

    /// Returns a node of the outline, or `None` if earcut leaves out the polygon.
    fn collect(&mut self, points: &[Vertex], holes: &[u32]) -> Option<u32> {
        self.nodes.clear();
        self.queue.clear();
        let mut starts = holes.iter().map(|start| *start as usize);
        let mut start = starts.next()?;
        let outline = self.add_ring(points, 0..start, true)?;
        let Node { previous, next, .. } = self.nodes[outline as usize];
        if previous == next {
            return None;
        }
        for end in starts.chain([points.len()]) {
            if let Some(ring) = self.add_ring(points, start..end, false) {
                self.nodes[ring as usize].is_single = self.next(ring) == ring;
                let node = self.leftmost(ring);
                let (point, next) = (self.point(node), self.point(self.next(node)));
                let slope = (next[1] - point[1]) / (next[0] - point[0]);
                // Without the sign of zeros, `total_cmp` has the order of earcut.
                self.queue.push(Hole {
                    node,
                    point: point.map(|value| value + 0.0),
                    slope: slope + 0.0,
                });
            }
            start = end;
        }
        if self.queue.len() <= FEW {
            self.queue
                .sort_by(|a, b| a.compare(b).unwrap_or(Ordering::Equal));
        } else {
            self.queue.sort_by(|a, b| {
                let by_axis = |axis: usize| a.point[axis].total_cmp(&b.point[axis]);
                let by_slope = || a.slope.total_cmp(&b.slope);
                by_axis(0).then_with(|| by_axis(1)).then_with(by_slope)
            });
        }
        Some(outline)
    }

    /// Returns a node of the ring that is left. If it would not end or break the ring, returns `None`, or avoids that
    /// if `is_careful`.
    fn connect_all(&mut self, outline: u32, is_careful: bool) -> Option<u32> {
        let mut start = outline;
        for index in 0..self.queue.len() {
            let hole = self.queue[index].node;
            let Some(bridge) = self.find_bridge(hole, start) else {
                continue;
            };
            let reverse = self.connect(bridge, hole);
            let rest = self.remove_points(reverse, self.next(reverse))?;
            let Node { previous, next, .. } = self.nodes[bridge as usize];
            let is_removed =
                self.next(previous) != bridge || self.nodes[next as usize].previous != bridge;
            if is_removed && is_careful {
                start = rest;
                continue;
            }
            start = self.remove_points(bridge, next)?;
            if is_removed && !self.is_closed(start) {
                return None;
            }
        }
        Some(start)
    }

    fn next(&self, node: u32) -> u32 {
        self.nodes[node as usize].next
    }

    fn point(&self, node: u32) -> Vertex {
        self.nodes[node as usize].point
    }

    /// All nodes from `start` until it comes again
    fn ring(&self, start: u32) -> impl Iterator<Item = u32> + Clone {
        let following = move |node: &u32| Some(self.next(*node)).filter(|next| *next != start);
        std::iter::successors(Some(start), following)
    }

    fn is_closed(&self, start: u32) -> bool {
        let mut nodes = self.ring(start).take(self.nodes.len() + 1);
        let mut count = 0;
        let are_linked = nodes.all(|node| {
            count += 1;
            self.nodes[self.next(node) as usize].previous == node
        });
        are_linked && count <= self.nodes.len()
    }

    /// Returns a node of the new ring.
    fn add_ring(
        &mut self,
        points: &[Vertex],
        range: std::ops::Range<usize>,
        is_outline: bool,
    ) -> Option<u32> {
        let ring = &points[range.clone()];
        if ring.is_empty() {
            return None;
        }
        let first = self.nodes.len() as u32;
        let end = first + ring.len() as u32;
        let mut push = |(point, index): (&Vertex, usize)| {
            let node = self.nodes.len() as u32;
            self.nodes.push(Node {
                point: *point,
                index: index as u32,
                previous: if node == first { end - 1 } else { node - 1 },
                next: if node == end - 1 { first } else { node + 1 },
                is_single: false,
            });
        };
        if is_outline == (signed_area(ring.iter().copied()) > 0.0) {
            ring.iter().zip(range).for_each(&mut push);
        } else {
            ring.iter().zip(range).rev().for_each(&mut push);
        }
        if self.point(end - 1) == self.point(first) {
            self.remove(end - 1);
            return Some(first);
        }
        Some(end - 1)
    }

    fn leftmost(&self, start: u32) -> u32 {
        self.ring(start).fold(start, |leftmost, node| {
            let ([x, y], [least_x, least_y]) = (self.point(node), self.point(leftmost));
            if x < least_x || (x == least_x && y < least_y) {
                node
            } else {
                leftmost
            }
        })
    }

    fn remove(&mut self, node: u32) {
        let Node { previous, next, .. } = self.nodes[node as usize];
        self.nodes[previous as usize].next = next;
        self.nodes[next as usize].previous = previous;
    }

    /// Removes the points from `start` to `end` that are in line with their neighbors. Goes on around the ring as soon
    /// as there is one. Returns `None` if that would not end.
    fn remove_points(&mut self, start: u32, end: u32) -> Option<u32> {
        let (mut node, mut end) = (start, end);
        let (mut removed, mut kept) = (0, 0);
        while removed.max(kept) <= self.nodes.len() {
            let Node {
                point,
                previous,
                next,
                is_single,
                ..
            } = self.nodes[node as usize];
            let next_point = self.point(next);
            if !is_single
                && (point == next_point || area(self.point(previous), point, next_point) == 0.0)
            {
                self.remove(node);
                (node, end) = (previous, previous);
                if node == next {
                    return Some(end);
                }
                (removed, kept) = (removed + 1, 0);
            } else {
                node = next;
                if node == end {
                    return Some(end);
                }
                kept += 1;
            }
        }
        None
    }

    /// Finds the point of the outline that can be connected with a hole.
    fn find_bridge(&self, hole: u32, outline: u32) -> Option<u32> {
        let [x, y] = self.point(hole);
        let mut nearest = f64::NEG_INFINITY;
        let mut bridge = None;
        if self.point(outline) == [x, y] {
            return Some(outline);
        }
        for node in self.ring(outline) {
            let next = self.next(node);
            let ([x1, y1], [x2, y2]) = (self.point(node), self.point(next));
            if [x2, y2] == [x, y] {
                return Some(next);
            }
            if y <= y1 && y >= y2 && y2 != y1 {
                let edge = x1 + ((y - y1) * (x2 - x1) / (y2 - y1));
                if edge <= x && edge > nearest {
                    nearest = edge;
                    bridge = Some(if x1 < x2 { node } else { next });
                    if edge == x {
                        return bridge;
                    }
                }
            }
        }

        // Points between the hole and the edge are in the way. The one with the smallest angle is connected instead.
        let mut bridge = bridge?;
        let corner = self.point(bridge);
        let triangle = if y < corner[1] {
            [[x, y], corner, [nearest, y]]
        } else {
            [[nearest, y], corner, [x, y]]
        };
        let mut least = f64::INFINITY;
        for node in self.ring(bridge) {
            let point = self.point(node);
            if point[0] < x && point[0] >= corner[0] && is_inside(triangle, point) {
                let tangent = (y - point[1]).abs() / (x - point[0]);
                if self.is_locally_inside(node, hole)
                    && (tangent < least
                        || tangent == least && self.is_nearer(node, bridge, point[0]))
                {
                    bridge = node;
                    least = tangent;
                }
            }
        }
        Some(bridge)
    }

    /// Whether to connect `node` instead of `other`, which is in the same direction.
    fn is_nearer(&self, node: u32, other: u32, x: f64) -> bool {
        let point = self.point(other);
        match x.partial_cmp(&point[0]) {
            Some(Ordering::Greater) => true,
            Some(Ordering::Equal) => {
                let neighbors = |node: u32| {
                    let Node { previous, next, .. } = self.nodes[node as usize];
                    [previous, next].map(|node| self.point(node))
                };
                let ([previous, next], [other_previous, other_next]) =
                    (neighbors(node), neighbors(other));
                area(other_previous, point, previous) < 0.0 && area(next, point, other_next) < 0.0
            }
            _ => false,
        }
    }

    fn is_locally_inside(&self, node: u32, other: u32) -> bool {
        let Node {
            point,
            previous,
            next,
            ..
        } = self.nodes[node as usize];
        let [previous, next, other] = [previous, next, other].map(|node| self.point(node));
        if area(previous, point, next) < 0.0 {
            area(point, other, next) >= 0.0 && area(point, previous, other) >= 0.0
        } else {
            area(point, other, previous) < 0.0 || area(point, next, other) < 0.0
        }
    }

    /// Adds a way from `bridge` to `hole` and back. Returns the start of the way back.
    fn connect(&mut self, bridge: u32, hole: u32) -> u32 {
        let copy = self.nodes.len() as u32;
        let reverse = copy + 1;
        let Node {
            point, index, next, ..
        } = self.nodes[bridge as usize];
        let after = Node {
            point,
            index,
            previous: reverse,
            next,
            is_single: false,
        };
        self.nodes[bridge as usize].next = hole;
        let Node {
            point,
            index,
            previous,
            ..
        } = self.nodes[hole as usize];
        let before = Node {
            point,
            index,
            previous,
            next: copy,
            is_single: false,
        };
        self.nodes[hole as usize].previous = bridge;
        self.nodes[next as usize].previous = copy;
        self.nodes[previous as usize].next = reverse;
        self.nodes.extend([after, before]);
        reverse
    }
}

/// Of a ring, twice
fn signed_area(points: impl Iterator<Item = Vertex> + Clone) -> f64 {
    let Some(mut last) = points.clone().last() else {
        return 0.0;
    };
    let areas = points.map(|point| {
        let area = (last[0] - point[0]) * (point[1] + last[1]);
        last = point;
        area
    });
    areas.sum()
}

/// Of a triangle, twice and with a sign
fn area(a: Vertex, b: Vertex, c: Vertex) -> f64 {
    ((b[1] - a[1]) * (c[0] - b[0])) - ((b[0] - a[0]) * (c[1] - b[1]))
}

fn is_inside([a, b, c]: [Vertex; 3], [x, y]: Vertex) -> bool {
    (c[0] - x) * (a[1] - y) >= (a[0] - x) * (c[1] - y)
        && (a[0] - x) * (b[1] - y) >= (b[0] - x) * (a[1] - y)
        && (b[0] - x) * (c[1] - y) >= (c[0] - x) * (b[1] - y)
}

#[cfg(test)]
mod tests {
    use earcut::Earcut;

    use super::*;

    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test as test;

    /// The area of all triangles, twice
    fn triangle_area(points: &[Vertex], holes: &[u32]) -> f64 {
        let mut indices = Vec::new();
        Earcut::new().earcut(points.iter().copied(), holes, &mut indices);
        let (triangles, _) = indices.as_chunks::<3>();
        let triangles = triangles.iter().map(|triangle| {
            let [a, b, c] = triangle.map(|index| points[index as usize]);
            area(a, b, c).abs()
        });
        triangles.sum()
    }

    fn connected_area(points: &[Vertex], holes: &[u32]) -> f64 {
        let mut merged = Holes::default();
        let ring = merged.connected(points, holes);
        let ring: Vec<_> = ring.map(|index| points[index as usize]).collect();
        triangle_area(&ring, &[])
    }

    #[test]
    fn usual_holes_are_safe_and_connected_like_those_of_earcut() {
        let mut points = vec![[0.0, 0.0], [70.0, 0.0], [70.0, 70.0], [0.0, 70.0]];
        let mut holes = Vec::new();
        for index in 0..9 {
            let [x, y] = [index % 3, index / 3].map(|cell| f64::from(cell * 20 + 10));
            // Some of them share a side with others, and they have both directions.
            let hole = [
                [x, y],
                [x + 10.0, y + 3.0],
                [x + 10.0, y + 10.0],
                [x, y + 7.0],
            ];
            holes.push(points.len() as u32);
            if index % 2 == 0 {
                points.extend(hole);
            } else {
                points.extend(hole.iter().rev());
            }
            assert!(Holes::default().are_safe(&points, &holes));
            let expected = 2.0 * (4900.0 - (70.0 * holes.len() as f64));
            assert_eq!(triangle_area(&points, &holes), expected);
            assert_eq!(connected_area(&points, &holes), expected);
        }
    }

    /// The areas are those of the outline without the holes, which are triangles.
    #[test]
    fn holes_are_not_connected_across_edges() {
        type Polygon<'a> = (&'a [[u32; 2]], &'a [u32], f64);
        let cases: [Polygon<'_>; 4] = [
            (
                &[[0, 5], [1, 4], [6, 6], [4, 0], [4, 2], [4, 3], [3, 3]],
                &[4],
                26.0,
            ),
            (
                &[
                    [2, 0],
                    [0, 6],
                    [7, 7],
                    [6, 1],
                    [5, 1],
                    [3, 2],
                    [2, 1],
                    [2, 6],
                    [4, 3],
                    [5, 6],
                ],
                &[4, 7],
                55.0,
            ),
            (
                &[
                    [0, 5],
                    [2, 0],
                    [7, 1],
                    [8, 5],
                    [3, 1],
                    [4, 1],
                    [6, 3],
                    [5, 4],
                    [4, 4],
                    [2, 2],
                    [1, 3],
                    [3, 4],
                    [2, 3],
                ],
                &[4, 7, 10],
                54.0,
            ),
            // Holes that touch each other and the outline
            (
                &[
                    [0, 0],
                    [4, 0],
                    [4, 4],
                    [0, 4],
                    [1, 1],
                    [3, 3],
                    [2, 0],
                    [2, 3],
                    [2, 0],
                    [4, 3],
                    [3, 4],
                    [4, 4],
                    [3, 0],
                ],
                &[4, 7, 10],
                18.0,
            ),
        ];
        for (points, holes, expected) in cases {
            let points: Vec<Vertex> = points.iter().map(|point| point.map(f64::from)).collect();
            assert!(Holes::default().are_safe(&points, holes));
            assert_eq!(triangle_area(&points, holes), expected);
            assert_eq!(connected_area(&points, holes), expected);
        }
    }

    /// Earcut goes around without finding another point to remove. As the outline crosses itself, more is cut out than
    /// there is.
    #[test]
    fn rings_without_a_way_back_are_not_safe() {
        let points = [
            [2, 0],
            [0, 4],
            [3, 0],
            [1, 4],
            [0, 3],
            [0, 2],
            [2, 2],
            [4, 0],
            [4, 1],
            [2, 3],
            [2, 3],
            [2, 3],
            [2, 3],
            [4, 2],
            [4, 2],
            [4, 2],
            [2, 2],
            [3, 2],
            [3, 3],
            [3, 0],
            [0, 3],
            [0, 4],
        ];
        let points = points.map(|point| point.map(f64::from));
        let holes = [8, 13, 18];
        assert!(!Holes::default().are_safe(&points, &holes));
        assert_eq!(connected_area(&points, &holes), 0.0);
    }

    #[test]
    fn polygons_without_an_outline_or_a_hole_are_safe() {
        let points = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 0.0]];
        for holes in [&[][..], &[0], &[1], &[2], &[4], &[4, 4]] {
            assert!(Holes::default().are_safe(&points, holes), "{holes:?}");
        }
    }

    #[test]
    fn earcut_never_ends_for_holes_that_are_not_safe() {
        let max = f64::from(f32::MAX);
        let (least, small) = (f64::from(f32::MIN_POSITIVE), f64::from(f32::EPSILON));
        let point = [small, -7.5];
        let cases: [(&[Vertex], &[u32], f64); 3] = [
            (
                &[
                    [0.0, 2.0],
                    [0.0, 1.0],
                    [2.0, 1.0],
                    [2.0, 0.0],
                    [1.0, 1.0],
                    [2.0, 2.0],
                    [1.0, 2.0],
                    [1.0, 2.0],
                    [1.0, 2.0],
                ],
                &[4, 6],
                2.0,
            ),
            (
                &[
                    [4.0, 0.0],
                    [4.0, 0.0],
                    [0.0, 3.0],
                    [4.0, 3.0],
                    [4.0, 0.0],
                    [1.0, 3.0],
                    [1.0, 3.0],
                    [3.0, 4.0],
                    [4.0, 0.0],
                ],
                &[3, 6, 8],
                0.0,
            ),
            (
                &[[max, max], point, [small, 1.0], [1.0, least], point],
                &[3],
                0.0,
            ),
        ];
        for (points, holes, expected) in cases {
            assert!(!Holes::default().are_safe(points, holes));
            assert_eq!(connected_area(points, holes), expected);
        }
    }

    /// Sorting these can panic.
    #[test]
    fn holes_that_start_at_the_same_point_have_no_order_without_a_direction() {
        let mut points = vec![[0.0, 0.0], [90.0, 0.0], [90.0, 90.0], [0.0, 90.0]];
        let mut holes = Vec::new();
        for index in 0..60 {
            let y = f64::from(index * 7 % 60);
            holes.push(points.len() as u32);
            points.extend([[50.0, 50.0], [60.0, y], [61.0, y]]);
        }
        assert!(Holes::default().are_safe(&points, &holes));
        for hole in holes.iter().step_by(3) {
            let start = *hole as usize;
            points[start + 1] = points[start];
        }
        assert!(!Holes::default().are_safe(&points, &holes));
        assert!(connected_area(&points, &holes) > 0.0);

        for hole in holes.iter().step_by(3) {
            let start = *hole as usize;
            points[start..start + 3].fill([f64::NAN; 2]);
        }
        assert!(!Holes::default().are_safe(&points, &holes));
        assert!(connected_area(&points, &holes) > 0.0);
    }

    /// About one of 8,000 of these is not safe. Without the check, this would not end.
    #[test]
    fn random_polygons_with_holes_can_be_divided() {
        let mut state = 1_u32;
        let mut number = |end: u32| {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (state >> 16) % end
        };
        let (mut merged, mut unsafe_count) = (Holes::default(), 0);
        let (mut points, mut holes) = (Vec::new(), Vec::new());
        let count = if cfg!(debug_assertions) {
            50_000
        } else {
            1_000_000
        };
        for _ in 0..count {
            points.clear();
            holes.clear();
            for ring in 0..2 + number(3) {
                let size = if ring == 0 {
                    3 + number(10)
                } else {
                    holes.push(points.len() as u32);
                    1 + number(5)
                };
                for _ in 0..size {
                    let repeated = points.last().copied().filter(|_| number(4) == 0);
                    points.push(repeated.unwrap_or_else(|| [(); 2].map(|()| number(3).into())));
                }
            }
            if merged.are_safe(&points, &holes) {
                triangle_area(&points, &holes);
            } else {
                unsafe_count += 1;
                connected_area(&points, &holes);
            }
        }
        assert!(unsafe_count > 0 && unsafe_count < count / 5_000);
    }
}

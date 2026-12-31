// Ported from earcut v3.0.2 src/earcut.js (ISC, see THIRD_PARTY_NOTICES.md).

//! Divides polygons into triangles by cutting off ears, which are corners without other points inside.
//!
//! The indices are the same as those of PixiJS, which uses this version of earcut. But polygons that cross themselves
//! can take very long, and a few whose holes touch something would never end. So all steps are counted here, and the way
//! along a ring is given up if it does not lead back.

use std::cell::Cell;

use crate::graphics::affine::Vertex;
use crate::graphics::limits::limits;
use crate::math::{max, min};

/// Polygons with more points are divided with a grid.
const SMALL: usize = 80;
/// V8 only sorts lists that are shorter than this by inserting.
const SHORT: usize = 64;
/// In place of the index of a node
const NONE: u32 = u32::MAX;

/// Why a polygon was not divided into triangles.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum EarcutError {
    /// The holes touch each other, the outline or themselves in a way for which PixiJS never ends.
    #[error("the holes of a polygon cannot be connected with its outline")]
    Endless,
    /// The polygon crosses itself too often for its number of points.
    #[error("it takes too long to divide a polygon into triangles")]
    TooLong,
}

/// Divides a polygon into triangles, with the same result as `earcut` of PixiJS.
///
/// `holes` contains the index of the first point of each hole. The outline ends before the first one. Three indices of
/// points are returned for each triangle.
///
/// ```
/// use rpixi_core::graphics::earcut;
///
/// let points = [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]];
/// assert_eq!(earcut(&points, &[]), Ok(vec![2, 3, 0, 0, 1, 2]));
/// ```
pub fn earcut(points: &[[f64; 2]], holes: &[u32]) -> Result<Vec<u32>, EarcutError> {
    let mut triangles = Vec::new();
    Earcut::default().divide(points, holes, &mut triangles)?;
    Ok(triangles)
}

/// A point of a ring. Where a ring was divided or connected, there are two nodes for a point.
#[derive(Clone, Copy, Debug)]
struct Node {
    point: Vertex,
    /// Of the point
    index: u32,
    previous: u32,
    /// The place on a curve through the grid, on which points near each other mostly come after each other
    z: i32,
    previous_z: u32,
    next_z: u32,
    /// Whether this is a hole without other points, which must stay.
    is_hole: bool,
}

#[derive(Clone, Copy, Debug)]
struct Grid {
    origin: Vertex,
    scale: f64,
}

impl Grid {
    fn new(outline: &[Vertex]) -> Option<Self> {
        let first = *outline.first()?;
        let (mut low, mut high) = (first, first);
        for point in outline {
            for axis in 0..2 {
                if point[axis] < low[axis] {
                    low[axis] = point[axis];
                }
                if point[axis] > high[axis] {
                    high[axis] = point[axis];
                }
            }
        }
        let size = max(high[0] - low[0], high[1] - low[1]);
        let scale = 32767.0 / size;
        (is_truthy(size) && is_truthy(scale)).then_some(Self { origin: low, scale })
    }

    /// Alternates the bits of both coordinates.
    fn z(&self, [x, y]: Vertex) -> i32 {
        let spread = |value: f64| {
            let value = to_integer(value * self.scale);
            let value = (value | (value << 8)) & 0x00FF_00FF;
            let value = (value | (value << 4)) & 0x0F0F_0F0F;
            let value = (value | (value << 2)) & 0x3333_3333;
            (value | (value << 1)) & 0x5555_5555
        };
        spread(x - self.origin[0]) | (spread(y - self.origin[1]) << 1)
    }
}

#[derive(Debug, Default)]
pub(crate) struct Earcut {
    nodes: Vec<Node>,
    /// The next node of each one, apart from the rest because most time is spent on going from one to the next
    next: Vec<u32>,
    grid: Option<Grid>,
    /// Rings that have to be divided
    open: Vec<u32>,
    /// Nodes with their place on the curve through the grid
    order: Vec<(i32, u32)>,
    /// Taken for all polygons of a drawing
    steps: Cell<u64>,
    /// How often nodes were removed from the rings of a polygon
    removed: usize,
    is_endless: Cell<bool>,
}

/// The nodes of a ring from `node` to the one before `end`. This always comes to an end, and after the limits were
/// reached, there are none.
struct Walk<'a> {
    earcut: &'a Earcut,
    node: u32,
    end: u32,
    count: usize,
}

impl Iterator for Walk<'_> {
    type Item = u32;

    #[inline]
    fn next(&mut self) -> Option<u32> {
        let node = self.node;
        let next = *self.earcut.next.get(node as usize)?;
        self.node = if next == self.end { NONE } else { next };
        self.count += 1;
        if self.count > self.earcut.next.len() {
            self.earcut.is_endless.set(true);
            self.node = NONE;
        }
        Some(node)
    }
}

impl Drop for Walk<'_> {
    #[inline]
    fn drop(&mut self) {
        self.earcut.count(self.count);
    }
}

impl Earcut {
    /// Has to be called before the polygons of another drawing.
    pub fn start_drawing(&mut self) {
        self.steps.set(0);
    }

    /// Replaces `triangles` by the indices of points, three for each triangle.
    pub fn divide(
        &mut self,
        points: &[Vertex],
        holes: &[u32],
        triangles: &mut Vec<u32>,
    ) -> Result<(), EarcutError> {
        triangles.clear();
        self.nodes.clear();
        self.next.clear();
        self.removed = 0;
        self.is_endless.set(false);
        if self.can_go_on() {
            self.run(points, holes, triangles);
        }
        if self.can_go_on() {
            return Ok(());
        }
        triangles.clear();
        Err(if self.is_endless.get() {
            EarcutError::Endless
        } else {
            EarcutError::TooLong
        })
    }

    fn run(&mut self, points: &[Vertex], holes: &[u32], triangles: &mut Vec<u32>) {
        let end = holes.first().map_or(points.len(), |hole| *hole as usize);
        let outline = points.get(..end).unwrap_or(points);
        self.grid = (points.len() > SMALL).then(|| Grid::new(outline)).flatten();
        let Some(ring) = self.add_ring(outline, 0, true) else {
            return;
        };
        if self.next(ring) == self.previous(ring) {
            return;
        }
        let ring = self.connect_holes(points, holes, ring);
        self.open.push(ring);
        while let Some(ring) = self.open.pop() {
            self.cut_ears(ring, triangles);
        }
    }

    fn can_go_on(&self) -> bool {
        self.steps.get() < limits().divide_steps && !self.is_endless.get()
    }

    fn count(&self, steps: usize) {
        self.steps.set(self.steps.get() + steps as u64);
    }

    /// Counts a step along a ring that changes on the way. Returns whether another one is allowed.
    fn step(&self, left: &mut usize) -> bool {
        self.count(1);
        match left.checked_sub(1) {
            Some(fewer) => *left = fewer,
            None => self.is_endless.set(true),
        }
        self.can_go_on()
    }

    /// All nodes of a ring, first `start`.
    fn ring(&self, start: u32) -> Walk<'_> {
        Walk {
            earcut: self,
            node: if self.can_go_on() { start } else { NONE },
            end: start,
            count: 0,
        }
    }

    /// The nodes from `start` to the one before `end`.
    fn walk(&self, start: u32, end: u32) -> Walk<'_> {
        let start = if start == end { NONE } else { start };
        Walk {
            end,
            ..self.ring(start)
        }
    }

    fn next(&self, node: u32) -> u32 {
        self.next[node as usize]
    }

    fn previous(&self, node: u32) -> u32 {
        self.nodes[node as usize].previous
    }

    fn index(&self, node: u32) -> u32 {
        self.nodes[node as usize].index
    }

    fn point(&self, node: u32) -> Vertex {
        self.nodes[node as usize].point
    }

    /// Negative if the ring turns to its inside here.
    fn turn(&self, node: u32) -> f64 {
        let Node {
            point, previous, ..
        } = self.nodes[node as usize];
        area(self.point(previous), point, self.point(self.next(node)))
    }

    /// Returns the last node. Outlines and holes have opposite directions.
    fn add_ring(&mut self, points: &[Vertex], offset: usize, is_outline: bool) -> Option<u32> {
        let count = points.len();
        let first = self.nodes.len() as u32;
        let last = first + count.checked_sub(1)? as u32;
        let is_forward = is_outline == (signed_area(points) > 0.0);
        let grid = self.grid;
        self.next.extend(first + 1..=last);
        self.next.push(first);
        self.nodes.extend((first..=last).map(|node| {
            let place = (node - first) as usize;
            let index = if is_forward { place } else { count - 1 - place };
            let point = points[index];
            Node {
                point,
                index: (offset + index) as u32,
                previous: if node == first { last } else { node - 1 },
                z: grid.map_or(0, |grid| grid.z(point)),
                previous_z: NONE,
                next_z: NONE,
                is_hole: false,
            }
        }));
        if self.point(first) == self.point(last) {
            self.remove(last);
            return Some(self.next(last));
        }
        Some(last)
    }

    fn remove(&mut self, node: u32) {
        // Nodes that were removed can become part of a broken ring again. But where PixiJS came to an end, there were
        // fewer than two removals for each node.
        self.removed += 1;
        if self.removed > 10 * self.nodes.len() {
            self.is_endless.set(true);
        }
        let next = self.next(node);
        let Node {
            previous,
            previous_z,
            next_z,
            ..
        } = self.nodes[node as usize];
        self.nodes[next as usize].previous = previous;
        self.next[previous as usize] = next;
        if let Some(node) = self.nodes.get_mut(previous_z as usize) {
            node.next_z = next_z;
        }
        if let Some(node) = self.nodes.get_mut(next_z as usize) {
            node.previous_z = previous_z;
        }
    }

    /// Links two nodes in both directions, which divides their ring or connects two. Returns the start of the way back.
    fn connect(&mut self, a: u32, b: u32) -> u32 {
        let (from, to) = (self.nodes[a as usize], self.nodes[b as usize]);
        let after_a = self.next(a);
        let back_to_a = self.nodes.len() as u32;
        let back_from_b = back_to_a + 1;
        let copy = |node| Node {
            is_hole: false,
            ..node
        };
        self.nodes.extend([copy(from), copy(to)]);
        self.next.extend([after_a, back_to_a]);
        self.next[a as usize] = b;
        self.nodes[b as usize].previous = a;
        self.nodes[back_to_a as usize].previous = back_from_b;
        self.nodes[after_a as usize].previous = back_to_a;
        self.next[to.previous as usize] = back_from_b;
        back_from_b
    }

    /// Removes points that are the same as the next one or in line with both neighbors. Returns a node that is left.
    fn filter(&mut self, start: u32, mut end: u32) -> u32 {
        let mut node = start;
        let mut left = self.nodes.len();
        while self.step(&mut left) {
            let Node {
                point,
                previous,
                is_hole,
                ..
            } = self.nodes[node as usize];
            let next = self.next(node);
            if !is_hole && (point == self.point(next) || self.turn(node) == 0.0) {
                self.remove(node);
                left = self.nodes.len();
                node = previous;
                end = node;
                if node == self.next(node) {
                    break;
                }
            } else {
                node = next;
                if node == end {
                    break;
                }
            }
        }
        end
    }

    fn cut_ears(&mut self, mut ear: u32, triangles: &mut Vec<u32>) {
        self.sort(ear);
        let mut stop = ear;
        let mut attempt = 0;
        let mut left = self.nodes.len();
        while self.step(&mut left) {
            let [previous, next] = [self.previous(ear), self.next(ear)];
            if previous == next {
                return;
            }
            if self.is_ear(ear) {
                triangles.extend([previous, ear, next].map(|node| self.index(node)));
                self.remove(ear);
                // Leaving out the next corner makes fewer thin triangles.
                ear = self.next(next);
                stop = ear;
                left = self.nodes.len();
                continue;
            }
            ear = next;
            if ear != stop {
                continue;
            }
            match attempt {
                0 => ear = self.filter(ear, ear),
                1 => {
                    ear = self.filter(ear, ear);
                    ear = self.cure(ear, triangles);
                }
                _ => return self.split(ear),
            }
            attempt += 1;
            stop = ear;
            left = self.nodes.len();
        }
    }

    fn is_ear(&self, ear: u32) -> bool {
        let [previous, next] = [self.previous(ear), self.next(ear)];
        let points = [previous, ear, next].map(|node| self.point(node));
        let Some(triangle) = Triangle::new(points) else {
            return false;
        };
        let is_in_the_way =
            |node: u32| triangle.contains(self.point(node)) && self.turn(node) >= 0.0;
        let Some(grid) = &self.grid else {
            let mut others = self.walk(self.next(next), previous);
            return !others.any(is_in_the_way);
        };

        // Only points between the corners of the box around the triangle can be inside of it.
        let [low, high] = [triangle.low, triangle.high].map(|corner| grid.z(corner));
        let before = |node: u32| self.nodes.get(node as usize).filter(|node| node.z >= low);
        let after = |node: u32| self.nodes.get(node as usize).filter(|node| node.z <= high);
        let Node {
            mut previous_z,
            mut next_z,
            ..
        } = self.nodes[ear as usize];
        let mut steps = 0;
        let is_free = loop {
            // Both ways at once, because points in the way are mostly near.
            let (one, other) = (before(previous_z), after(next_z));
            if one.is_none() && other.is_none() {
                break true;
            }
            steps += 1;
            if steps > self.nodes.len() {
                self.is_endless.set(true);
                break false;
            }
            if let Some(node) = one {
                if previous_z != next && is_in_the_way(previous_z) {
                    break false;
                }
                previous_z = node.previous_z;
            }
            if let Some(node) = other {
                if next_z != next && is_in_the_way(next_z) {
                    break false;
                }
                next_z = node.next_z;
            }
        };
        self.count(steps);
        is_free
    }

    /// Cuts off places where an edge crosses the one after the next. Returns a node that is left.
    fn cure(&mut self, mut start: u32, triangles: &mut Vec<u32>) -> u32 {
        let mut node = start;
        let mut left = self.nodes.len();
        while self.step(&mut left) {
            let [a, next] = [self.previous(node), self.next(node)];
            let b = self.next(next);
            if self.point(a) != self.point(b)
                && self.are_crossing([a, node], [next, b])
                && self.is_locally_inside(a, b)
                && self.is_locally_inside(b, a)
            {
                triangles.extend([a, node, b].map(|node| self.index(node)));
                self.remove(node);
                self.remove(next);
                node = b;
                start = b;
                left = self.nodes.len();
            }
            node = self.next(node);
            if node == start {
                break;
            }
        }
        self.filter(node, node)
    }

    /// Divides a ring without ears into two, if there is a line between two of its points that is inside.
    fn split(&mut self, start: u32) {
        let diagonal = self.ring(start).find_map(|a| {
            let first = self.next(self.next(a));
            let mut ends = self.walk(first, self.previous(a));
            ends.find(|b| self.is_diagonal(a, *b)).map(|b| (a, b))
        });
        if let Some((a, b)) = diagonal {
            let c = self.connect(a, b);
            let a = self.filter(a, self.next(a));
            let c = self.filter(c, self.next(c));
            // The last one is next.
            self.open.extend([c, a]);
        }
    }

    /// Makes one ring of the outline and all holes. Returns one of its nodes.
    fn connect_holes(&mut self, points: &[Vertex], holes: &[u32], outline: u32) -> u32 {
        let ends = holes.iter().skip(1).copied().chain([points.len() as u32]);
        let mut starts = Vec::with_capacity(holes.len());
        for (start, end) in holes.iter().zip(ends) {
            let start = *start as usize;
            let hole = points.get(start..end as usize).unwrap_or_default();
            // Upstream throws an exception if a hole has no points.
            if let Some(ring) = self.add_ring(hole, start, false) {
                self.nodes[ring as usize].is_hole = ring == self.next(ring);
                starts.push(self.leftmost(ring));
            }
        }
        self.sort_holes(&mut starts);
        starts
            .into_iter()
            .fold(outline, |outline, hole| self.connect_hole(hole, outline))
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

    /// From left to right, and counterclockwise if they start at the same point.
    fn sort_holes(&self, holes: &mut [u32]) {
        let key = |node: u32| {
            let ([x, y], [x2, y2]) = (self.point(node), self.point(self.next(node)));
            // Without signs of zero and of NaN. The latter depend on the processor.
            [x, y, (y2 - y) / (x2 - x)].map(|value| {
                if value.is_nan() {
                    f64::NAN
                } else {
                    value + 0.0
                }
            })
        };
        if holes.len() >= SHORT {
            holes.sort_by(|a, b| {
                let ([x, y, slope], other) = (key(*a), key(*b));
                x.total_cmp(&other[0])
                    .then(y.total_cmp(&other[1]))
                    .then(slope.total_cmp(&other[2]))
            });
            return;
        }
        // Slopes are not numbers if a hole has its first point twice. Upstream takes them for equal to all others, which
        // is no order, so the result depends on the way of sorting. This is the one of V8.
        let is_before = |a: u32, b: u32| {
            let (a, b) = (key(a), key(b));
            let mut differences = (0..3).map(|index| a[index] - b[index]);
            differences
                .find(|difference| *difference != 0.0)
                .is_some_and(|difference| difference < 0.0)
        };
        let is_descending = matches!(*holes, [first, second, ..] if is_before(second, first));
        let mut sorted = 1;
        while sorted < holes.len() && is_before(holes[sorted], holes[sorted - 1]) == is_descending {
            sorted += 1;
        }
        if is_descending {
            holes[..sorted].reverse();
        }
        for index in sorted..holes.len() {
            let (mut low, mut high) = (0, index);
            while low < high {
                let middle = usize::midpoint(low, high);
                if is_before(holes[index], holes[middle]) {
                    high = middle;
                } else {
                    low = middle + 1;
                }
            }
            holes[low..=index].rotate_right(1);
        }
    }

    fn connect_hole(&mut self, hole: u32, outline: u32) -> u32 {
        let Some(bridge) = self.find_bridge(hole, outline) else {
            return outline;
        };
        let back = self.connect(bridge, hole);
        self.filter(back, self.next(back));
        // This can have removed `bridge`. Upstream goes on from there nevertheless, which can break the ring.
        self.filter(bridge, self.next(bridge))
    }

    /// Finds a node of the outline from which a line to the leftmost point of a hole crosses nothing.
    fn find_bridge(&self, hole: u32, outline: u32) -> Option<u32> {
        let point @ [x, y] = self.point(hole);
        if point == self.point(outline) {
            return Some(outline);
        }
        // The nearest edge to the left
        let mut nearest = f64::NEG_INFINITY;
        let mut bridge = None;
        let [mut x2, mut y2] = self.point(outline);
        for node in self.ring(outline) {
            let next = self.next(node);
            let [x1, y1] = [x2, y2];
            [x2, y2] = self.point(next);
            if [x2, y2] == point {
                return Some(next);
            }
            if y <= y1 && y >= y2 && y1 != y2 {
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

        // Points between the hole and this edge can be in the way. The one with the smallest angle is not.
        let start = bridge?;
        let corner = self.point(start);
        let (first, last) = if y < corner[1] {
            (x, nearest)
        } else {
            (nearest, x)
        };
        let mut best = start;
        let mut least = f64::INFINITY;
        for node in self.ring(start) {
            let other = self.point(node);
            if !(x > other[0] && other[0] >= corner[0])
                || !is_inside([[first, y], corner, [last, y]], other)
            {
                continue;
            }
            let tangent = (y - other[1]).abs() / (x - other[0]);
            let known = self.point(best);
            let is_better = tangent < least
                || (tangent == least
                    && (other[0] > known[0]
                        || (other[0] == known[0] && self.contains_sector(best, node))));
            if is_better && self.is_locally_inside(node, hole) {
                best = node;
                least = tangent;
            }
        }
        Some(best)
    }

    /// Whether the inside of the ring at one node contains that at another one at the same place.
    fn contains_sector(&self, outer: u32, inner: u32) -> bool {
        let point = self.point(outer);
        let neighbors =
            |node: u32| [self.previous(node), self.next(node)].map(|node| self.point(node));
        let ([before, after], [inner_before, inner_after]) = (neighbors(outer), neighbors(inner));
        area(before, point, inner_before) < 0.0 && area(inner_after, point, after) < 0.0
    }

    /// Links the nodes of a ring in the order of the curve through the grid.
    fn sort(&mut self, start: u32) {
        if self.grid.is_none() {
            return;
        }
        let mut order = std::mem::take(&mut self.order);
        order.clear();
        order.extend(
            self.ring(start)
                .map(|node| (self.nodes[node as usize].z, node)),
        );
        order.sort_by_key(|(z, _)| *z);
        self.count(order.len() * order.len().checked_ilog2().unwrap_or(0) as usize);
        let mut last = NONE;
        for (_, node) in &order {
            if let Some(last) = self.nodes.get_mut(last as usize) {
                last.next_z = *node;
            }
            let added = &mut self.nodes[*node as usize];
            added.previous_z = last;
            added.next_z = NONE;
            last = *node;
        }
        self.order = order;
    }

    /// Whether the line between two nodes is inside of the ring.
    fn is_diagonal(&self, a: u32, b: u32) -> bool {
        let (from, to) = (self.nodes[a as usize], self.nodes[b as usize]);
        let neighbors = [from.previous, a, self.next(a)].map(|node| self.index(node));
        if neighbors.contains(&to.index) {
            return false;
        }
        let [before_a, before_b] = [from.previous, to.previous].map(|node| self.point(node));
        let can_be_visible = self.is_locally_inside(a, b)
            && self.is_locally_inside(b, a)
            && (is_truthy(area(before_a, from.point, before_b))
                || is_truthy(area(from.point, before_b, to.point)));
        // Two nodes at the same place
        let is_narrow = from.point == to.point && self.turn(a) > 0.0 && self.turn(b) > 0.0;
        // Upstream begins with the crossings. But most lines are ruled out by their ends, which takes much less time.
        (can_be_visible || is_narrow)
            && !self.crosses_ring(a, b)
            && (is_narrow || self.is_middle_inside(a, b))
    }

    fn crosses_ring(&self, a: u32, b: u32) -> bool {
        let ends = [a, b].map(|node| self.index(node));
        self.ring(a).any(|node| {
            let next = self.next(node);
            !ends.contains(&self.index(node))
                && !ends.contains(&self.index(next))
                && self.are_crossing([node, next], [a, b])
        })
    }

    fn is_middle_inside(&self, a: u32, b: u32) -> bool {
        let ([x1, y1], [x2, y2]) = (self.point(a), self.point(b));
        let (x, y) = ((x1 + x2) / 2.0, (y1 + y2) / 2.0);
        self.ring(a).fold(false, |is_inside, node| {
            let ([x1, y1], [x2, y2]) = (self.point(node), self.point(self.next(node)));
            let is_right_of = || x < ((x2 - x1) * (y - y1) / (y2 - y1)) + x1;
            is_inside != ((y1 > y) != (y2 > y) && is_right_of())
        })
    }

    /// Whether the line from one node to another begins inside of the ring.
    fn is_locally_inside(&self, a: u32, b: u32) -> bool {
        let [previous, point, next, other] =
            [self.previous(a), a, self.next(a), b].map(|node| self.point(node));
        if area(previous, point, next) < 0.0 {
            area(point, other, next) >= 0.0 && area(point, previous, other) >= 0.0
        } else {
            area(point, other, previous) < 0.0 || area(point, next, other) < 0.0
        }
    }

    fn are_crossing(&self, a: [u32; 2], b: [u32; 2]) -> bool {
        let ([a1, a2], [b1, b2]) = (
            a.map(|node| self.point(node)),
            b.map(|node| self.point(node)),
        );
        let side = |value: f64| i8::from(value > 0.0) - i8::from(value < 0.0);
        let [side1, side2] = [b1, b2].map(|point| side(area(a1, a2, point)));
        let [side3, side4] = [a1, a2].map(|point| side(area(b1, b2, point)));
        (side1 != side2 && side3 != side4)
            || (side1 == 0 && is_between(a1, a2, b1))
            || (side2 == 0 && is_between(a1, a2, b2))
            || (side3 == 0 && is_between(b1, b2, a1))
            || (side4 == 0 && is_between(b1, b2, a2))
    }
}

/// A corner of a ring, with the box around it.
struct Triangle {
    corners: [Vertex; 3],
    low: Vertex,
    high: Vertex,
}

impl Triangle {
    /// Returns `None` if it is outside of the ring.
    #[inline]
    fn new(corners @ [a, b, c]: [Vertex; 3]) -> Option<Self> {
        if area(a, b, c) >= 0.0 {
            return None;
        }
        Some(Self {
            corners,
            low: [0, 1].map(|axis| min(min(a[axis], b[axis]), c[axis])),
            high: [0, 1].map(|axis| max(max(a[axis], b[axis]), c[axis])),
        })
    }

    /// Not at the first corner
    #[inline]
    fn contains(&self, point @ [x, y]: Vertex) -> bool {
        x >= self.low[0]
            && x <= self.high[0]
            && y >= self.low[1]
            && y <= self.high[1]
            && point != self.corners[0]
            && is_inside(self.corners, point)
    }
}

/// Whether a value is taken for `true` by JavaScript.
fn is_truthy(value: f64) -> bool {
    value != 0.0 && !value.is_nan()
}

/// Like `value | 0` in JavaScript, which keeps the lowest 32 bits.
fn to_integer(value: f64) -> i32 {
    if value.abs() < 2_147_483_648.0 {
        value as i32
    } else if value.is_finite() {
        value.trunc().rem_euclid(4_294_967_296.0) as u32 as i32
    } else {
        0
    }
}

/// Twice the area of a triangle, positive if it is clockwise with y down.
#[inline]
fn area(p: Vertex, q: Vertex, r: Vertex) -> f64 {
    ((q[1] - p[1]) * (r[0] - q[0])) - ((q[0] - p[0]) * (r[1] - q[1]))
}

#[inline]
fn is_inside([a, b, c]: [Vertex; 3], [x, y]: Vertex) -> bool {
    (c[0] - x) * (a[1] - y) >= (a[0] - x) * (c[1] - y)
        && (a[0] - x) * (b[1] - y) >= (b[0] - x) * (a[1] - y)
        && (b[0] - x) * (c[1] - y) >= (c[0] - x) * (b[1] - y)
}

/// For a point that is in line with `a` and `b`.
fn is_between(a: Vertex, b: Vertex, point: Vertex) -> bool {
    [0, 1]
        .into_iter()
        .all(|axis| point[axis] <= max(a[axis], b[axis]) && point[axis] >= min(a[axis], b[axis]))
}

fn signed_area(points: &[Vertex]) -> f64 {
    let Some(mut last) = points.last() else {
        return 0.0;
    };
    let mut sum = 0.0;
    for point in points {
        sum += (last[0] - point[0]) * (point[1] + last[1]);
        last = point;
    }
    sum
}

#[cfg(test)]
mod tests;

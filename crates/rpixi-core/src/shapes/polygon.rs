// Ported from PixiJS v8.24.0 src/maths/shapes/Polygon.ts (MIT, see THIRD_PARTY_NOTICES.md).

use super::Rectangle;
use crate::math::{Point, coordinate, orientation_of_points, segment_distance_squared};

/// A polygon stored as a flat `[x, y, x, y, ...]` list.
#[derive(Clone, Debug, PartialEq)]
pub struct Polygon {
    pub points: Vec<f32>,
    /// Whether the outline includes the edge from the last point back to the first.
    pub close_path: bool,
}

impl Default for Polygon {
    fn default() -> Self {
        Self::new([])
    }
}

impl From<&[Point]> for Polygon {
    fn from(points: &[Point]) -> Self {
        Self::new(points.iter().flat_map(|p| [p.x, p.y]).collect::<Vec<_>>())
    }
}

impl<const N: usize> From<[Point; N]> for Polygon {
    fn from(points: [Point; N]) -> Self {
        Self::from(points.as_slice())
    }
}

impl Polygon {
    /// Creates a closed polygon from flat coordinates. Use `Polygon::from` for points.
    pub fn new(points: impl Into<Vec<f32>>) -> Self {
        Self {
            points: points.into(),
            close_path: true,
        }
    }

    /// Whether the points are in clockwise order, with the y axis pointing down.
    pub fn is_clockwise(&self) -> bool {
        let area: f64 = self
            .edges(self.points.len())
            .map(|[x1, y1, x2, y2]| (x2 - x1) * (y2 + y1))
            .sum();
        area < 0.0
    }

    /// Whether every point of `polygon` is inside this one. Crossing edges are not detected.
    pub fn contains_polygon(&self, polygon: &Self) -> bool {
        self.bounds().contains_rect(&polygon.bounds())
            && polygon
                .points
                .chunks(2)
                .all(|point| matches!(*point, [x, y] if self.contains(x, y)))
    }

    /// Whether the point lies in the polygon, using the even-odd rule.
    pub fn contains(&self, x: f32, y: f32) -> bool {
        // https://github.com/substack/point-in-polygon/blob/master/index.js
        let [x, y] = [x, y].map(f64::from);
        let len = self.points.len();
        let mut inside = false;
        let mut j = len.wrapping_sub(2);
        for i in (0..len).step_by(2) {
            let xi = coordinate(&self.points, i);
            let yi = coordinate(&self.points, i + 1);
            let xj = coordinate(&self.points, j);
            let yj = coordinate(&self.points, j.wrapping_add(1));
            if (yi > y) != (yj > y) && x < ((xj - xi) * ((y - yi) / (yj - yi))) + xi {
                inside = !inside;
            }
            j = i;
        }
        inside
    }

    /// See [`ShapePrimitive::stroke_contains`](super::ShapePrimitive::stroke_contains).
    pub fn stroke_contains(&self, x: f32, y: f32, stroke_width: f32, alignment: f32) -> bool {
        let [x, y, stroke_width, alignment] = [x, y, stroke_width, alignment].map(f64::from);
        // Strokes are built with the alignment flipped by the winding order.
        let alignment = if alignment == 0.5 {
            alignment
        } else {
            ((alignment - 0.5) * f64::from(orientation_of_points(&self.points))) + 0.5
        };
        let outer_width = stroke_width * alignment;
        let inner_width = stroke_width - outer_width;

        let open_end = if self.close_path { 0 } else { 2 };
        self.edges(self.points.len().saturating_sub(open_end))
            .any(|[x1, y1, x2, y2]| {
                let side = ((x2 - x1) * (y - y1)) - ((y2 - y1) * (x - x1));
                let width = if side < 0.0 { outer_width } else { inner_width };
                segment_distance_squared([x, y, x1, y1, x2, y2]) <= width * width
            })
    }

    pub fn bounds(&self) -> Rectangle {
        if self.points.is_empty() {
            return Rectangle::EMPTY;
        }

        let extent = |offset: usize| {
            let values = self.points.iter().skip(offset).step_by(2);
            values.fold((f32::INFINITY, f32::NEG_INFINITY), |(low, high), &value| {
                (low.min(value), high.max(value))
            })
        };
        let (min_x, max_x) = extent(0);
        let (min_y, max_y) = extent(1);
        Rectangle::new(min_x, min_y, max_x - min_x, max_y - min_y)
    }

    pub fn start_x(&self) -> Option<f32> {
        self.points.first().copied()
    }

    pub fn start_y(&self) -> Option<f32> {
        self.points.get(1).copied()
    }

    pub fn last_x(&self) -> Option<f32> {
        self.points.iter().rev().nth(1).copied()
    }

    pub fn last_y(&self) -> Option<f32> {
        self.points.last().copied()
    }

    /// Edges as `[x1, y1, x2, y2]`, starting at every point below the flat index `end`.
    fn edges(&self, end: usize) -> impl Iterator<Item = [f64; 4]> {
        let points = &self.points;
        (0..end).step_by(2).map(move |i| {
            [
                coordinate(points, i),
                coordinate(points, i + 1),
                coordinate(points, (i + 2) % points.len()),
                coordinate(points, (i + 3) % points.len()),
            ]
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounds_of_an_empty_polygon_are_empty_and_finite() {
        assert_eq!(Polygon::default().bounds(), Rectangle::EMPTY);

        let mut polygon = Polygon::new([10.0, 20.0, 30.0, 20.0, 30.0, 40.0]);
        assert_eq!(polygon.bounds(), Rectangle::new(10.0, 20.0, 20.0, 20.0));
        polygon.points.clear();
        assert_eq!(polygon.bounds(), Rectangle::EMPTY);
    }

    #[test]
    fn preserves_the_bounds_of_a_single_point() {
        assert_eq!(
            Polygon::new([10.0, 20.0]).bounds(),
            Rectangle::new(10.0, 20.0, 0.0, 0.0)
        );
    }

    #[test]
    fn accepts_values_and_points() {
        let values = Polygon::new([0.0, 0.0, 10.0, 0.0, 0.0, 10.0]);
        let points = [(0.0, 0.0), (10.0, 0.0), (0.0, 10.0)].map(Point::from);
        assert_eq!(values.points.len(), 6);
        assert!(values.close_path);
        assert_eq!(Polygon::from(points), values);
        assert_eq!(Polygon::from(&points[..]), values);
    }

    #[test]
    fn clone_creates_an_independent_copy() {
        let mut polygon1 = Polygon::new([0.0, 0.0, 10.0, 0.0, 0.0, 10.0]);
        polygon1.close_path = !polygon1.close_path;
        let mut polygon2 = polygon1.clone();
        assert_eq!(polygon1, polygon2);

        polygon2.points.extend([0.0, 0.0]);
        assert_eq!(polygon1.points.len(), 6);
        assert_eq!(polygon2.points.len(), 8);
    }

    #[test]
    fn contains_points_inside_but_not_on_the_far_edges() {
        let polygon = Polygon::new([0.0, 0.0, 10.0, 0.0, 10.0, 10.0, 0.0, 10.0, 0.0, 0.0]);
        for (x, y) in [(1.0, 1.0), (1.0, 9.0), (9.0, 1.0), (9.0, 9.0)] {
            assert!(polygon.contains(x, y), "({x}, {y})");
        }
        for (x, y) in [
            (0.0, 10.0),
            (10.0, 0.0),
            (10.0, 10.0),
            (-1.0, -1.0),
            (-1.0, 11.0),
            (11.0, -1.0),
            (11.0, 11.0),
        ] {
            assert!(!polygon.contains(x, y), "({x}, {y})");
        }
    }

    #[test]
    fn stroke_contains_points_near_an_edge() {
        let polygon = Polygon::new([0.0, 0.0, 10.0, 0.0, 10.0, 10.0, 0.0, 10.0, 0.0, 0.0]);
        for (x, y, width, expected) in [
            (5.0, 5.0, 3.0, false),
            (0.0, 0.0, 2.0, true),
            (5.0, 0.0, 4.0, true),
            (10.0, 5.0, 2.0, true),
            (0.0, 1.5, 2.0, true),
            (5.0, -2.0, 4.0, true),
            (11.0, 5.0, 3.0, true),
            (-3.0, -3.0, 2.0, false),
            (15.0, 0.0, 4.0, false),
            (0.0, 12.0, 3.0, false),
            (0.0, 13.0, 3.0, false),
        ] {
            assert_eq!(
                polygon.stroke_contains(x, y, width, 0.5),
                expected,
                "({x}, {y}), width {width}"
            );
        }
    }

    #[test]
    fn stroke_contains_the_closing_edge_only_if_the_path_is_closed() {
        let mut polygon = Polygon::new([0.0, 0.0, 10.0, 0.0, 10.0, 10.0, 0.0, 10.0]);
        for close_path in [true, false] {
            polygon.close_path = close_path;
            for y in [3.0, 5.0, 7.0] {
                assert_eq!(polygon.stroke_contains(0.0, y, 1.0, 0.5), close_path);
            }
        }
    }

    #[test]
    fn stroke_alignment_does_not_depend_on_the_winding() {
        let clockwise = Polygon::new([0.0, 0.0, 100.0, 0.0, 100.0, 100.0, 0.0, 100.0]);
        let counter_clockwise = Polygon::new([0.0, 0.0, 0.0, 100.0, 100.0, 100.0, 100.0, 0.0]);
        for polygon in [clockwise, counter_clockwise] {
            for (x, alignment, expected) in [
                (-10.0, 0.5, true),
                (10.0, 0.5, true),
                (-11.0, 0.5, false),
                (11.0, 0.5, false),
                (-20.0, 0.0, true),
                (-1.0, 0.0, true),
                (-21.0, 0.0, false),
                (1.0, 0.0, false),
                (20.0, 1.0, true),
                (1.0, 1.0, true),
                (21.0, 1.0, false),
                (-1.0, 1.0, false),
            ] {
                assert_eq!(
                    polygon.stroke_contains(x, 50.0, 20.0, alignment),
                    expected,
                    "x {x}, alignment {alignment}"
                );
            }
        }
    }

    #[test]
    fn contains_polygon_checks_bounds_and_points() {
        let outer = Polygon::new([0.0, 0.0, 100.0, 0.0, 100.0, 100.0, 0.0, 100.0]);
        let inner = Polygon::new([25.0, 25.0, 75.0, 25.0, 75.0, 75.0, 25.0, 75.0]);
        assert!(outer.contains_polygon(&inner));

        let polygon1 = Polygon::new([50.0, 50.0, 100.0, 50.0, 100.0, 100.0, 50.0, 100.0]);
        let polygon2 = Polygon::new([25.0, 75.0, 75.0, 75.0, 75.0, 125.0, 25.0, 125.0]);
        assert!(!polygon1.contains_polygon(&polygon2));

        let concave = Polygon::new([0.0, 0.0, 100.0, 0.0, 100.0, 100.0, 50.0, 50.0, 0.0, 100.0]);
        let polygon2 = Polygon::new([60.0, 60.0, 90.0, 60.0, 75.0, 80.0]);
        assert!(!concave.contains_polygon(&polygon2));
    }

    #[test]
    fn reports_winding_and_end_points() {
        let clockwise = Polygon::new([1.0, 2.0, 100.0, 0.0, 100.0, 100.0, 3.0, 99.0]);
        assert!(clockwise.is_clockwise());
        assert_eq!(clockwise.start_x(), Some(1.0));
        assert_eq!(clockwise.start_y(), Some(2.0));
        assert_eq!(clockwise.last_x(), Some(3.0));
        assert_eq!(clockwise.last_y(), Some(99.0));

        let counter_clockwise = Polygon::new([0.0, 0.0, 0.0, 100.0, 100.0, 100.0, 100.0, 0.0]);
        assert!(!counter_clockwise.is_clockwise());
        assert_eq!(Polygon::default().last_x(), None);
    }

    #[test]
    fn tolerates_incomplete_point_lists() {
        let full = [0.0, 0.0, 10.0, 0.0, 10.0, 10.0, 0.0, 10.0];
        for len in 0..full.len() {
            for close_path in [true, false] {
                let mut polygon = Polygon::new(&full[..len]);
                polygon.close_path = close_path;
                polygon.is_clockwise();
                polygon.contains(5.0, 5.0);
                polygon.stroke_contains(5.0, 5.0, 2.0, 0.0);
                polygon.bounds();
                polygon.contains_polygon(&polygon);
            }
        }
    }
}

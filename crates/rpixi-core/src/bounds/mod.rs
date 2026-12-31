// Ported from PixiJS v8.24.0 src/scene/container/bounds/Bounds.ts (MIT, see THIRD_PARTY_NOTICES.md).

//! Axis-aligned bounding boxes.

use crate::math::{Matrix, Point};
use crate::shapes::Rectangle;

/// An axis-aligned box given by its extents. New bounds are empty and grow as content is added.
#[derive(Clone, Debug, PartialEq)]
pub struct Bounds {
    pub min_x: f32,
    pub min_y: f32,
    pub max_x: f32,
    pub max_y: f32,
    /// Applied to added content when no matrix is passed explicitly.
    pub matrix: Matrix,
}

impl Default for Bounds {
    fn default() -> Self {
        Self::new(
            f32::INFINITY,
            f32::INFINITY,
            f32::NEG_INFINITY,
            f32::NEG_INFINITY,
        )
    }
}

impl Bounds {
    pub const fn new(min_x: f32, min_y: f32, max_x: f32, max_y: f32) -> Self {
        Self {
            min_x,
            min_y,
            max_x,
            max_y,
            matrix: Matrix::IDENTITY,
        }
    }

    /// The same extents with an identity `matrix`. This is `clone()` in PixiJS, whereas
    /// [`Clone::clone`] keeps `matrix`.
    pub const fn without_matrix(&self) -> Self {
        Self::new(self.min_x, self.min_y, self.max_x, self.max_y)
    }

    /// Whether nothing was added yet. Bounds with zero width or height are not empty.
    pub fn is_empty(&self) -> bool {
        self.min_x > self.max_x || self.min_y > self.max_y
    }

    /// Whether both width and height are above zero.
    pub fn is_positive(&self) -> bool {
        self.max_x - self.min_x > 0.0 && self.max_y - self.min_y > 0.0
    }

    /// Whether the minimum corner was set.
    pub fn is_valid(&self) -> bool {
        self.min_x + self.min_y != f32::INFINITY
    }

    /// The bounds as a rectangle, all zero if empty.
    pub fn rectangle(&self) -> Rectangle {
        if self.is_empty() {
            Rectangle::EMPTY
        } else {
            Rectangle::from_bounds(self)
        }
    }

    /// Makes the bounds empty and resets `matrix`.
    pub fn clear(&mut self) -> &mut Self {
        *self = Self::default();
        self
    }

    /// Sets the extents and keeps `matrix`.
    pub const fn set(&mut self, min_x: f32, min_y: f32, max_x: f32, max_y: f32) -> &mut Self {
        self.min_x = min_x;
        self.min_y = min_y;
        self.max_x = max_x;
        self.max_y = max_y;
        self
    }

    /// Copies the extents and keeps `matrix`.
    pub const fn copy_from(&mut self, bounds: &Self) -> &mut Self {
        self.set(bounds.min_x, bounds.min_y, bounds.max_x, bounds.max_y)
    }

    /// Adds the box between two corners, transformed by `matrix` or else by `self.matrix`.
    pub fn add_frame(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, matrix: Option<&Matrix>) {
        let matrix = *matrix.unwrap_or(&self.matrix);
        for (x, y) in [(x0, y0), (x1, y0), (x0, y1), (x1, y1)] {
            self.add_point(matrix.apply(Point::new(x, y)));
        }
    }

    pub fn add_rect(&mut self, rect: &Rectangle, matrix: Option<&Matrix>) {
        self.add_frame(rect.x, rect.y, rect.right(), rect.bottom(), matrix);
    }

    pub fn add_bounds(&mut self, bounds: &Self, matrix: Option<&Matrix>) {
        self.add_frame(
            bounds.min_x,
            bounds.min_y,
            bounds.max_x,
            bounds.max_y,
            matrix,
        );
    }

    /// Adds the points between two flat indices of an `[x, y, x, y, ...]` list.
    pub fn add_vertex_data(
        &mut self,
        vertex_data: &[f32],
        begin_offset: usize,
        end_offset: usize,
        matrix: Option<&Matrix>,
    ) {
        let matrix = *matrix.unwrap_or(&self.matrix);
        let end = end_offset.min(vertex_data.len());
        for i in (begin_offset..end).step_by(2) {
            // A missing y makes both coordinates NaN, which `add_point` ignores.
            let y = vertex_data.get(i + 1).copied().unwrap_or(f32::NAN);
            self.add_point(matrix.apply(Point::new(vertex_data[i], y)));
        }
    }

    // Comparisons with NaN are false, so NaN coordinates leave the bounds unchanged.
    fn add_point(&mut self, Point { x, y }: Point) {
        if x < self.min_x {
            self.min_x = x;
        }
        if y < self.min_y {
            self.min_y = y;
        }
        if x > self.max_x {
            self.max_x = x;
        }
        if y > self.max_y {
            self.max_y = y;
        }
    }

    /// Shrinks to the intersection with `mask`.
    pub fn add_bounds_mask(&mut self, mask: &Self) {
        let larger = |a: f32, b: f32| if a > b { a } else { b };
        let smaller = |a: f32, b: f32| if a < b { a } else { b };
        self.min_x = larger(self.min_x, mask.min_x);
        self.min_y = larger(self.min_y, mask.min_y);
        self.max_x = smaller(self.max_x, mask.max_x);
        self.max_y = smaller(self.max_y, mask.max_y);
    }

    /// Replaces the bounds with the box around their transformed corners.
    pub fn apply_matrix(&mut self, matrix: &Matrix) {
        let Self {
            min_x,
            min_y,
            max_x,
            max_y,
            ..
        } = *self;
        let first = matrix.apply(Point::new(min_x, min_y));
        self.set(first.x, first.y, first.x, first.y);
        for (x, y) in [(max_x, min_y), (min_x, max_y), (max_x, max_y)] {
            self.add_point(matrix.apply(Point::new(x, y)));
        }
    }

    /// Clamps the extents to `rect`.
    pub fn fit(&mut self, rect: &Rectangle) -> &mut Self {
        self.fit_bounds(rect.left(), rect.right(), rect.top(), rect.bottom())
    }

    /// Clamps the extents. Note the order of the arguments.
    pub fn fit_bounds(&mut self, left: f32, right: f32, top: f32, bottom: f32) -> &mut Self {
        if self.min_x < left {
            self.min_x = left;
        }
        if self.max_x > right {
            self.max_x = right;
        }
        if self.min_y < top {
            self.min_y = top;
        }
        if self.max_y > bottom {
            self.max_y = bottom;
        }
        self
    }

    /// Grows the bounds on every side.
    pub fn pad(&mut self, padding_x: f32, padding_y: f32) -> &mut Self {
        self.min_x -= padding_x;
        self.max_x += padding_x;
        self.min_y -= padding_y;
        self.max_y += padding_y;
        self
    }

    /// Grows the extents to whole numbers.
    pub fn ceil(&mut self) -> &mut Self {
        self.min_x = self.min_x.floor();
        self.min_y = self.min_y.floor();
        self.max_x = self.max_x.ceil();
        self.max_y = self.max_y.ceil();
        self
    }

    /// Multiplies the extents. As upstream, a negative factor leaves minimum and maximum swapped.
    pub fn scale(&mut self, x: f32, y: f32) -> &mut Self {
        self.min_x *= x;
        self.min_y *= y;
        self.max_x *= x;
        self.max_y *= y;
        self
    }

    /// Whether the point lies in the bounds, including every edge.
    pub fn contains_point(&self, x: f32, y: f32) -> bool {
        self.min_x <= x && self.min_y <= y && self.max_x >= x && self.max_y >= y
    }

    pub const fn x(&self) -> f32 {
        self.min_x
    }

    /// Moves the bounds horizontally and keeps the width.
    pub fn set_x(&mut self, x: f32) {
        let width = self.width();
        self.min_x = x;
        self.max_x = x + width;
    }

    pub const fn y(&self) -> f32 {
        self.min_y
    }

    /// Moves the bounds vertically and keeps the height.
    pub fn set_y(&mut self, y: f32) {
        let height = self.height();
        self.min_y = y;
        self.max_y = y + height;
    }

    pub const fn width(&self) -> f32 {
        self.max_x - self.min_x
    }

    /// Moves the right edge.
    pub fn set_width(&mut self, width: f32) {
        self.max_x = self.min_x + width;
    }

    pub const fn height(&self) -> f32 {
        self.max_y - self.min_y
    }

    /// Moves the bottom edge.
    pub fn set_height(&mut self, height: f32) {
        self.max_y = self.min_y + height;
    }

    pub const fn left(&self) -> f32 {
        self.min_x
    }

    pub const fn right(&self) -> f32 {
        self.max_x
    }

    pub const fn top(&self) -> f32 {
        self.min_y
    }

    pub const fn bottom(&self) -> f32 {
        self.max_y
    }
}

// Upstream has no unit tests for `Bounds`. These follow the examples in its documentation, plus the
// cases the implementation treats specially.
#[cfg(test)]
mod tests {
    use std::f32::consts::{PI, SQRT_2};

    use super::*;

    const HUNDRED: Bounds = Bounds::new(0.0, 0.0, 100.0, 100.0);

    #[track_caller]
    fn assert_extents(bounds: &Bounds, expected: [f32; 4]) {
        let actual = [bounds.min_x, bounds.min_y, bounds.max_x, bounds.max_y];
        for (actual, expected) in actual.into_iter().zip(expected) {
            assert!((actual - expected).abs() < 1e-3, "{bounds:?}");
        }
    }

    #[test]
    fn starts_empty_and_grows() {
        let mut bounds = Bounds::default();
        assert!(bounds.is_empty());
        assert!(!bounds.is_valid());
        assert!(!bounds.is_positive());
        assert_eq!(bounds.rectangle(), Rectangle::EMPTY);

        bounds.add_frame(0.0, 0.0, 100.0, 100.0, None);
        assert!(!bounds.is_empty());
        assert!(bounds.is_valid());
        assert!(bounds.is_positive());
        assert_eq!((bounds.width(), bounds.height()), (100.0, 100.0));
        assert_eq!(bounds.rectangle(), Rectangle::new(0.0, 0.0, 100.0, 100.0));

        bounds.matrix.translate(5.0, 5.0);
        bounds.clear();
        assert_eq!(bounds, Bounds::default());
    }

    #[test]
    fn zero_sized_bounds_are_neither_empty_nor_positive() {
        let mut bounds = Bounds::default();
        bounds.add_frame(5.0, 5.0, 5.0, 5.0, None);
        assert!(!bounds.is_empty());
        assert!(!bounds.is_positive());
    }

    #[test]
    fn adds_transformed_frames() {
        let mut matrix = Matrix::IDENTITY;
        matrix.translate(50.0, 50.0).rotate(PI / 4.0);

        let mut bounds = Bounds::default();
        bounds.add_rect(&Rectangle::new(0.0, 0.0, 100.0, 100.0), Some(&matrix));
        let expected = [-50.0 * SQRT_2, 50.0 * SQRT_2, 50.0 * SQRT_2, 150.0 * SQRT_2];
        assert_extents(&bounds, expected);

        let mut applied = HUNDRED;
        applied.apply_matrix(&matrix);
        assert_extents(&applied, expected);

        let mut doubled = Matrix::IDENTITY;
        doubled.scale(2.0, 2.0);
        let mut bounds = Bounds::default();
        bounds.add_bounds(&HUNDRED, None);
        bounds.add_bounds(&HUNDRED, Some(&doubled));
        assert_extents(&bounds, [0.0, 0.0, 200.0, 200.0]);
    }

    #[test]
    fn explicit_matrix_replaces_the_own_one() {
        let mut bounds = Bounds::default();
        bounds.matrix.translate(10.0, 20.0);
        bounds.add_frame(0.0, 0.0, 1.0, 1.0, None);
        assert_extents(&bounds, [10.0, 20.0, 11.0, 21.0]);

        bounds.add_frame(0.0, 0.0, 1.0, 1.0, Some(&Matrix::IDENTITY));
        assert_extents(&bounds, [0.0, 0.0, 11.0, 21.0]);
    }

    #[test]
    fn only_clone_copies_the_matrix() {
        let mut bounds = HUNDRED;
        bounds.matrix.translate(10.0, 20.0);
        assert_eq!(bounds.clone(), bounds);
        assert_eq!(bounds.without_matrix(), HUNDRED);

        let mut target = Bounds::default();
        target.matrix.translate(1.0, 1.0);
        let matrix = target.matrix;
        target.copy_from(&bounds);
        assert_extents(&target, [0.0, 0.0, 100.0, 100.0]);
        assert_eq!(target.matrix, matrix);
    }

    #[test]
    fn masks_and_fits() {
        let mut bounds = HUNDRED;
        bounds.add_bounds_mask(&Bounds::new(50.0, 50.0, 150.0, 150.0));
        assert_extents(&bounds, [50.0, 50.0, 100.0, 100.0]);

        let mut bounds = Bounds::new(0.0, 0.0, 200.0, 200.0);
        bounds.fit(&Rectangle::new(50.0, 50.0, 100.0, 100.0));
        assert_extents(&bounds, [50.0, 50.0, 150.0, 150.0]);

        let mut bounds = Bounds::new(0.0, 0.0, 200.0, 200.0);
        bounds.fit_bounds(50.0, 150.0, 60.0, 160.0);
        assert_extents(&bounds, [50.0, 60.0, 150.0, 160.0]);

        // Without overlap the result is inverted, which counts as empty.
        let mut bounds = HUNDRED;
        bounds.add_bounds_mask(&Bounds::new(200.0, 0.0, 300.0, 100.0));
        assert!(bounds.is_empty());
    }

    #[test]
    fn pads_rounds_and_scales() {
        let mut bounds = HUNDRED;
        bounds.pad(10.0, 10.0);
        assert_extents(&bounds, [-10.0, -10.0, 110.0, 110.0]);
        bounds.pad(20.0, 10.0);
        assert_extents(&bounds, [-30.0, -20.0, 130.0, 120.0]);

        let mut bounds = Bounds::new(10.2, 10.9, 50.1, 50.8);
        bounds.ceil();
        assert_extents(&bounds, [10.0, 10.0, 51.0, 51.0]);

        let mut bounds = HUNDRED;
        bounds.scale(2.0, 2.0);
        assert_extents(&bounds, [0.0, 0.0, 200.0, 200.0]);
        bounds.scale(0.5, 2.0);
        assert_extents(&bounds, [0.0, 0.0, 100.0, 400.0]);
        bounds.scale(-1.0, 1.0);
        assert_extents(&bounds, [0.0, 0.0, -100.0, 400.0]);
    }

    #[test]
    fn moves_and_resizes() {
        let mut bounds = HUNDRED;
        bounds.set_x(50.0);
        bounds.set_y(60.0);
        assert_extents(&bounds, [50.0, 60.0, 150.0, 160.0]);
        assert_eq!((bounds.x(), bounds.y()), (50.0, 60.0));
        assert_eq!((bounds.left(), bounds.top()), (50.0, 60.0));

        bounds.set_width(200.0);
        bounds.set_height(150.0);
        assert_extents(&bounds, [50.0, 60.0, 250.0, 210.0]);
        assert_eq!((bounds.right(), bounds.bottom()), (250.0, 210.0));
    }

    #[test]
    fn adds_a_range_of_vertices() {
        let data = [-99.0, -99.0, 1.0, 2.0, 3.0, 2.0, 5.0, 8.0, 99.0, 99.0];
        let mut bounds = Bounds::default();
        bounds.add_vertex_data(&data, 2, 8, None);
        assert_extents(&bounds, [1.0, 2.0, 5.0, 8.0]);

        let matrix = Matrix::new(2.0, 0.0, 0.0, 1.0, 10.0, 0.0);
        let mut bounds = Bounds::default();
        bounds.add_vertex_data(&data, 2, 8, Some(&matrix));
        assert_extents(&bounds, [12.0, 2.0, 20.0, 8.0]);
    }

    #[test]
    fn tolerates_vertex_ranges_beyond_the_data() {
        let mut bounds = Bounds::default();
        bounds.add_vertex_data(&[1.0, 2.0, 3.0], 0, 100, None);
        assert_extents(&bounds, [1.0, 2.0, 1.0, 2.0]);
        bounds.add_vertex_data(&[1.0], 50, 10, None);
        assert_extents(&bounds, [1.0, 2.0, 1.0, 2.0]);
    }

    #[test]
    fn contains_points_on_every_edge() {
        for (x, y) in [(0.0, 0.0), (100.0, 100.0), (50.0, 50.0)] {
            assert!(HUNDRED.contains_point(x, y), "({x}, {y})");
        }
        for (x, y) in [(-1.0, 0.0), (0.0, 101.0)] {
            assert!(!HUNDRED.contains_point(x, y), "({x}, {y})");
        }
        assert!(!Bounds::default().contains_point(0.0, 0.0));
    }
}

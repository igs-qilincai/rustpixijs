//! Finds out which pixels a rectangle covers.

use rpixi_core::interface::{ElementRef, GeometryRef, MaterialId, Topology};
use rpixi_core::math::Point;

/// The pixels of the visible part of a target.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Grid {
    /// The top left corner, in the coordinates in which the projection starts.
    pub origin: Point,
    /// Pixels per unit of these coordinates.
    pub resolution: f32,
    /// Left, top, width and height in the attachments.
    pub viewport: [u32; 4],
    /// Whether pixels can be covered in part.
    pub antialias: bool,
}

/// GPUs move all corners to a multiple of this before they look for the pixels between them.
const STEPS: f64 = 256.0;

impl Grid {
    /// The pixels of the rectangle with these corners, of which the first and the third have to be opposite each other:
    /// left, top, width and height in the attachments. They are the same that would be drawn. `None` if it is not
    /// parallel to the edges of the target, or if its edges would be smooth.
    pub fn rectangle(&self, corners: [Point; 4]) -> Option<[u32; 4]> {
        let snap = |value: f32, origin: f32| {
            let pixels = (f64::from(value) - f64::from(origin)) * f64::from(self.resolution);
            (pixels * STEPS).round() / STEPS
        };
        let [a, b, c, d] = corners.map(|corner| {
            let x = snap(corner.x, self.origin.x);
            (x, snap(corner.y, self.origin.y))
        });
        let is_upright = b == (c.0, a.1) && d == (a.0, c.1);
        let is_turned = b == (a.0, c.1) && d == (c.0, a.1);
        if !is_upright && !is_turned {
            return None;
        }
        let [left, top, width, height] = self.viewport;
        let side = |start: u32, length: u32, ends: [f64; 2]| {
            let [first, last] = [ends[0].min(ends[1]), ends[0].max(ends[1])]
                .map(|end| end.clamp(0.0, f64::from(length)));
            if self.antialias && (first.fract() != 0.0 || last.fract() != 0.0) {
                return None;
            }
            // Pixels are drawn if their center is inside, or exactly at the left or top edge.
            let [first, last] = [first, last].map(|end| (end - 0.5).ceil() as u32);
            Some((start + first, last - first))
        };
        let (x, width) = side(left, width, [a.0, c.0])?;
        let (y, height) = side(top, height, [a.1, c.1])?;
        Some([x, y, width, height])
    }
}

/// The pixels that are in both, which can be none.
pub(crate) fn intersect(
    [x, y, width, height]: [u32; 4],
    [other_x, other_y, other_width, other_height]: [u32; 4],
) -> [u32; 4] {
    let (left, top) = (x.max(other_x), y.max(other_y));
    let right = (x + width).min(other_x + other_width);
    let bottom = (y + height).min(other_y + other_height);
    let (left, top) = (left.min(right), top.min(bottom));
    [left, top, right - left, bottom - top]
}

pub(crate) const fn is_empty([_, _, width, height]: [u32; 4]) -> bool {
    width == 0 || height == 0
}

/// The corners of an element with two triangles that share their longest side, if nothing but the transform of its node
/// changes where it is drawn. The first and the third are opposite each other.
pub(crate) fn corners(element: &ElementRef<'_>) -> Option<[[f32; 2]; 4]> {
    let is_plain = element.material == MaterialId::DEFAULT
        && element.topology == Topology::TriangleList
        && !element.node.round_pixels;
    if !is_plain {
        return None;
    }
    let positions = match element.geometry {
        GeometryRef::Quad { .. } => {
            let corner = |index| Some(element.geometry.vertex(index)?.0);
            return Some([corner(0)?, corner(1)?, corner(2)?, corner(3)?]);
        }
        GeometryRef::Mesh { positions, .. } => <[[f32; 2]; 4]>::try_from(positions).ok()?,
    };
    let &[a, b, c, d, e, f] = element.geometry.indices() else {
        return None;
    };
    // Each triangle leaves out one corner. These two are at the ends of the other diagonal.
    let left_out = |triangle: [u32; 3]| {
        let mut others = (0..4_u32).filter(|corner| !triangle.contains(corner));
        let (only, None) = (others.next()?, others.next()) else {
            return None;
        };
        Some(only as usize)
    };
    let (first, second) = (left_out([a, b, c])?, left_out([d, e, f])?);
    if first == second {
        return None;
    }
    let mut others = (0..4).filter(|corner| *corner != first && *corner != second);
    let order = [first, others.next()?, second, others.next()?];
    Some(order.map(|corner| positions[corner]))
}

#[cfg(test)]
mod tests {
    use super::*;

    const GRID: Grid = Grid {
        origin: Point::new(0.0, 0.0),
        resolution: 1.0,
        viewport: [0, 0, 10, 8],
        antialias: false,
    };

    fn upright([left, top, right, bottom]: [f32; 4]) -> [Point; 4] {
        [(left, top), (right, top), (right, bottom), (left, bottom)].map(|(x, y)| Point::new(x, y))
    }

    #[test]
    fn pixels_count_if_their_center_is_inside() {
        let pixels = |ends| GRID.rectangle(upright(ends)).unwrap();
        assert_eq!(pixels([1.0, 2.0, 4.0, 7.0]), [1, 2, 3, 5]);
        assert_eq!(pixels([1.4, 2.6, 4.6, 6.4]), [1, 3, 4, 3]);
        // A center at the left or top edge counts, and one at the others does not.
        assert_eq!(pixels([1.5, 1.5, 3.5, 3.5]), [1, 1, 2, 2]);
        // Not quite there, but closer than what a GPU can tell apart.
        assert_eq!(pixels([1.500_1, 1.499_9, 3.500_1, 3.499_9]), [1, 1, 2, 2]);
        assert_eq!(pixels([1.51, 1.49, 3.51, 3.49]), [2, 1, 2, 2]);
        // Nothing in between.
        assert!(is_empty(pixels([1.6, 1.0, 2.4, 3.0])));
        assert!(is_empty(pixels([3.0, 1.0, 3.0, 3.0])));
        assert_eq!(pixels([-5.5, -1e30, 1e30, 3.0]), [0, 0, 10, 3]);
        assert!(is_empty(pixels([-5.0, 0.0, -2.0, 8.0])));
        assert!(is_empty(pixels([12.0, 0.0, 15.0, 8.0])));
    }

    #[test]
    fn places_are_those_in_the_attachments() {
        let grid = Grid {
            origin: Point::new(-3.0, 2.0),
            resolution: 2.0,
            viewport: [100, 200, 20, 10],
            ..GRID
        };
        let pixels = |ends| grid.rectangle(upright(ends)).unwrap();
        assert_eq!(pixels([-2.0, 3.0, 1.0, 4.0]), [102, 202, 6, 2]);
        assert_eq!(pixels([-9.0, 3.0, 99.0, 4.0]), [100, 202, 20, 2]);
    }

    #[test]
    fn smooth_edges_are_not_rectangles() {
        let grid = Grid {
            antialias: true,
            ..GRID
        };
        let pixels = |ends| grid.rectangle(upright(ends));
        assert_eq!(pixels([1.0, 2.0, 4.0, 7.0]), Some([1, 2, 3, 5]));
        assert_eq!(pixels([1.000_1, 1.999_9, 4.0, 7.0]), Some([1, 2, 3, 5]));
        assert_eq!(pixels([1.0, 2.0, 4.25, 7.0]), None);
        // That edge cannot be seen.
        assert_eq!(pixels([1.0, -2.25, 10.5, 7.0]), Some([1, 0, 9, 7]));
    }

    #[test]
    fn only_rectangles_parallel_to_the_edges_count() {
        let corners = upright([1.0, 2.0, 4.0, 7.0]);
        for turn in 0..4 {
            let mut turned = corners;
            turned.rotate_left(turn);
            assert_eq!(GRID.rectangle(turned), Some([1, 2, 3, 5]));
            turned.reverse();
            assert_eq!(GRID.rectangle(turned), Some([1, 2, 3, 5]));
        }
        let mut leaning = corners;
        leaning[1].y += 0.1;
        assert_eq!(GRID.rectangle(leaning), None);
        // The diagonals would not be in the middle.
        let [a, b, c, d] = corners;
        assert_eq!(GRID.rectangle([a, c, b, d]), None);
        assert_eq!(GRID.rectangle([Point::new(f32::NAN, 0.0); 4]), None);
    }

    #[test]
    fn intersections_can_be_empty() {
        assert_eq!(intersect([1, 2, 5, 5], [3, 0, 9, 4]), [3, 2, 3, 2]);
        assert!(is_empty(intersect([1, 2, 5, 5], [8, 2, 5, 5])));
        assert!(is_empty(intersect([8, 2, 5, 5], [1, 2, 5, 5])));
    }
}

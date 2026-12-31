// Ported from PixiJS v8.24.0 src/maths/matrix/groupD8.ts (MIT, see THIRD_PARTY_NOTICES.md).

use super::{Matrix, min};
use crate::shapes::Rectangle;

// Operation `n` maps the axes to the columns `(UX[n], UY[n])` and `(VX[n], VY[n])`.
const UX: [i8; 16] = [1, 1, 0, -1, -1, -1, 0, 1, 1, 1, 0, -1, -1, -1, 0, 1];
const UY: [i8; 16] = [0, 1, 1, 1, 0, -1, -1, -1, 0, 1, 1, 1, 0, -1, -1, -1];
const VX: [i8; 16] = [0, -1, -1, -1, 0, 1, 1, 1, 0, 1, 1, 1, 0, -1, -1, -1];
const VY: [i8; 16] = [1, 1, 0, -1, -1, -1, 0, 1, -1, -1, 0, 1, 1, 1, 0, -1];

const CAYLEY: [[u8; 16]; 16] = cayley_table();

const fn cayley_table() -> [[u8; 16]; 16] {
    let mut table = [[0; 16]; 16];
    let mut i = 0;
    while i < 16 {
        let mut j = 0;
        while j < 16 {
            let ux = (UX[i] * UX[j] + VX[i] * UY[j]).signum();
            let uy = (UY[i] * UX[j] + VY[i] * UY[j]).signum();
            let vx = (UX[i] * VX[j] + VX[i] * VY[j]).signum();
            let vy = (UY[i] * VX[j] + VY[i] * VY[j]).signum();
            let mut k = 0;
            while k < 16 {
                if UX[k] == ux && UY[k] == uy && VX[k] == vx && VY[k] == vy {
                    table[i][j] = k as u8;
                    break;
                }
                k += 1;
            }
            j += 1;
        }
        i += 1;
    }
    table
}

/// A rotation by a multiple of 45 degrees, optionally mirrored. Used for rotated texture frames.
///
/// Indices 0 to 7 are clockwise rotations (y axis pointing down) and 8 to 15 are reflections.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct GroupD8(u8);

impl GroupD8 {
    /// No rotation.
    pub const E: Self = Self(0);
    pub const SE: Self = Self(1);
    /// 90 degrees clockwise.
    pub const S: Self = Self(2);
    pub const SW: Self = Self(3);
    /// 180 degrees.
    pub const W: Self = Self(4);
    pub const NW: Self = Self(5);
    /// 270 degrees clockwise.
    pub const N: Self = Self(6);
    pub const NE: Self = Self(7);
    /// Reflection about the x axis.
    pub const MIRROR_VERTICAL: Self = Self(8);
    pub const MAIN_DIAGONAL: Self = Self(10);
    /// Reflection about the y axis.
    pub const MIRROR_HORIZONTAL: Self = Self(12);
    pub const REVERSE_DIAGONAL: Self = Self(14);

    /// Returns `None` if `index` is above 15.
    pub const fn from_index(index: u8) -> Option<Self> {
        if index < 16 { Some(Self(index)) } else { None }
    }

    pub const fn index(self) -> u8 {
        self.0
    }

    pub const fn u_x(self) -> i8 {
        UX[self.0 as usize]
    }

    pub const fn u_y(self) -> i8 {
        UY[self.0 as usize]
    }

    pub const fn v_x(self) -> i8 {
        VX[self.0 as usize]
    }

    pub const fn v_y(self) -> i8 {
        VY[self.0 as usize]
    }

    /// The operation that undoes this one.
    #[must_use]
    pub const fn inverse(self) -> Self {
        if self.0 & 8 != 0 {
            self
        } else {
            Self(self.0.wrapping_neg() & 7)
        }
    }

    /// Composes two operations: `first` is applied, then `self`. Upstream calls this `add`.
    #[must_use]
    pub const fn after(self, first: Self) -> Self {
        Self(CAYLEY[self.0 as usize][first.0 as usize])
    }

    /// The reverse of [`GroupD8::after`]. Upstream calls this `sub`.
    #[must_use]
    pub const fn after_inverse(self, first: Self) -> Self {
        self.after(first.inverse())
    }

    #[must_use]
    pub const fn rotate180(self) -> Self {
        Self(self.0 ^ 4)
    }

    /// Whether the operation swaps width and height.
    pub const fn is_vertical(self) -> bool {
        self.0 & 3 == 2
    }

    /// The rotation closest to the direction `(dx, dy)`.
    pub fn by_direction(dx: f32, dy: f32) -> Self {
        if dx.abs() * 2.0 <= dy.abs() {
            if dy >= 0.0 { Self::S } else { Self::N }
        } else if dy.abs() * 2.0 <= dx.abs() {
            if dx > 0.0 { Self::E } else { Self::W }
        } else if dy > 0.0 {
            if dx > 0.0 { Self::SE } else { Self::SW }
        } else if dx > 0.0 {
            Self::NE
        } else {
            Self::NW
        }
    }

    /// Appends the inverse operation to `matrix`, moved so that a `dw` by `dh` rectangle keeps its
    /// top left corner at `(tx, ty)`.
    pub fn append_inverse_to(self, matrix: &mut Matrix, tx: f32, ty: f32, dw: f32, dh: f32) {
        let inverse = self.inverse();
        let [a, b, c, d] =
            [inverse.u_x(), inverse.u_y(), inverse.v_x(), inverse.v_y()].map(f32::from);
        let lowest = |u: f32, v: f32| min(min(0.0, u), min(v, u + v));
        matrix.append(&Matrix::new(
            a,
            b,
            c,
            d,
            tx - lowest(a * dw, c * dh),
            ty - lowest(b * dw, d * dh),
        ));
    }

    /// Maps `rect`, given in unrotated coordinates, into the rotated `source_frame`.
    ///
    /// Only the four right-angle rotations are handled; anything else is treated as [`GroupD8::E`].
    pub fn transform_rect_coords(self, rect: &Rectangle, source_frame: &Rectangle) -> Rectangle {
        let Rectangle {
            x,
            y,
            width,
            height,
        } = *rect;
        let frame = source_frame;
        match self {
            Self::S => Rectangle::new(
                (frame.width - y - height) + frame.x,
                x + frame.y,
                height,
                width,
            ),
            Self::W => Rectangle::new(
                (frame.width - x - width) + frame.x,
                (frame.height - y - height) + frame.y,
                width,
                height,
            ),
            Self::N => Rectangle::new(
                y + frame.x,
                (frame.height - x - width) + frame.y,
                height,
                width,
            ),
            _ => Rectangle::new(x + frame.x, y + frame.y, width, height),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::Point;

    const RECT: Rectangle = Rectangle::new(10.0, 20.0, 30.0, 40.0);
    const SOURCE_FRAME: Rectangle = Rectangle::new(5.0, 15.0, 100.0, 150.0);

    #[test]
    fn transforms_rect_coords_for_right_angles() {
        for (rotation, expected) in [
            (GroupD8::E, Rectangle::new(15.0, 35.0, 30.0, 40.0)),
            (GroupD8::S, Rectangle::new(45.0, 25.0, 40.0, 30.0)),
            (GroupD8::W, Rectangle::new(65.0, 105.0, 30.0, 40.0)),
            (GroupD8::N, Rectangle::new(25.0, 125.0, 40.0, 30.0)),
        ] {
            assert_eq!(
                rotation.transform_rect_coords(&RECT, &SOURCE_FRAME),
                expected
            );
        }
    }

    #[test]
    fn falls_back_to_no_rotation_for_diagonals_and_reflections() {
        for rotation in [
            GroupD8::SE,
            GroupD8::SW,
            GroupD8::NE,
            GroupD8::NW,
            GroupD8::MIRROR_VERTICAL,
            GroupD8::MIRROR_HORIZONTAL,
            GroupD8::MAIN_DIAGONAL,
            GroupD8::REVERSE_DIAGONAL,
        ] {
            assert_eq!(
                rotation.transform_rect_coords(&RECT, &SOURCE_FRAME),
                Rectangle::new(15.0, 35.0, 30.0, 40.0)
            );
        }
    }

    #[test]
    fn handles_zero_coordinates() {
        let rect = Rectangle::new(0.0, 0.0, 10.0, 10.0);
        let frame = Rectangle::new(5.0, 10.0, 50.0, 50.0);
        assert_eq!(
            GroupD8::S.transform_rect_coords(&rect, &frame),
            Rectangle::new(45.0, 10.0, 10.0, 10.0)
        );
        assert_eq!(
            GroupD8::W.transform_rect_coords(&rect, &frame),
            Rectangle::new(45.0, 50.0, 10.0, 10.0)
        );
    }

    #[test]
    fn handles_square_containers_and_rectangles() {
        let rect = Rectangle::new(5.0, 5.0, 10.0, 10.0);
        let frame = Rectangle::new(2.0, 3.0, 20.0, 20.0);
        assert_eq!(
            GroupD8::S.transform_rect_coords(&rect, &frame),
            Rectangle::new(7.0, 8.0, 10.0, 10.0)
        );
        assert_eq!(
            GroupD8::W.transform_rect_coords(&rect, &frame),
            Rectangle::new(7.0, 8.0, 10.0, 10.0)
        );
    }

    #[test]
    fn handles_bitmap_font_character_coordinates() {
        let rect = Rectangle::new(45.0, 12.0, 24.0, 32.0);
        let atlas = Rectangle::new(10.0, 20.0, 512.0, 512.0);
        assert_eq!(
            GroupD8::S.transform_rect_coords(&rect, &atlas),
            Rectangle::new(478.0, 65.0, 32.0, 24.0)
        );
        assert_eq!(
            GroupD8::W.transform_rect_coords(&rect, &atlas),
            Rectangle::new(453.0, 488.0, 24.0, 32.0)
        );
    }

    #[test]
    fn composition_forms_a_group() {
        let all = || (0..16).filter_map(GroupD8::from_index);
        assert_eq!(all().count(), 16);
        assert_eq!(GroupD8::from_index(16), None);

        for a in all() {
            assert_eq!(a.after(GroupD8::E), a);
            assert_eq!(GroupD8::E.after(a), a);
            assert_eq!(a.after(a.inverse()), GroupD8::E);
            assert_eq!(a.after_inverse(a), GroupD8::E);
            for b in all() {
                assert_eq!(a.after(b).after_inverse(b), a);
            }
        }
        assert_eq!(GroupD8::S.after(GroupD8::S), GroupD8::W);
        assert_eq!(GroupD8::S.inverse(), GroupD8::N);
        assert_eq!(GroupD8::SE.rotate180(), GroupD8::NW);
    }

    #[test]
    fn vertical_operations_swap_the_axes() {
        for index in 0..16 {
            let rotation = GroupD8(index);
            let right_angle = index % 2 == 0;
            assert_eq!(rotation.is_vertical(), right_angle && rotation.u_x() == 0);
        }
    }

    #[test]
    fn picks_the_rotation_closest_to_a_direction() {
        for (dx, dy, expected) in [
            (1.0, 0.0, GroupD8::E),
            (1.0, 1.0, GroupD8::SE),
            (0.0, 1.0, GroupD8::S),
            (-1.0, 1.0, GroupD8::SW),
            (-1.0, 0.0, GroupD8::W),
            (-1.0, -1.0, GroupD8::NW),
            (0.0, -1.0, GroupD8::N),
            (1.0, -1.0, GroupD8::NE),
            (0.0, 0.0, GroupD8::S),
        ] {
            assert_eq!(GroupD8::by_direction(dx, dy), expected, "({dx}, {dy})");
        }
    }

    #[test]
    fn appended_inverse_keeps_the_top_left_corner() {
        let (width, height) = (30.0, 40.0);
        for index in (0..16).step_by(2) {
            let mut matrix = Matrix::default();
            GroupD8(index).append_inverse_to(&mut matrix, 7.0, 9.0, width, height);
            let corners = [(0.0, 0.0), (width, 0.0), (0.0, height), (width, height)]
                .map(|corner| matrix.apply(Point::from(corner)));
            let left = corners.iter().map(|p| p.x).fold(f32::INFINITY, f32::min);
            let top = corners.iter().map(|p| p.y).fold(f32::INFINITY, f32::min);
            assert_eq!((left, top), (7.0, 9.0), "operation {index}");
        }
    }

    #[test]
    fn appended_inverse_undoes_the_rotation() {
        let mut matrix = Matrix::default();
        GroupD8::S.append_inverse_to(&mut matrix, 7.0, 9.0, 30.0, 40.0);
        assert_eq!(matrix, Matrix::new(0.0, -1.0, 1.0, 0.0, 7.0, 39.0));
    }
}

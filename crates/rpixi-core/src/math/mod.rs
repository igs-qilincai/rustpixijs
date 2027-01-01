//! Points, matrices, angle constants and small numeric helpers.

mod consts;
pub mod extras;
mod geometry;
mod group_d8;
mod matrix;
mod numeric;
mod point;
mod pow2;
mod transform;

pub use consts::{DEG_TO_RAD, PI_2, RAD_TO_DEG};
pub(crate) use geometry::segment_distance_squared;
pub use geometry::{orientation_of_points, point_in_triangle, squared_distance_to_line_segment};
pub use group_d8::GroupD8;
pub use matrix::Matrix;
pub(crate) use numeric::{coordinate, max, min};
pub use point::Point;
pub use pow2::{is_pow2, log2, next_pow2};
pub use transform::Transform;

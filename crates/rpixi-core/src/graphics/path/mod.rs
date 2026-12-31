// Ported from PixiJS v8.24.0 src/scene/graphics/shared/path/GraphicsPath.ts (MIT, see THIRD_PARTY_NOTICES.md).

//! Paths made of lines, curves and shapes.

mod arc;
mod curves;
mod polygon;
mod round_shape;
mod shape_path;
#[cfg(test)]
mod tests;

use std::cell::{OnceCell, RefCell};
use std::f64::consts::{FRAC_PI_2, TAU};
use std::rc::Rc;

pub(crate) use arc::MAX_SEGMENTS;
pub use curves::{default_bezier_smoothness, set_default_bezier_smoothness};
pub(crate) use polygon::orientation;
pub(crate) use shape_path::{PathShape, Primitive, ShapePath};

use super::svg::{SvgError, parse_path_data};
use crate::bounds::Bounds;
use crate::math::{Matrix, Point};
use crate::shapes::{Circle, Ellipse, Polygon, Rectangle, RoundedRectangle};

/// Paths can contain each other this deep and with this many instructions in total. Others are left out.
const DEEPEST_PATH: u32 = 64;
const LARGEST_PATH: usize = 1 << 22;
/// Polygons and stars cannot have more.
const MOST_SIDES: u32 = 1 << 14;

/// A corner for [`GraphicsPath::round_shape`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RoundedPoint {
    pub x: f32,
    pub y: f32,
    /// Replaces the radius of the shape.
    pub radius: Option<f32>,
}

impl From<Point> for RoundedPoint {
    fn from(Point { x, y }: Point) -> Self {
        Self { x, y, radius: None }
    }
}

/// One command of a [`GraphicsPath`].
#[derive(Clone, Debug)]
#[non_exhaustive]
pub enum PathInstruction {
    MoveTo(Point),
    LineTo(Point),
    QuadraticCurveTo {
        control: Point,
        end: Point,
        /// From 0 to 1. [`default_bezier_smoothness`] if `None`.
        smoothness: Option<f32>,
    },
    BezierCurveTo {
        control1: Point,
        control2: Point,
        end: Point,
        smoothness: Option<f32>,
    },
    Arc {
        center: Point,
        radius: f32,
        start_angle: f32,
        end_angle: f32,
        counterclockwise: bool,
    },
    /// Rounds the corner at `control` on the way to `end`.
    ArcTo {
        control: Point,
        end: Point,
        radius: f32,
    },
    /// The arc command of SVG paths.
    ArcToSvg {
        radii: Point,
        /// In degrees.
        rotation: f32,
        large_arc: bool,
        sweep: bool,
        end: Point,
    },
    ClosePath,
    AddPath {
        path: Rc<GraphicsPath>,
        transform: Option<Matrix>,
    },
    Rect {
        rect: Rectangle,
        transform: Option<Matrix>,
    },
    RoundRect {
        rect: RoundedRectangle,
        transform: Option<Matrix>,
    },
    Circle {
        circle: Circle,
        transform: Option<Matrix>,
    },
    Ellipse {
        ellipse: Ellipse,
        transform: Option<Matrix>,
    },
    Poly {
        polygon: Polygon,
        transform: Option<Matrix>,
    },
    RegularPoly {
        center: Point,
        radius: f32,
        /// At least 3.
        sides: u32,
        rotation: f32,
        transform: Option<Matrix>,
    },
    RoundPoly {
        center: Point,
        radius: f32,
        /// At least 3.
        sides: u32,
        corner: f32,
        rotation: f32,
    },
    RoundShape {
        points: Vec<RoundedPoint>,
        radius: f32,
        use_quadratic: bool,
        smoothness: Option<f32>,
    },
    FilletRect {
        rect: Rectangle,
        /// Negative for corners that are cut out.
        fillet: f32,
    },
    ChamferRect {
        rect: Rectangle,
        chamfer: f32,
        transform: Option<Matrix>,
    },
}

impl PathInstruction {
    /// The polygon that [`GraphicsPath::star`] adds.
    pub(crate) fn star(
        x: f32,
        y: f32,
        points: u32,
        radius: f32,
        inner_radius: f32,
        rotation: f32,
        transform: Option<Matrix>,
    ) -> Self {
        let [x, y, radius, inner_radius, rotation] =
            [x, y, radius, inner_radius, rotation].map(f64::from);
        let inner_radius = if inner_radius == 0.0 || inner_radius.is_nan() {
            radius / 2.0
        } else {
            inner_radius
        };
        let count = points.min(MOST_SIDES) * 2;
        let start = rotation - FRAC_PI_2;
        let step = TAU / f64::from(count);
        let corners = (0..count).flat_map(|index| {
            let radius = if index % 2 == 0 { radius } else { inner_radius };
            let (sin, cos) = ((f64::from(index) * step) + start).sin_cos();
            [(x + (radius * cos)) as f32, (y + (radius * sin)) as f32]
        });
        Self::Poly {
            polygon: Polygon::new(corners.collect::<Vec<_>>()),
            transform,
        }
    }

    /// The instruction for a transformed path.
    ///
    /// As upstream, arcs, rounded polygons and shapes, fillet rectangles, ellipses and circles without a transform
    /// of their own stay where they are.
    fn transformed(&self, matrix: &Matrix) -> Self {
        let prepended = |transform: &Option<Matrix>| {
            let mut transform = transform.unwrap_or(Matrix::IDENTITY);
            transform.prepend(matrix);
            Some(transform)
        };
        let mut instruction = self.clone();
        match &mut instruction {
            Self::MoveTo(point) | Self::LineTo(point) => *point = matrix.apply(*point),
            Self::QuadraticCurveTo { control, end, .. } => {
                *control = matrix.apply(*control);
                *end = matrix.apply(*end);
            }
            Self::BezierCurveTo {
                control1,
                control2,
                end,
                ..
            } => {
                *control1 = matrix.apply(*control1);
                *control2 = matrix.apply(*control2);
                *end = matrix.apply(*end);
            }
            Self::ArcToSvg { radii, end, .. } => {
                let origin = matrix.apply(Point::ZERO);
                let moved = matrix.apply(*radii);
                *radii = Point::new(moved.x - origin.x, moved.y - origin.y);
                *end = matrix.apply(*end);
            }
            Self::AddPath { path, .. } => {
                let mut transformed = (**path).clone();
                transformed.transform(matrix);
                *path = Rc::new(transformed);
            }
            Self::Circle { transform, .. } => {
                if transform.is_some() {
                    *transform = prepended(transform);
                }
            }
            Self::Rect { transform, .. }
            | Self::RoundRect { transform, .. }
            | Self::Poly { transform, .. }
            | Self::RegularPoly { transform, .. }
            | Self::ChamferRect { transform, .. } => *transform = prepended(transform),
            Self::ClosePath
            | Self::Ellipse { .. }
            | Self::Arc { .. }
            | Self::ArcTo { .. }
            | Self::RoundPoly { .. }
            | Self::RoundShape { .. }
            | Self::FilletRect { .. } => {}
        }
        instruction
    }
}

/// A path that can be drawn with a [`GraphicsContext`](super::GraphicsContext), any number of times.
#[derive(Debug, Default)]
pub struct GraphicsPath {
    instructions: Vec<PathInstruction>,
    /// Whether polygons inside of the polygon before them become holes, when this path is added to another one.
    pub check_for_holes: bool,
    depth: u32,
    /// Number of instructions, including those of the paths inside.
    size: usize,
    shapes: OnceCell<ShapePath>,
    /// The shapes from before the last change, whose memory is used again.
    unused: RefCell<ShapePath>,
}

impl Clone for GraphicsPath {
    fn clone(&self) -> Self {
        Self {
            instructions: self.instructions.clone(),
            check_for_holes: self.check_for_holes,
            depth: self.depth,
            size: self.size,
            shapes: OnceCell::new(),
            unused: RefCell::default(),
        }
    }
}

impl GraphicsPath {
    pub fn new() -> Self {
        Self::default()
    }

    /// Parses the `d` attribute of an SVG path.
    pub fn from_svg(data: &str) -> Result<Self, SvgError> {
        let mut path = Self::new();
        parse_path_data(data, &mut path)?;
        Ok(path)
    }

    pub fn instructions(&self) -> &[PathInstruction] {
        &self.instructions
    }

    /// Adds an instruction. The other methods are shorter, but do not offer every field.
    pub fn push(&mut self, instruction: PathInstruction) -> &mut Self {
        self.changed();
        if let PathInstruction::AddPath { path, .. } = &instruction {
            let size = self.size.saturating_add(path.size);
            if path.depth >= DEEPEST_PATH || size > LARGEST_PATH {
                log::warn!("a path that is nested too deep or too often was left out");
                return self;
            }
            self.depth = self.depth.max(path.depth + 1);
            self.size = size;
        }
        self.size = self.size.saturating_add(1);
        self.instructions.push(instruction);
        self
    }

    fn changed(&mut self) {
        if let Some(shapes) = self.shapes.take() {
            self.unused.replace(shapes);
        }
    }

    /// Starts a new line.
    pub fn move_to(&mut self, x: f32, y: f32) -> &mut Self {
        self.push(PathInstruction::MoveTo(Point::new(x, y)))
    }

    pub fn line_to(&mut self, x: f32, y: f32) -> &mut Self {
        self.push(PathInstruction::LineTo(Point::new(x, y)))
    }

    pub fn quadratic_curve_to(
        &mut self,
        cpx: f32,
        cpy: f32,
        x: f32,
        y: f32,
        smoothness: Option<f32>,
    ) -> &mut Self {
        self.push(PathInstruction::QuadraticCurveTo {
            control: Point::new(cpx, cpy),
            end: Point::new(x, y),
            smoothness,
        })
    }

    /// Goes on in the direction of the quadratic curve before.
    pub fn quadratic_curve_to_short(
        &mut self,
        x: f32,
        y: f32,
        smoothness: Option<f32>,
    ) -> &mut Self {
        let last = self.last_point();
        let control = match self.instructions.last() {
            Some(PathInstruction::QuadraticCurveTo { control, .. }) => mirrored(*control, last),
            _ => last,
        };
        self.quadratic_curve_to(control.x, control.y, x, y, smoothness)
    }

    #[expect(clippy::too_many_arguments, reason = "the same as in PixiJS")]
    pub fn bezier_curve_to(
        &mut self,
        cp1x: f32,
        cp1y: f32,
        cp2x: f32,
        cp2y: f32,
        x: f32,
        y: f32,
        smoothness: Option<f32>,
    ) -> &mut Self {
        self.push(PathInstruction::BezierCurveTo {
            control1: Point::new(cp1x, cp1y),
            control2: Point::new(cp2x, cp2y),
            end: Point::new(x, y),
            smoothness,
        })
    }

    /// Goes on in the direction of the cubic curve before.
    pub fn bezier_curve_to_short(
        &mut self,
        cp2x: f32,
        cp2y: f32,
        x: f32,
        y: f32,
        smoothness: Option<f32>,
    ) -> &mut Self {
        let last = self.last_point();
        let control = match self.instructions.last() {
            Some(PathInstruction::BezierCurveTo { control2, .. }) => mirrored(*control2, last),
            _ => last,
        };
        self.bezier_curve_to(control.x, control.y, cp2x, cp2y, x, y, smoothness)
    }

    /// Adds a part of a circle. Angles are in radians and start on the right.
    pub fn arc(
        &mut self,
        x: f32,
        y: f32,
        radius: f32,
        start_angle: f32,
        end_angle: f32,
        counterclockwise: bool,
    ) -> &mut Self {
        self.push(PathInstruction::Arc {
            center: Point::new(x, y),
            radius,
            start_angle,
            end_angle,
            counterclockwise,
        })
    }

    /// Rounds the corner at `(x1, y1)` on the way to `(x2, y2)`.
    pub fn arc_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, radius: f32) -> &mut Self {
        self.push(PathInstruction::ArcTo {
            control: Point::new(x1, y1),
            end: Point::new(x2, y2),
            radius,
        })
    }

    /// Adds an elliptical arc like the command `A` of SVG paths, with the rotation in degrees.
    #[expect(clippy::too_many_arguments, reason = "the same as in SVG")]
    pub fn arc_to_svg(
        &mut self,
        rx: f32,
        ry: f32,
        rotation: f32,
        large_arc: bool,
        sweep: bool,
        x: f32,
        y: f32,
    ) -> &mut Self {
        self.push(PathInstruction::ArcToSvg {
            radii: Point::new(rx, ry),
            rotation,
            large_arc,
            sweep,
            end: Point::new(x, y),
        })
    }

    pub fn close_path(&mut self) -> &mut Self {
        self.push(PathInstruction::ClosePath)
    }

    /// Adds a copy of another path.
    pub fn add_path(&mut self, path: &Self, transform: Option<Matrix>) -> &mut Self {
        self.push(PathInstruction::AddPath {
            path: Rc::new(path.clone()),
            transform,
        })
    }

    pub fn rect(&mut self, x: f32, y: f32, width: f32, height: f32) -> &mut Self {
        self.push(PathInstruction::Rect {
            rect: Rectangle::new(x, y, width, height),
            transform: None,
        })
    }

    pub fn round_rect(
        &mut self,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        radius: f32,
    ) -> &mut Self {
        self.push(PathInstruction::RoundRect {
            rect: RoundedRectangle::new(x, y, width, height, radius),
            transform: None,
        })
    }

    pub fn circle(&mut self, x: f32, y: f32, radius: f32) -> &mut Self {
        self.push(PathInstruction::Circle {
            circle: Circle::new(x, y, radius),
            transform: None,
        })
    }

    pub fn ellipse(&mut self, x: f32, y: f32, radius_x: f32, radius_y: f32) -> &mut Self {
        self.push(PathInstruction::Ellipse {
            ellipse: Ellipse::new(x, y, radius_x, radius_y),
            transform: None,
        })
    }

    /// Adds a polygon with the coordinates `[x, y, x, y, ...]`.
    pub fn poly(&mut self, points: impl Into<Vec<f32>>, close: bool) -> &mut Self {
        self.push(PathInstruction::Poly {
            polygon: Polygon {
                points: points.into(),
                close_path: close,
            },
            transform: None,
        })
    }

    pub fn regular_poly(
        &mut self,
        x: f32,
        y: f32,
        radius: f32,
        sides: u32,
        rotation: f32,
        transform: Option<Matrix>,
    ) -> &mut Self {
        self.push(PathInstruction::RegularPoly {
            center: Point::new(x, y),
            radius,
            sides,
            rotation,
            transform,
        })
    }

    /// Adds a regular polygon with rounded corners.
    pub fn round_poly(
        &mut self,
        x: f32,
        y: f32,
        radius: f32,
        sides: u32,
        corner: f32,
        rotation: f32,
    ) -> &mut Self {
        self.push(PathInstruction::RoundPoly {
            center: Point::new(x, y),
            radius,
            sides,
            corner,
            rotation,
        })
    }

    /// Adds a polygon with rounded corners, made with arcs or with quadratic curves.
    pub fn round_shape(
        &mut self,
        points: impl Into<Vec<RoundedPoint>>,
        radius: f32,
        use_quadratic: bool,
        smoothness: Option<f32>,
    ) -> &mut Self {
        self.push(PathInstruction::RoundShape {
            points: points.into(),
            radius,
            use_quadratic,
            smoothness,
        })
    }

    /// Adds a rectangle with rounded corners, or corners that are cut out if `fillet` is negative.
    pub fn fillet_rect(
        &mut self,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        fillet: f32,
    ) -> &mut Self {
        self.push(PathInstruction::FilletRect {
            rect: Rectangle::new(x, y, width, height),
            fillet,
        })
    }

    /// Adds a rectangle with corners that are cut off. As upstream, neither `transform` nor
    /// [`transform`](Self::transform) has an effect if `chamfer` is not positive.
    pub fn chamfer_rect(
        &mut self,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        chamfer: f32,
        transform: Option<Matrix>,
    ) -> &mut Self {
        self.push(PathInstruction::ChamferRect {
            rect: Rectangle::new(x, y, width, height),
            chamfer,
            transform,
        })
    }

    /// Adds a star. An inner radius of 0 stands for half of `radius`.
    pub fn star(
        &mut self,
        x: f32,
        y: f32,
        points: u32,
        radius: f32,
        inner_radius: f32,
        rotation: f32,
    ) -> &mut Self {
        self.push(PathInstruction::star(
            x,
            y,
            points,
            radius,
            inner_radius,
            rotation,
            None,
        ))
    }

    /// Removes all instructions.
    pub fn clear(&mut self) -> &mut Self {
        self.changed();
        self.instructions.clear();
        self.depth = 0;
        self.size = 0;
        self
    }

    /// Transforms what the path contains so far.
    ///
    /// As in PixiJS, this has no effect on circles, ellipses, arcs, rounded polygons and shapes and fillet
    /// rectangles. Those of a [`GraphicsContext`](super::GraphicsContext) can be transformed there.
    pub fn transform(&mut self, matrix: &Matrix) -> &mut Self {
        if matrix.is_identity() {
            return self;
        }
        self.changed();
        for instruction in &mut self.instructions {
            *instruction = instruction.transformed(matrix);
        }
        self
    }

    /// Without the width of a stroke.
    pub fn bounds(&self) -> Bounds {
        self.shapes().bounds()
    }

    /// Where the last line or curve ended.
    ///
    /// As upstream, this is the origin after a shape or [`arc_to`](Self::arc_to), and not a number after
    /// [`arc`](Self::arc).
    pub fn last_point(&self) -> Point {
        let mut instructions = self.instructions.iter().rev();
        let last = instructions.find(|last| !matches!(last, PathInstruction::ClosePath));
        match last {
            Some(
                PathInstruction::MoveTo(point)
                | PathInstruction::LineTo(point)
                | PathInstruction::QuadraticCurveTo { end: point, .. }
                | PathInstruction::BezierCurveTo { end: point, .. }
                | PathInstruction::ArcToSvg { end: point, .. },
            ) => *point,
            Some(PathInstruction::Arc {
                counterclockwise, ..
            }) => Point::new(f32::from(u8::from(*counterclockwise)), f32::NAN),
            Some(PathInstruction::AddPath { path, .. }) => path.last_point(),
            _ => Point::ZERO,
        }
    }

    pub(crate) fn shapes(&self) -> &ShapePath {
        self.shapes.get_or_init(|| {
            let mut shapes = self.unused.take();
            shapes.build(self);
            shapes
        })
    }

    pub(crate) fn miter_ratio(&self, limit: f32) -> f32 {
        let shapes = self.shapes();
        let ratios = shapes
            .shapes()
            .iter()
            .filter_map(|shape| match &shape.shape {
                Primitive::Polygon { points, closed } => {
                    let points = shapes.points(points);
                    Some(polygon::miter_ratio(points, *closed, f64::from(limit)))
                }
                _ => None,
            });
        ratios.fold(1.0, f64::max) as f32
    }

    /// Replaces the position of a path that only consists of one `move_to`.
    pub(crate) fn set_start(&mut self, x: f32, y: f32) -> bool {
        if let [PathInstruction::MoveTo(point)] = &mut self.instructions[..] {
            *point = Point::new(x, y);
            self.changed();
            return true;
        }
        false
    }
}

fn mirrored(control: Point, center: Point) -> Point {
    Point::new(
        center.x + (center.x - control.x),
        center.y + (center.y - control.y),
    )
}

// Ported from PixiJS v8.24.0 src/scene/graphics/shared/path/ShapePath.ts (MIT, see THIRD_PARTY_NOTICES.md).

use std::f64::consts::{FRAC_PI_2, PI, TAU};
use std::ops::Range;

use super::{GraphicsPath, PathInstruction, arc, curves, polygon, round_shape};
use crate::bounds::Bounds;
use crate::graphics::affine::{Affine, Vertex};
use crate::graphics::limits::limits;
use crate::math::{Matrix, Point, max, min};
use crate::shapes::{Circle, Ellipse, Rectangle, RoundedRectangle};

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Primitive {
    Rectangle(Rectangle),
    Circle(Circle),
    Ellipse(Ellipse),
    RoundedRectangle(RoundedRectangle),
    /// A part of [`ShapePath::points`].
    Polygon {
        points: Range<u32>,
        closed: bool,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct PathShape {
    pub shape: Primitive,
    /// Not applied to the holes.
    pub transform: Option<Matrix>,
    pub holes: Vec<PathShape>,
}

/// The shapes that the instructions of a path add up to.
#[derive(Clone, Debug, Default)]
pub(crate) struct ShapePath {
    shapes: Vec<PathShape>,
    points: Vec<Vertex>,
    /// Where the polygon that is being drawn starts in `points`.
    current: Option<usize>,
    /// Taken to find holes
    steps: u64,
}

impl ShapePath {
    pub fn build(&mut self, path: &GraphicsPath) {
        self.shapes.clear();
        self.points.clear();
        self.current = None;
        self.steps = 0;
        for instruction in path.instructions() {
            self.run(instruction);
        }
        self.end_polygon(false);
        if self.is_full() {
            log::warn!("a path has too many points to draw all of it");
        }
        if self.steps >= limits().hole_steps {
            log::warn!("a path has too many points to find all of its holes");
        }
    }

    fn is_full(&self) -> bool {
        self.points.len() >= limits().points
    }

    /// About the number of points that could be made in the same time.
    pub const fn cost(&self) -> usize {
        // At most 8,388,608 steps
        self.points.len() + (self.steps / 1024) as usize
    }

    pub fn shapes(&self) -> &[PathShape] {
        &self.shapes
    }

    pub fn points(&self, range: &Range<u32>) -> &[Vertex] {
        self.points
            .get(range.start as usize..range.end as usize)
            .unwrap_or_default()
    }

    fn run(&mut self, instruction: &PathInstruction) {
        if self.is_full() {
            return;
        }
        match instruction {
            PathInstruction::MoveTo(point) => self.move_to(wide(*point)),
            PathInstruction::LineTo(point) => self.line_to(wide(*point)),
            PathInstruction::QuadraticCurveTo {
                control,
                end,
                smoothness,
            } => self.quadratic_curve_to(wide(*control), wide(*end), *smoothness),
            PathInstruction::BezierCurveTo {
                control1,
                control2,
                end,
                smoothness,
            } => {
                let start = self.last_or_start();
                let curve = [start, wide(*control1), wide(*control2), wide(*end)];
                curves::bezier(&mut self.points, curve, *smoothness);
            }
            PathInstruction::Arc {
                center,
                radius,
                start_angle,
                end_angle,
                counterclockwise,
            } => {
                self.current.get_or_insert(self.points.len());
                let [radius, start, end] = [*radius, *start_angle, *end_angle].map(f64::from);
                let center = wide(*center);
                arc::arc(
                    &mut self.points,
                    center,
                    radius,
                    start,
                    end,
                    *counterclockwise,
                );
            }
            PathInstruction::ArcTo {
                control,
                end,
                radius,
            } => self.arc_to(wide(*control), wide(*end), f64::from(*radius)),
            PathInstruction::ArcToSvg {
                radii,
                rotation,
                large_arc,
                sweep,
                end,
            } => {
                let start = self.last_or_start();
                let arc = arc::SvgArc {
                    radii: wide(*radii),
                    rotation: f64::from(*rotation),
                    large: *large_arc,
                    sweep: *sweep,
                    end: wide(*end),
                };
                arc::arc_to_svg(&mut self.points, start, &arc);
            }
            PathInstruction::ClosePath => self.end_polygon(true),
            PathInstruction::AddPath { path, transform } => {
                self.add_path(path, transform.as_ref());
            }
            PathInstruction::Rect { rect, transform } => {
                self.add(Primitive::Rectangle(*rect), *transform);
            }
            PathInstruction::RoundRect { rect, transform } => {
                self.add(Primitive::RoundedRectangle(*rect), *transform);
            }
            PathInstruction::Circle { circle, transform } => {
                self.add(Primitive::Circle(*circle), *transform);
            }
            PathInstruction::Ellipse { ellipse, transform } => {
                self.add(Primitive::Ellipse(*ellipse), *transform);
            }
            PathInstruction::Poly { polygon, transform } => {
                let (points, _) = polygon.points.as_chunks::<2>();
                let points = points.iter().map(|point| point.map(f64::from));
                self.add_polygon(points, polygon.close_path, *transform);
            }
            PathInstruction::RegularPoly {
                center,
                radius,
                sides,
                rotation,
                transform,
            } => self.regular_poly(wide(*center), *radius, *sides, *rotation, *transform),
            PathInstruction::RoundPoly {
                center,
                radius,
                sides,
                corner,
                rotation,
            } => self.round_poly(wide(*center), *radius, *sides, *corner, *rotation),
            PathInstruction::RoundShape {
                points,
                radius,
                use_quadratic,
                smoothness,
            } => {
                if points.len() < 3 {
                    return;
                }
                if *use_quadratic {
                    round_shape::with_curves(self, points, *radius, *smoothness);
                } else {
                    round_shape::with_arcs(self, points, *radius);
                }
                self.end_polygon(true);
            }
            PathInstruction::FilletRect { rect, fillet } => self.fillet_rect(rect, *fillet),
            PathInstruction::ChamferRect {
                rect,
                chamfer,
                transform,
            } => self.chamfer_rect(rect, *chamfer, *transform),
        }
    }

    pub(super) fn move_to(&mut self, point: Vertex) {
        self.end_polygon(false);
        self.current = Some(self.points.len());
        self.points.push(point);
    }

    pub(super) fn line_to(&mut self, point: Vertex) {
        if self.last_or_start() != point {
            self.points.push(point);
        }
    }

    pub(super) fn quadratic_curve_to(
        &mut self,
        control: Vertex,
        end: Vertex,
        smoothness: Option<f32>,
    ) {
        if self.is_full() {
            return;
        }
        let start = self.last_or_start();
        curves::quadratic(&mut self.points, [start, control, end], smoothness);
    }

    fn arc_to(&mut self, corner: Vertex, end: Vertex, radius: f64) {
        let start = self.last_or_start();
        arc::arc_to(&mut self.points, start, corner, end, radius);
    }

    pub(super) fn sweep(
        &mut self,
        center: Vertex,
        radius: f64,
        start: f64,
        angle: f64,
        counterclockwise: bool,
    ) {
        if self.is_full() {
            return;
        }
        self.current.get_or_insert(self.points.len());
        arc::sweep(
            &mut self.points,
            center,
            radius,
            start,
            angle,
            counterclockwise,
        );
    }

    /// The last point of the current polygon. Without one, it starts at the position of the last shape.
    fn last_or_start(&mut self) -> Vertex {
        if let Some(start) = self.current {
            // An arc that cannot be drawn leaves a polygon without points behind.
            let last = self.points.get(start..).and_then(<[_]>::last);
            return last.copied().unwrap_or([f64::NAN; 2]);
        }
        let start = match self.shapes.last() {
            None => [0.0; 2],
            Some(last) => {
                let position = match &last.shape {
                    Primitive::Rectangle(rect) => [rect.x, rect.y].map(f64::from),
                    Primitive::Circle(circle) => [circle.x, circle.y].map(f64::from),
                    Primitive::Ellipse(ellipse) => [ellipse.x, ellipse.y].map(f64::from),
                    Primitive::RoundedRectangle(rect) => [rect.x, rect.y].map(f64::from),
                    Primitive::Polygon { points, .. } => {
                        self.points(points).last().copied().unwrap_or([f64::NAN; 2])
                    }
                };
                match &last.transform {
                    Some(transform) => Affine::from(transform).apply(position),
                    None => position,
                }
            }
        };
        self.current = Some(self.points.len());
        self.points.push(start);
        start
    }

    fn end_polygon(&mut self, closed: bool) {
        let Some(start) = self.current.take() else {
            return;
        };
        if self.points.len() - start > 1 {
            self.push(
                Primitive::Polygon {
                    points: start as u32..self.points.len() as u32,
                    closed,
                },
                None,
            );
        } else {
            self.points.truncate(start);
        }
    }

    fn push(&mut self, shape: Primitive, transform: Option<Matrix>) {
        self.shapes.push(PathShape {
            shape,
            transform: transform.filter(|transform| !transform.is_identity()),
            holes: Vec::new(),
        });
    }

    fn add(&mut self, shape: Primitive, transform: Option<Matrix>) {
        self.end_polygon(false);
        self.push(shape, transform);
    }

    fn add_polygon(
        &mut self,
        points: impl IntoIterator<Item = Vertex>,
        closed: bool,
        transform: Option<Matrix>,
    ) {
        self.end_polygon(false);
        let start = self.points.len() as u32;
        self.points.extend(points);
        let points = start..self.points.len() as u32;
        self.push(Primitive::Polygon { points, closed }, transform);
    }

    fn add_path(&mut self, path: &GraphicsPath, transform: Option<&Matrix>) {
        self.end_polygon(false);
        let first = self.shapes.len();
        match transform.filter(|transform| !transform.is_identity()) {
            Some(transform) => {
                for instruction in path.instructions() {
                    self.run(&instruction.transformed(transform));
                }
            }
            None => {
                for instruction in path.instructions() {
                    self.run(instruction);
                }
            }
        }
        if path.check_for_holes {
            self.nest_holes(first);
        }
    }

    /// Turns polygons inside of the polygon before them into its holes.
    fn nest_holes(&mut self, first: usize) {
        let most_steps = limits().hole_steps;
        let added = self.shapes.split_off(first);
        // The last polygon that is not a hole, with its bounds
        let mut outer: Option<(usize, Range<u32>, Rectangle)> = None;
        for shape in added {
            if let Primitive::Polygon { points, .. } = &shape.shape {
                let inner = self.points(points);
                let bounds = polygon::bounds(inner);
                if let Some((index, around, outer_bounds)) = &outer
                    && self.steps < most_steps
                    && outer_bounds.contains_rect(&bounds)
                {
                    let around = self.points(around);
                    let affordable = (most_steps - self.steps) / around.len().max(1) as u64;
                    // Does not always fit into `usize` in a browser
                    let count = affordable.min(inner.len() as u64) as usize;
                    let known = &inner[..count];
                    let (is_inside, checked) = polygon::contains_all(around, known);
                    let is_affordable = known.len() == inner.len();
                    self.steps += checked as u64 * around.len() as u64;
                    if is_inside && !is_affordable {
                        self.steps = most_steps;
                    } else if is_inside {
                        self.shapes[*index].holes.push(shape);
                        continue;
                    }
                }
                outer = Some((self.shapes.len(), points.clone(), bounds));
            }
            self.shapes.push(shape);
        }
    }

    fn regular_poly(
        &mut self,
        [x, y]: Vertex,
        radius: f32,
        sides: u32,
        rotation: f32,
        transform: Option<Matrix>,
    ) {
        let sides = clamp_sides(sides);
        let radius = f64::from(radius);
        let start = f64::from(rotation) - FRAC_PI_2;
        let step = TAU / f64::from(sides);
        let points = (0..sides).map(|index| {
            let (sin, cos) = (start - (f64::from(index) * step)).sin_cos();
            [x + (radius * cos), y + (radius * sin)]
        });
        self.add_polygon(points, true, transform);
    }

    fn round_poly(&mut self, center: Vertex, radius: f32, sides: u32, corner: f32, rotation: f32) {
        if corner <= 0.0 {
            return self.regular_poly(center, radius, sides, rotation, None);
        }
        let sides = clamp_sides(sides);
        let count = f64::from(sides);
        let radius = f64::from(radius);
        let side_length = (radius * (PI / count).sin()) - 0.001;
        let corner = min(f64::from(corner), side_length);
        let start = f64::from(rotation) - FRAC_PI_2;
        let step = TAU / count;
        let inner_angle = (count - 2.0) * PI / count / 2.0;
        let around = |[x, y]: Vertex, distance: f64, angle: f64| {
            let (sin, cos) = angle.sin_cos();
            [x + (distance * cos), y + (distance * sin)]
        };
        for index in 0..sides {
            let angle = (f64::from(index) * step) + start;
            let at = around(center, radius, angle);
            let before = around(at, corner, angle + PI + inner_angle);
            let after = around(at, corner, angle - PI - inner_angle);
            if index == 0 {
                self.move_to(before);
            } else {
                self.line_to(before);
            }
            self.quadratic_curve_to(at, after, None);
        }
        self.end_polygon(true);
    }

    fn fillet_rect(&mut self, rect: &Rectangle, fillet: f32) {
        if fillet == 0.0 {
            return self.add(Primitive::Rectangle(*rect), None);
        }
        let [x, y, width, height] = [rect.x, rect.y, rect.width, rect.height].map(f64::from);
        let largest = min(width, height) / 2.0;
        let inset = min(largest, max(-largest, f64::from(fillet)));
        let (right, bottom) = (x + width, y + height);
        let outward = if inset < 0.0 { -inset } else { 0.0 };
        let size = inset.abs();
        self.move_to([x, y + size]);
        self.arc_to([x + outward, y + outward], [x + size, y], size);
        self.line_to([right - size, y]);
        self.arc_to([right - outward, y + outward], [right, y + size], size);
        self.line_to([right, bottom - size]);
        self.arc_to(
            [right - outward, bottom - outward],
            [right - size, bottom],
            size,
        );
        self.line_to([x + size, bottom]);
        self.arc_to([x + outward, bottom - outward], [x, bottom - size], size);
        self.end_polygon(true);
    }

    fn chamfer_rect(&mut self, rect: &Rectangle, chamfer: f32, transform: Option<Matrix>) {
        if chamfer <= 0.0 {
            // Upstream loses the transform here.
            return self.add(Primitive::Rectangle(*rect), None);
        }
        let [x, y, width, height] = [rect.x, rect.y, rect.width, rect.height].map(f64::from);
        let inset = min(f64::from(chamfer), min(width, height) / 2.0);
        let (right, bottom) = (x + width, y + height);
        let corners = [
            [x + inset, y],
            [right - inset, y],
            [right, y + inset],
            [right, bottom - inset],
            [right - inset, bottom],
            [x + inset, bottom],
            [x, bottom - inset],
            [x, y + inset],
        ];
        let mut last = None;
        let points = corners
            .into_iter()
            .filter(|point| last.replace(*point) != Some(*point));
        self.add_polygon(points, true, transform);
    }

    pub fn bounds(&self) -> Bounds {
        let mut bounds = Bounds::default();
        for PathShape {
            shape, transform, ..
        } in &self.shapes
        {
            bounds.add_rect(&self.shape_bounds(shape), transform.as_ref());
        }
        bounds
    }

    pub fn shape_bounds(&self, shape: &Primitive) -> Rectangle {
        match shape {
            Primitive::Rectangle(rect) => *rect,
            Primitive::Circle(circle) => circle.bounds(),
            Primitive::Ellipse(ellipse) => ellipse.bounds(),
            Primitive::RoundedRectangle(rect) => rect.bounds(),
            Primitive::Polygon { points, .. } => polygon::bounds(self.points(points)),
        }
    }

    pub fn contains(&self, shape: &Primitive, Point { x, y }: Point) -> bool {
        match shape {
            Primitive::Rectangle(rect) => rect.contains(x, y),
            Primitive::Circle(circle) => circle.contains(x, y),
            Primitive::Ellipse(ellipse) => ellipse.contains(x, y),
            Primitive::RoundedRectangle(rect) => rect.contains(x, y),
            Primitive::Polygon { points, .. } => {
                polygon::contains(self.points(points), [x, y].map(f64::from))
            }
        }
    }

    pub fn stroke_contains(
        &self,
        shape: &Primitive,
        Point { x, y }: Point,
        width: f32,
        alignment: f32,
    ) -> bool {
        match shape {
            Primitive::Rectangle(rect) => rect.stroke_contains(x, y, width, alignment),
            Primitive::Circle(circle) => circle.stroke_contains(x, y, width, alignment),
            Primitive::Ellipse(ellipse) => ellipse.stroke_contains(x, y, width, alignment),
            Primitive::RoundedRectangle(rect) => rect.stroke_contains(x, y, width, alignment),
            Primitive::Polygon { points, closed } => polygon::stroke_contains(
                self.points(points),
                *closed,
                [x, y].map(f64::from),
                f64::from(width),
                f64::from(alignment),
            ),
        }
    }
}

fn wide(point: Point) -> Vertex {
    [f64::from(point.x), f64::from(point.y)]
}

fn clamp_sides(sides: u32) -> u32 {
    sides.clamp(3, super::MOST_SIDES)
}

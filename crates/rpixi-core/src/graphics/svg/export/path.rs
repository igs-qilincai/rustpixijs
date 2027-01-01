// Ported from PixiJS v8.24.0 src/scene/graphics/shared/svg/buildSVGPath.ts
// (MIT, see THIRD_PARTY_NOTICES.md).

use std::f64::consts::{FRAC_PI_2, PI, TAU};
use std::fmt::{self, Write};

use super::{Document, finite};
use crate::graphics::affine::{Affine, Vertex};
use crate::graphics::path::{GraphicsPath, PathInstruction as Command, Primitive};
use crate::math::{Matrix, Point};
use crate::shapes::Rectangle;

fn pair(point: Point) -> Vertex {
    [point.x, point.y].map(f64::from)
}

fn transform(matrix: &Option<Matrix>) -> Affine {
    matrix.as_ref().map_or(Affine::IDENTITY, Affine::from)
}

fn corners(rect: Rectangle) -> [f64; 4] {
    let [x, y, w, h] = [rect.x, rect.y, rect.width, rect.height].map(f64::from);
    [x, y, x + w, y + h]
}

// Check before the shape builder can discard an invalid point or clamp a
// non-finite radius to a normal corner. Nested paths have the same limits
// on depth and total commands as when drawing them.
fn validate(path: &GraphicsPath) -> fmt::Result {
    for command in path.instructions() {
        if let Command::AddPath { transform, .. }
        | Command::Rect { transform, .. }
        | Command::RoundRect { transform, .. }
        | Command::Circle { transform, .. }
        | Command::Ellipse { transform, .. }
        | Command::Poly { transform, .. }
        | Command::RegularPoly { transform, .. }
        | Command::ChamferRect { transform, .. } = command
            && let Some(matrix) = transform
        {
            finite(matrix.to_array(false))?;
        }
        match *command {
            Command::MoveTo(p) | Command::LineTo(p) => finite([p.x, p.y])?,
            Command::QuadraticCurveTo { control, end, .. } => {
                finite([control.x, control.y, end.x, end.y])?
            }
            Command::BezierCurveTo {
                control1,
                control2,
                end,
                ..
            } => finite([control1.x, control1.y, control2.x, control2.y, end.x, end.y])?,
            Command::Arc {
                center,
                radius,
                start_angle,
                end_angle,
                ..
            } => finite([center.x, center.y, radius, start_angle, end_angle])?,
            Command::ArcTo {
                control,
                end,
                radius,
            } => finite([control.x, control.y, end.x, end.y, radius])?,
            Command::ArcToSvg {
                radii,
                rotation,
                end,
                ..
            } => finite([radii.x, radii.y, rotation, end.x, end.y])?,
            Command::ClosePath => (),
            Command::AddPath { ref path, .. } => validate(path)?,
            Command::Rect { rect: r, .. } => finite([r.x, r.y, r.width, r.height])?,
            Command::RoundRect { rect: r, .. } => finite([r.x, r.y, r.width, r.height, r.radius])?,
            Command::Circle { circle: c, .. } => finite([c.x, c.y, c.radius])?,
            Command::Ellipse { ellipse: e, .. } => finite([e.x, e.y, e.half_width, e.half_height])?,
            Command::Poly { ref polygon, .. } => {
                if polygon.points.iter().any(|n| !n.is_finite()) {
                    return Err(fmt::Error);
                }
            }
            Command::RegularPoly {
                center,
                radius,
                rotation,
                ..
            } => finite([center.x, center.y, radius, rotation])?,
            Command::RoundPoly {
                center,
                radius,
                rotation,
                corner,
                ..
            } => finite([center.x, center.y, radius, rotation, corner])?,
            Command::RoundShape {
                ref points, radius, ..
            } => {
                finite([radius])?;
                for point in points {
                    finite([point.x, point.y, point.radius.unwrap_or(radius)])?;
                }
            }
            Command::FilletRect { rect: r, fillet } => {
                finite([r.x, r.y, r.width, r.height, fillet])?
            }
            Command::ChamferRect {
                rect: r, chamfer, ..
            } => finite([r.x, r.y, r.width, r.height, chamfer])?,
        }
    }
    Ok(())
}

fn continues(cmd: &Command) -> bool {
    matches!(
        cmd,
        Command::LineTo(_)
            | Command::QuadraticCurveTo { .. }
            | Command::BezierCurveTo { .. }
            | Command::ArcToSvg { .. }
    )
}

fn implicit_start(cmd: &Command) -> bool {
    match cmd {
        Command::AddPath { path, .. } => path.instructions().first().is_some_and(implicit_start),
        _ => continues(cmd),
    }
}

impl Document {
    fn point(&mut self, command: char, [x, y]: Vertex) -> fmt::Result {
        let x = self.number(x)?;
        let y = self.number(y)?;
        write!(self, "{command}{x} {y}")
    }

    fn curve(
        &mut self,
        radii: Vertex,
        rotation: f64,
        large: bool,
        sweep: bool,
        end: Vertex,
    ) -> fmt::Result {
        self.point('A', radii)?;
        let angle = self.number(rotation)?;
        write!(self, " {angle} {} {}", u8::from(large), u8::from(sweep))?;
        self.point(' ', end)
    }

    fn polygon(
        &mut self,
        points: impl IntoIterator<Item = Vertex>,
        close: bool,
        matrix: Affine,
    ) -> fmt::Result {
        let mut cmd = 'M';
        for point in points {
            self.point(cmd, matrix.apply(point))?;
            cmd = 'L';
        }
        if close && cmd != 'M' {
            self.write_char('Z')?;
        }
        Ok(())
    }

    fn rect(&mut self, rect: Rectangle, matrix: Affine) -> fmt::Result {
        let [x, y, right, bottom] = corners(rect);
        self.polygon(
            [[x, y], [right, y], [right, bottom], [x, bottom]],
            true,
            matrix,
        )
    }

    fn rounded(
        &mut self,
        rect: Rectangle,
        radius: f32,
        matrix: Affine,
        flatten: bool,
    ) -> fmt::Result {
        if radius <= 0.0 {
            return self.rect(rect, matrix);
        }
        let [x, y, right, bottom] = corners(rect);
        let r = f64::from(radius.min(rect.width.min(rect.height) * 0.5));
        if flatten || matrix != Affine::IDENTITY {
            let centers = [
                [right - r, y + r],
                [right - r, bottom - r],
                [x + r, bottom - r],
                [x + r, y + r],
            ];
            let points = centers
                .into_iter()
                .zip(-1..=2)
                .flat_map(|([cx, cy], corner)| {
                    (0..=8).map(move |i| {
                        let a = (f64::from(corner) + f64::from(i) / 8.0) * FRAC_PI_2;
                        [cx + r * a.cos(), cy + r * a.sin()]
                    })
                });
            return self.polygon(points, true, matrix);
        }
        self.point('M', [x + r, y])?;
        for (start, end) in [
            ([right - r, y], [right, y + r]),
            ([right, bottom - r], [right - r, bottom]),
            ([x + r, bottom], [x, bottom - r]),
            ([x, y + r], [x + r, y]),
        ] {
            self.point('L', start)?;
            self.curve([r, r], 0.0, false, true, end)?;
        }
        self.write_char('Z')
    }

    fn ellipse(
        &mut self,
        [x, y]: Vertex,
        [rx, ry]: Vertex,
        matrix: Affine,
        flatten: bool,
    ) -> fmt::Result {
        if flatten || matrix != Affine::IDENTITY {
            let points = (0..64).map(|i| {
                let a = f64::from(i) * TAU / 64.0;
                [x + rx * a.cos(), y + ry * a.sin()]
            });
            return self.polygon(points, true, matrix);
        }
        self.point('M', [x - rx, y])?;
        for end in [x + rx, x - rx] {
            self.curve([rx, ry], 0.0, true, true, [end, y])?;
        }
        self.write_char('Z')
    }

    fn arc(
        &mut self,
        center: Point,
        radius: f32,
        angles: [f32; 2],
        ccw: bool,
        current: bool,
        flatten: bool,
    ) -> Result<bool, fmt::Error> {
        let [x, y] = pair(center);
        let r = f64::from(radius);
        let [start, end] = angles.map(f64::from);
        let mut sweep = end - start;
        if ccw && sweep > 0.0 {
            sweep -= TAU;
        }
        if !ccw && sweep < 0.0 {
            sweep += TAU;
        }
        if sweep.abs() >= TAU - 1e-6 {
            self.ellipse([x, y], [r, r], Affine::IDENTITY, flatten)?;
            return Ok(false);
        }
        let at = |angle: f64| [x + r * angle.cos(), y + r * angle.sin()];
        self.point(if current { 'L' } else { 'M' }, at(start))?;
        if flatten {
            for i in 1..=32 {
                self.point('L', at(start + sweep * f64::from(i) / 32.0))?;
            }
        } else {
            self.curve([r, r], 0.0, sweep.abs() > PI, !ccw, at(end))?;
        }
        Ok(true)
    }

    // A complex command may depend on the previous one. Use the shape builder
    // for the whole path in that case, so each primitive appears exactly once.
    fn primitives(&mut self, path: &GraphicsPath, flatten: bool) -> fmt::Result {
        let shapes = path.shapes();
        for entry in shapes.shapes() {
            let matrix = transform(&entry.transform);
            match &entry.shape {
                Primitive::Polygon { points, closed } => {
                    self.polygon(shapes.points(points).iter().copied(), *closed, matrix)?
                }
                Primitive::Rectangle(rect) => self.rect(*rect, matrix)?,
                Primitive::RoundedRectangle(rect) => self.rounded(
                    Rectangle::new(rect.x, rect.y, rect.width, rect.height),
                    rect.radius,
                    matrix,
                    flatten,
                )?,
                Primitive::Circle(c) => self.ellipse(
                    [c.x, c.y].map(f64::from),
                    [f64::from(c.radius); 2],
                    matrix,
                    flatten,
                )?,
                Primitive::Ellipse(e) => self.ellipse(
                    [e.x, e.y].map(f64::from),
                    [e.half_width, e.half_height].map(f64::from),
                    matrix,
                    flatten,
                )?,
            }
        }
        Ok(())
    }

    pub(super) fn path(&mut self, path: &GraphicsPath, flatten: bool) -> fmt::Result {
        validate(path)?;
        self.commands(path, flatten)
    }

    fn commands(&mut self, path: &GraphicsPath, flatten: bool) -> fmt::Result {
        let commands = path.instructions();
        // After a shape, the next line can start somewhere other than the
        // current SVG point. For example a circle leaves its center in PixiJS.
        let resumes_shape = commands.windows(2).any(|pair| {
            (continues(&pair[1]) && !continues(&pair[0]) && !matches!(pair[0], Command::MoveTo(_)))
                || matches!(&pair[1], Command::AddPath { .. } if implicit_start(&pair[1]))
        });
        if resumes_shape
            || commands.iter().any(|cmd| {
                matches!(
                    cmd,
                    Command::RegularPoly { .. }
                        | Command::RoundPoly { .. }
                        | Command::RoundShape { .. }
                        | Command::FilletRect { .. }
                        | Command::ChamferRect { .. }
                        | Command::ArcTo { .. }
                )
            })
        {
            return self.primitives(path, flatten);
        }
        // Graphics implicitly starts at the origin. SVG needs a move first.
        if commands.first().is_some_and(continues) {
            self.point('M', [0.; 2])?;
        }
        let mut current = false;
        for cmd in commands {
            current = match cmd {
                Command::MoveTo(p) => {
                    self.point('M', pair(*p))?;
                    true
                }
                Command::LineTo(p) => {
                    self.point('L', pair(*p))?;
                    true
                }
                Command::QuadraticCurveTo { control, end, .. } => {
                    self.point('Q', pair(*control))?;
                    self.point(' ', pair(*end))?;
                    true
                }
                Command::BezierCurveTo {
                    control1,
                    control2,
                    end,
                    ..
                } => {
                    self.point('C', pair(*control1))?;
                    self.point(' ', pair(*control2))?;
                    self.point(' ', pair(*end))?;
                    true
                }
                Command::ArcToSvg {
                    radii,
                    rotation,
                    large_arc,
                    sweep,
                    end,
                } => {
                    self.curve(
                        pair(*radii),
                        f64::from(*rotation),
                        *large_arc,
                        *sweep,
                        pair(*end),
                    )?;
                    true
                }
                Command::ClosePath => {
                    if current {
                        self.write_char('Z')?;
                    }
                    false
                }
                Command::Arc {
                    center,
                    radius,
                    start_angle,
                    end_angle,
                    counterclockwise,
                } => self.arc(
                    *center,
                    *radius,
                    [*start_angle, *end_angle],
                    *counterclockwise,
                    current,
                    flatten,
                )?,
                Command::Rect { rect, transform: m } => {
                    self.rect(*rect, transform(m))?;
                    false
                }
                Command::RoundRect { rect, transform: m } => {
                    self.rounded(
                        Rectangle::new(rect.x, rect.y, rect.width, rect.height),
                        rect.radius,
                        transform(m),
                        flatten,
                    )?;
                    false
                }
                Command::Circle {
                    circle: c,
                    transform: m,
                } => {
                    self.ellipse(
                        [c.x, c.y].map(f64::from),
                        [f64::from(c.radius); 2],
                        transform(m),
                        flatten,
                    )?;
                    false
                }
                Command::Ellipse {
                    ellipse: e,
                    transform: m,
                } => {
                    self.ellipse(
                        [e.x, e.y].map(f64::from),
                        [e.half_width, e.half_height].map(f64::from),
                        transform(m),
                        flatten,
                    )?;
                    false
                }
                Command::Poly {
                    polygon,
                    transform: m,
                } => {
                    let points = polygon
                        .points
                        .as_chunks::<2>()
                        .0
                        .iter()
                        .map(|p| p.map(f64::from));
                    self.polygon(points, polygon.close_path, transform(m))?;
                    !polygon.close_path
                }
                Command::AddPath { path, transform } => {
                    if let Some(matrix) = transform.filter(|m| !m.is_identity()) {
                        let mut nested = path.as_ref().clone();
                        self.commands(nested.transform(&matrix), flatten)?;
                    } else {
                        self.commands(path, flatten)?;
                    }
                    true
                }
                _ => return Err(fmt::Error),
            };
        }
        Ok(())
    }
}

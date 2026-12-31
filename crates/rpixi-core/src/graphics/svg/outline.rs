//! Paths and shapes of SVG as lines.

use std::ops::Range;

use super::reader::Reader;
use crate::graphics::affine::{Affine, Vertex};
use crate::graphics::path::{SvgArc, bezier, svg_arc_to_curves};

/// How exact curves are divided into lines, in pixels of the image.
const SMOOTHNESS: f32 = 0.8;
/// Length of the handles of a curve that is a quarter of a circle.
const QUARTER: f64 = 0.551_915_024_494;

/// A line without gaps.
pub(super) struct Contour {
    pub points: Range<usize>,
    pub closed: bool,
}

/// Lines in pixels of the image, drawn with coordinates of an element.
pub(super) struct Outline {
    transform: Affine,
    pub points: Vec<Vertex>,
    pub contours: Vec<Contour>,
    /// Where the current contour starts in `points`, if it has lines already.
    current: Option<usize>,
    start: Vertex,
    at: Vertex,
}

impl Outline {
    pub const fn new(transform: Affine) -> Self {
        Self {
            transform,
            points: Vec::new(),
            contours: Vec::new(),
            current: None,
            start: [0.0; 2],
            at: [0.0; 2],
        }
    }

    pub fn contour(&self, contour: &Contour) -> &[Vertex] {
        self.points.get(contour.points.clone()).unwrap_or_default()
    }

    pub fn move_to(&mut self, point: Vertex) {
        self.finish(false);
        self.start = point;
        self.at = point;
    }

    fn begin(&mut self) {
        if self.current.is_none() {
            self.current = Some(self.points.len());
            self.start = self.at;
            self.points.push(self.transform.apply(self.at));
        }
    }

    pub fn line_to(&mut self, point: Vertex) {
        self.begin();
        self.points.push(self.transform.apply(point));
        self.at = point;
    }

    pub fn curve_to(&mut self, control1: Vertex, control2: Vertex, end: Vertex) {
        self.begin();
        let curve = [self.at, control1, control2, end].map(|point| self.transform.apply(point));
        bezier(&mut self.points, curve, Some(SMOOTHNESS));
        self.at = end;
    }

    pub fn close(&mut self) {
        self.begin();
        self.finish(true);
        self.at = self.start;
    }

    /// Ends the current contour. It is left out if it goes to infinity.
    pub fn finish(&mut self, closed: bool) {
        let Some(first) = self.current.take() else {
            return;
        };
        let points = &mut self.points;
        let is_finite = |point: &Vertex| point.iter().all(|value| value.abs() < 1.0e9);
        if !points[first..].iter().all(is_finite) {
            points.truncate(first);
            return;
        }
        let mut end = first + 1;
        for index in first + 1..points.len() {
            if points[index] != points[end - 1] {
                points[end] = points[index];
                end += 1;
            }
        }
        if closed && end > first + 1 && points[end - 1] == points[first] {
            end -= 1;
        }
        points.truncate(end);
        self.contours.push(Contour {
            points: first..end,
            closed,
        });
    }

    pub fn rect(&mut self, [x, y]: Vertex, [width, height]: Vertex, [rx, ry]: Vertex) {
        let (right, bottom) = (x + width, y + height);
        if rx <= 0.0 || ry <= 0.0 {
            self.move_to([x, y]);
            self.line_to([right, y]);
            self.line_to([right, bottom]);
            self.line_to([x, bottom]);
            self.close();
            return;
        }
        let (dx, dy) = (rx * (1.0 - QUARTER), ry * (1.0 - QUARTER));
        self.move_to([x + rx, y]);
        self.line_to([right - rx, y]);
        self.curve_to([right - dx, y], [right, y + dy], [right, y + ry]);
        self.line_to([right, bottom - ry]);
        self.curve_to(
            [right, bottom - dy],
            [right - dx, bottom],
            [right - rx, bottom],
        );
        self.line_to([x + rx, bottom]);
        self.curve_to([x + dx, bottom], [x, bottom - dy], [x, bottom - ry]);
        self.line_to([x, y + ry]);
        self.curve_to([x, y + dy], [x + dx, y], [x + rx, y]);
        self.close();
    }

    pub fn ellipse(&mut self, [x, y]: Vertex, [rx, ry]: Vertex) {
        let (dx, dy) = (rx * QUARTER, ry * QUARTER);
        self.move_to([x + rx, y]);
        self.curve_to([x + rx, y + dy], [x + dx, y + ry], [x, y + ry]);
        self.curve_to([x - dx, y + ry], [x - rx, y + dy], [x - rx, y]);
        self.curve_to([x - rx, y - dy], [x - dx, y - ry], [x, y - ry]);
        self.curve_to([x + dx, y - ry], [x + rx, y - dy], [x + rx, y]);
        self.close();
    }

    /// Draws path data up to the first mistake.
    pub fn path(&mut self, data: &str) {
        let mut reader = Reader::new(data);
        let mut last = None;
        // Where the last curve came from, for curves that continue it
        let mut cubic = None;
        let mut quadratic = None;
        loop {
            let command = match (reader.letter(), last) {
                (Some(command), _) => command,
                // More points after a move are lines.
                (None, Some(b'M')) => b'L',
                (None, Some(b'm')) => b'l',
                (None, Some(command)) if !matches!(command, b'Z' | b'z') => command,
                _ => return,
            };
            let kind = command.to_ascii_uppercase();
            if last.is_none() && kind != b'M' {
                return;
            }
            let [x, y] = if command.is_ascii_lowercase() {
                self.at
            } else {
                [0.0; 2]
            };
            let Some(v) = arguments(&mut reader, kind) else {
                return;
            };
            let point = |index: usize| [x + v[index], y + v[index + 1]];
            let at = self.at;
            let mirrored = |control: Option<Vertex>| {
                let [cx, cy] = control.unwrap_or(at);
                [(2.0 * at[0]) - cx, (2.0 * at[1]) - cy]
            };
            let (mut next_cubic, mut next_quadratic) = (None, None);
            match kind {
                b'M' => self.move_to(point(0)),
                b'L' => self.line_to(point(0)),
                b'H' => self.line_to([x + v[0], at[1]]),
                b'V' => self.line_to([at[0], y + v[0]]),
                b'C' => {
                    self.curve_to(point(0), point(2), point(4));
                    next_cubic = Some(point(2));
                }
                b'S' => {
                    self.curve_to(mirrored(cubic), point(0), point(2));
                    next_cubic = Some(point(0));
                }
                b'Q' | b'T' => {
                    let (control, end) = if kind == b'Q' {
                        (point(0), point(2))
                    } else {
                        (mirrored(quadratic), point(0))
                    };
                    let handle = |from: Vertex| {
                        [0, 1].map(|axis| from[axis] + ((control[axis] - from[axis]) * 2.0 / 3.0))
                    };
                    self.curve_to(handle(at), handle(end), end);
                    next_quadratic = Some(control);
                }
                b'A' => self.arc(&SvgArc {
                    radii: [v[0], v[1]],
                    rotation: v[2],
                    large: v[3] != 0.0,
                    sweep: v[4] != 0.0,
                    end: point(5),
                }),
                _ => self.close(),
            }
            (cubic, quadratic) = (next_cubic, next_quadratic);
            last = Some(command);
        }
    }

    fn arc(&mut self, arc: &SvgArc) {
        if arc.radii.contains(&0.0) {
            self.line_to(arc.end);
            return;
        }
        for [control1, control2, end] in svg_arc_to_curves(self.at, arc) {
            self.curve_to(control1, control2, end);
        }
        // Without rounding errors
        self.at = arc.end;
    }
}

/// The numbers after a command, or `None` if there are not enough or the command does not exist.
fn arguments(reader: &mut Reader<'_>, command: u8) -> Option<[f64; 7]> {
    let count = match command {
        b'Z' => 0,
        b'H' | b'V' => 1,
        b'M' | b'L' | b'T' => 2,
        b'S' | b'Q' => 4,
        b'C' => 6,
        b'A' => 7,
        _ => return None,
    };
    let mut values = [0.0; 7];
    for (index, value) in values[..count].iter_mut().enumerate() {
        *value = if command == b'A' && (index == 3 || index == 4) {
            reader.flag()?
        } else {
            reader.number()?
        };
    }
    Some(values)
}

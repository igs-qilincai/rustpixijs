// Behaves like PixiJS v8.24.0 src/scene/graphics/shared/svg/parseSVGPath.ts and utils/pathOperations.ts (MIT, see
// THIRD_PARTY_NOTICES.md) together with parse-svg-path 0.2.0.

use super::{Numbers, SvgError};
use crate::graphics::GraphicsPath;

/// Numbers after each command, or `None` if it is not a command.
const fn argument_count(command: u8) -> Option<usize> {
    Some(match command.to_ascii_lowercase() {
        b'a' => 7,
        b'c' => 6,
        b'h' | b'v' => 1,
        b'l' | b'm' | b't' => 2,
        b'q' | b's' => 4,
        b'z' => 0,
        _ => return None,
    })
}

/// Adds the lines and curves of the attribute `d` to `path`.
pub(in crate::graphics) fn parse_path_data(
    data: &str,
    path: &mut GraphicsPath,
) -> Result<(), SvgError> {
    let is_command = |c: char| u8::try_from(c).is_ok_and(|c| argument_count(c).is_some());
    let mut pen = Pen {
        path,
        x: 0.0,
        y: 0.0,
        start: None,
    };
    let mut rest = data;
    while let Some(start) = rest.find(is_command) {
        let mut command = rest.as_bytes()[start];
        let arguments = &rest[start + 1..];
        let end = arguments.find(is_command).unwrap_or(arguments.len());
        rest = &arguments[end..];

        let mut numbers = Numbers::new(&arguments[..end]).peekable();
        let count = argument_count(command).unwrap_or(0);
        loop {
            let mut values = [0.0; 7];
            for value in &mut values[..count] {
                *value = numbers.next().ok_or(SvgError::PathData)?;
            }
            pen.draw(command, values);
            if count == 0 || numbers.peek().is_none() {
                break;
            }
            // More points after a move are lines.
            command = match command {
                b'm' => b'l',
                b'M' => b'L',
                other => other,
            };
        }
    }
    Ok(())
}

struct Pen<'a> {
    path: &'a mut GraphicsPath,
    x: f64,
    y: f64,
    /// Where closing the path leads to. As upstream, that is where the first command after the last closing ended,
    /// even if others moved since.
    start: Option<[f64; 2]>,
}

impl Pen<'_> {
    fn draw(&mut self, command: u8, values: [f64; 7]) {
        let is_relative = command.is_ascii_lowercase();
        let [x, y] = if is_relative {
            [self.x, self.y]
        } else {
            [0.0; 2]
        };
        // All pairs of coordinates
        let at = |index: usize| [(x + values[index]) as f32, (y + values[index + 1]) as f32];
        let mut end = |index: usize| {
            self.x = x + values[index];
            self.y = y + values[index + 1];
            [self.x as f32, self.y as f32]
        };
        match command.to_ascii_lowercase() {
            b'm' => {
                let [x, y] = end(0);
                self.path.move_to(x, y);
            }
            b'l' => {
                let [x, y] = end(0);
                self.path.line_to(x, y);
            }
            b'h' => {
                self.x = x + values[0];
                self.path.line_to(self.x as f32, self.y as f32);
            }
            b'v' => {
                self.y = y + values[0];
                self.path.line_to(self.x as f32, self.y as f32);
            }
            b'c' => {
                let ([cp1x, cp1y], [cp2x, cp2y]) = (at(0), at(2));
                let [x, y] = end(4);
                self.path
                    .bezier_curve_to(cp1x, cp1y, cp2x, cp2y, x, y, None);
            }
            b's' => {
                let [cpx, cpy] = at(0);
                let [x, y] = end(2);
                self.path.bezier_curve_to_short(cpx, cpy, x, y, None);
            }
            b'q' => {
                let [cpx, cpy] = at(0);
                let [x, y] = end(2);
                self.path.quadratic_curve_to(cpx, cpy, x, y, None);
            }
            b't' => {
                let [x, y] = end(0);
                self.path.quadratic_curve_to_short(x, y, None);
            }
            b'a' => {
                let [rx, ry, rotation] =
                    [values[0], values[1], values[2]].map(|value| value as f32);
                let (large_arc, sweep) = (values[3] != 0.0, values[4] != 0.0);
                let [x, y] = end(5);
                self.path
                    .arc_to_svg(rx, ry, rotation, large_arc, sweep, x, y);
            }
            _ => {
                self.path.close_path();
                if let Some([x, y]) = self.start.take() {
                    self.x = x;
                    self.y = y;
                }
                return;
            }
        }
        self.start.get_or_insert([self.x, self.y]);
    }
}

/// Splits path data in front of every move.
pub(super) fn subpaths(data: &str) -> Vec<&str> {
    let mut starts: Vec<usize> = data.match_indices(['M', 'm']).map(|(at, _)| at).collect();
    starts.insert(0, 0);
    starts.push(data.len());
    let parts = starts.windows(2).map(|range| &data[range[0]..range[1]]);
    parts.filter(|part| !part.trim().is_empty()).collect()
}

/// The area of the bounds, as if every number was part of an absolute position.
pub(super) fn estimated_area(data: &str) -> f64 {
    let numbers = Numbers {
        text: data,
        plus: true,
        exponent: false,
    };
    let numbers: Vec<_> = numbers.collect();
    if numbers.len() < 4 {
        return 0.0;
    }
    let (points, _) = numbers.as_chunks::<2>();
    let length = |axis: usize| {
        let values = points.iter().map(|point| point[axis]);
        let max = values.clone().fold(f64::NEG_INFINITY, f64::max);
        max - values.fold(f64::INFINITY, f64::min)
    };
    length(0) * length(1)
}

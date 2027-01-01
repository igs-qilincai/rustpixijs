//! Distance fields of glyphs, which stay sharp when they are enlarged.
//!
//! The idea of several channels is from Viktor Chlumský, "Shape Decomposition for Multi-channel Distance Fields" (2015).
//! This is an implementation of its own: outlines are cut into short lines, overlapping contours are merged, and where
//! the channels would disagree with the plain distance, that is used instead.

use std::collections::{HashMap, HashSet};

use swash::zeno::{Vector, Verb};

use crate::bitmap_font::{DistanceField, DistanceFieldKind};
use crate::dynamic_font::GlyphCell;
use crate::font::FontLibrary;
use crate::raster::{MAX_GLYPH_SIZE, glyph_outline};

/// More lines than any real glyph has. The time grows with their square.
const MAX_LINES: usize = 8192;

/// More crossings of lines than any real glyph has. What lies between two of them is compared with all lines.
const MAX_CUTS: usize = 4096;

/// Pixels of an image, as many as the largest glyph takes.
const MAX_PIXELS: usize = (MAX_GLYPH_SIZE * MAX_GLYPH_SIZE) as usize;

/// Points further from the image belong to damaged outlines.
const MAX_DISTANCE: f64 = 1e5;

/// Largest distance between a curve and the lines that replace it, in pixels.
const FLATNESS: f64 = 0.01;

/// Sine of the angle from which on two lines make a corner, about 8 degrees.
const CORNER: f64 = 0.14;

impl GlyphCell {
    /// Opaque RGBA pixels for the cell, `width` times `height` in rows. `None` if there is nothing to draw, which is
    /// also so for emoji.
    pub fn distance_field(&self, fonts: &mut FontLibrary, field: DistanceField) -> Option<Vec<u8>> {
        let mut shape = Shape::default();
        let size = self.layout.base_style()?.font_size;
        for glyph in &self.layout.glyphs {
            let key = glyph.raster(size, self.resolution, None).0;
            let Some(outline) = glyph_outline(fonts, &key) else {
                continue;
            };
            let place = |position: f32, start: u32| {
                f64::from(position) * f64::from(self.resolution) - f64::from(start)
            };
            let (x, y) = (place(glyph.x, self.x), place(glyph.y, self.y));
            shape.add(outline.points(), outline.verbs(), x, y);
        }
        draw(&shape, self.width as usize, self.height as usize, field)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Vec2 {
    x: f64,
    y: f64,
}

impl Vec2 {
    fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }

    fn sub(self, other: Self) -> Self {
        Self::new(self.x - other.x, self.y - other.y)
    }

    fn lerp(self, other: Self, t: f64) -> Self {
        Self::new(
            self.x + (other.x - self.x) * t,
            self.y + (other.y - self.y) * t,
        )
    }

    fn dot(self, other: Self) -> f64 {
        self.x * other.x + self.y * other.y
    }

    fn cross(self, other: Self) -> f64 {
        self.x * other.y - self.y * other.x
    }

    fn length(self) -> f64 {
        self.dot(self).sqrt()
    }
}

#[derive(Debug, Clone, Copy)]
struct Line {
    from: Vec2,
    to: Vec2,
    /// Whether the shape has a corner at `from`.
    is_corner: bool,
}

/// The outlines of everything that belongs to one image.
#[derive(Debug, Default)]
pub(crate) struct Shape {
    /// Closed.
    contours: Vec<Vec<Line>>,
}

fn is_corner(before: Vec2, after: Vec2) -> bool {
    let length = before.length() * after.length();
    before.dot(after) <= 0.0 || before.cross(after).abs() > CORNER * length
}

impl Shape {
    /// Adds an outline whose y axis points up. `x` and `y` are its origin in the image, where y points down.
    pub fn add(&mut self, points: &[Vector], verbs: &[Verb], x: f64, y: f64) {
        let place = |point: Vector| Vec2::new(x + f64::from(point.x), y - f64::from(point.y));
        let mut points = points.iter().copied().map(place);
        let mut contour = Contour::default();
        for verb in verbs {
            let mut next = || points.next().unwrap_or(contour.current);
            match verb {
                Verb::MoveTo => {
                    let start = next();
                    self.close(&mut contour);
                    contour.start = start;
                    contour.current = start;
                }
                Verb::LineTo => {
                    let end = next();
                    contour.curve([contour.current, contour.current, end, end], 1);
                }
                Verb::QuadTo => {
                    let (control, end) = (next(), next());
                    let bend = contour.current.sub(control).sub(control.sub(end)).length();
                    let steps = (bend / (4.0 * FLATNESS)).sqrt();
                    let first = contour.current.lerp(control, 2.0 / 3.0);
                    contour.curve(
                        [contour.current, first, end.lerp(control, 2.0 / 3.0), end],
                        count(steps),
                    );
                }
                Verb::CurveTo => {
                    let points = [contour.current, next(), next(), next()];
                    let bend = |i: usize| {
                        let before = points[i - 1].sub(points[i]);
                        before.sub(points[i].sub(points[i + 1])).length()
                    };
                    let steps = (bend(1).max(bend(2)) * 0.75 / FLATNESS).sqrt();
                    contour.curve(points, count(steps));
                }
                Verb::Close => self.close(&mut contour),
            }
        }
        self.close(&mut contour);
    }

    fn close(&mut self, contour: &mut Contour) {
        let (start, end) = (contour.start, contour.current);
        contour.curve([end, end, start, start], 1);
        let mut lines = std::mem::take(&mut contour.lines);
        if let (Some(first), Some(direction)) = (lines.first_mut(), contour.direction) {
            first.is_corner = is_corner(direction, contour.first_direction);
        }
        contour.direction = None;
        if lines.len() > 1 {
            self.contours.push(lines);
        }
    }
}

fn count(steps: f64) -> usize {
    steps.ceil().clamp(1.0, 32.0) as usize
}

struct Contour {
    start: Vec2,
    current: Vec2,
    lines: Vec<Line>,
    first_direction: Vec2,
    /// At the end of the last line.
    direction: Option<Vec2>,
}

impl Default for Contour {
    fn default() -> Self {
        let zero = Vec2::new(0.0, 0.0);
        Self {
            start: zero,
            current: zero,
            lines: Vec::new(),
            first_direction: zero,
            direction: None,
        }
    }
}

impl Contour {
    /// Adds a cubic curve as `steps` lines.
    fn curve(&mut self, points: [Vec2; 4], steps: usize) {
        let end = points[3];
        // Control points can coincide with the ends.
        let tangent = |mut ends: [(usize, usize); 3]| {
            let mut candidates = ends.iter_mut().map(|(a, b)| points[*b].sub(points[*a]));
            candidates.find(|direction| direction.length() > 1e-9)
        };
        let (Some(first), Some(last)) = (
            tangent([(0, 1), (0, 2), (0, 3)]),
            tangent([(2, 3), (1, 3), (0, 3)]),
        ) else {
            return;
        };
        let corner = self
            .direction
            .is_none_or(|direction| is_corner(direction, first));
        if self.direction.is_none() {
            self.first_direction = first;
        }
        for step in 1..=steps {
            let t = step as f64 / steps as f64;
            let to = if step == steps {
                end
            } else {
                let [a, b, c, d] = points;
                let (ab, bc, cd) = (a.lerp(b, t), b.lerp(c, t), c.lerp(d, t));
                ab.lerp(bc, t).lerp(bc.lerp(cd, t), t)
            };
            if to != self.current {
                self.lines.push(Line {
                    from: self.current,
                    to,
                    is_corner: step == 1 && corner,
                });
                self.current = to;
            }
        }
        self.direction = Some(last);
    }
}

/// A line of the merged outline, with what it is part of.
#[derive(Debug, Clone, Copy)]
struct Border {
    line: Line,
    /// Number of the smooth part of the outline that it belongs to.
    part: usize,
    /// Whether the part begins or ends here.
    is_first: bool,
    is_last: bool,
}

/// The outline of the union of all contours. What is inside is on the left, with y pointing down. `None` if the lines
/// cross too often.
fn merge(contours: &[Vec<Line>]) -> Option<Vec<Vec<Line>>> {
    let lines: Vec<Line> = contours.iter().flatten().copied().collect();
    let mut next_of: Vec<usize> = (1..=lines.len()).collect();
    let mut start = 0;
    for contour in contours {
        let end = start + contour.len();
        if end > start {
            next_of[end - 1] = start;
        }
        start = end;
    }
    let mut cuts: Vec<Vec<f64>> = vec![Vec::new(); lines.len()];
    let mut cut_count = 0;
    let mut order: Vec<usize> = (0..lines.len()).collect();
    let low = |line: &Line| line.from.y.min(line.to.y);
    let high = |line: &Line| line.from.y.max(line.to.y);
    order.sort_unstable_by(|a, b| low(&lines[*a]).total_cmp(&low(&lines[*b])));
    for (position, &a) in order.iter().enumerate() {
        for &b in &order[position + 1..] {
            if low(&lines[b]) > high(&lines[a]) {
                break;
            }
            let is_joint = next_of[a] == b || next_of[b] == a;
            cut(&lines[a], &lines[b], |on_first, t| {
                // Another contour can also begin or end to cover this one where two of its lines meet.
                if t > 1e-9 && t < 1.0 - 1e-9 || !is_joint && (-1e-9..=1.0 + 1e-9).contains(&t) {
                    cuts[if on_first { a } else { b }].push(t.clamp(0.0, 1.0));
                    cut_count += 1;
                }
            });
            if cut_count > MAX_CUTS {
                return None;
            }
        }
    }

    // Winding only changes where lines were cut, so a test for each run between the cuts is enough.
    let mut kept: Vec<Run> = Vec::new();
    // Contours can share a part of their border.
    let mut seen = HashSet::new();
    let mut index = 0;
    for contour in contours {
        let mut runs: Vec<Vec<Line>> = vec![Vec::new()];
        for line in contour {
            let mut stops = std::mem::take(&mut cuts[index]);
            index += 1;
            stops.sort_unstable_by(f64::total_cmp);
            let mut from = line.from;
            let mut is_corner = line.is_corner;
            for stop in stops {
                let to = line.from.lerp(line.to, stop);
                if let Some(run) = runs.last_mut()
                    && to != from
                {
                    run.push(Line {
                        from,
                        to,
                        is_corner,
                    });
                    is_corner = false;
                }
                runs.push(Vec::new());
                from = to;
            }
            if let Some(run) = runs.last_mut()
                && line.to != from
            {
                run.push(Line {
                    from,
                    to: line.to,
                    is_corner,
                });
            }
        }
        let is_closed = runs.len() == 1;
        // The first and the last run are the same one.
        if !is_closed && let Some(mut last) = runs.pop() {
            last.append(&mut runs[0]);
            runs[0] = last;
        }
        for run in runs {
            let longest = run.iter().max_by(|a, b| {
                let length = |line: &Line| line.to.sub(line.from).length();
                length(a).total_cmp(&length(b))
            });
            let Some(Line { from, to, .. }) = longest else {
                continue;
            };
            let direction = to.sub(*from);
            let (middle, scale) = (from.lerp(*to, 0.5), 1e-5 / direction.length());
            let side = |sign: f64| {
                let (x, y) = (direction.y * scale * sign, -direction.x * scale * sign);
                winding(&lines, Vec2::new(middle.x + x, middle.y + y)) != 0
            };
            let (left, right) = (side(1.0), side(-1.0));
            if left == right {
                continue;
            }
            let lines = if left {
                run
            } else {
                // Corners are at the start of a line, which is now the end of another one.
                let first = is_closed && run[0].is_corner;
                let corners = run.iter().skip(1).map(|line| line.is_corner).chain([first]);
                let turned = run.iter().zip(corners).map(|(line, is_corner)| Line {
                    from: line.to,
                    to: line.from,
                    is_corner,
                });
                let mut turned: Vec<Line> = turned.collect();
                turned.reverse();
                turned
            };
            let (first, last) = (lines[0].from, lines[lines.len() - 1].to);
            if seen.insert([first, last, middle].map(rounded)) {
                kept.push(Run { lines, is_closed });
            }
        }
    }
    Some(connect(kept))
}

/// Lines of the merged outline that follow each other.
struct Run {
    lines: Vec<Line>,
    is_closed: bool,
}

/// To find points that are equal apart from rounding errors.
fn rounded(point: Vec2) -> (i64, i64) {
    let round = |value: f64| (value * 4096.0).round() as i64;
    (round(point.x), round(point.y))
}

/// Joins runs of lines to closed contours.
fn connect(mut runs: Vec<Run>) -> Vec<Vec<Line>> {
    let mut starts: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
    for (index, run) in runs.iter().enumerate() {
        if let Some(first) = run.lines.first().filter(|_| !run.is_closed) {
            starts.entry(rounded(first.from)).or_default().push(index);
        }
    }
    let meet = |before: &Line, after: &mut Line| {
        let (a, b) = (before.to.sub(before.from), after.to.sub(after.from));
        after.is_corner |= is_corner(a, b);
    };
    let mut contours = Vec::new();
    for first in 0..runs.len() {
        let mut contour = std::mem::take(&mut runs[first].lines);
        if runs[first].is_closed {
            contours.push(contour);
            continue;
        }
        while let Some(last) = contour.last().copied() {
            let (x, y) = rounded(last.to);
            // Rounding can put equal points on both sides of a border.
            let near = (-1..=1).flat_map(|dx| (-1..=1).map(move |dy| (x + dx, y + dy)));
            let mut found = near.filter_map(|key| starts.get(&key)).flatten();
            let Some(next) = found.find(|next| !runs[**next].lines.is_empty()) else {
                break;
            };
            let mut lines = std::mem::take(&mut runs[*next].lines);
            meet(&last, &mut lines[0]);
            contour.append(&mut lines);
        }
        if let Some(last) = contour.last().copied() {
            meet(&last, &mut contour[0]);
            contours.push(contour);
        }
    }
    contours
}

/// Reports where two lines touch, as positions on the first or second of them.
fn cut(a: &Line, b: &Line, mut report: impl FnMut(bool, f64)) {
    let separate =
        |a0: f64, a1: f64, b0: f64, b1: f64| a0.max(a1) < b0.min(b1) || b0.max(b1) < a0.min(a1);
    if separate(a.from.x, a.to.x, b.from.x, b.to.x) || separate(a.from.y, a.to.y, b.from.y, b.to.y)
    {
        return;
    }
    let (u, v, between) = (a.to.sub(a.from), b.to.sub(b.from), b.from.sub(a.from));
    let area = u.cross(v);
    if area.abs() > 1e-9 * u.length() * v.length() {
        let (t, s) = (between.cross(v) / area, between.cross(u) / area);
        if (-1e-9..=1.0 + 1e-9).contains(&t) && (-1e-9..=1.0 + 1e-9).contains(&s) {
            report(true, t);
            report(false, s);
        }
    } else if between.cross(u).abs() <= 1e-6 * u.length() {
        for end in [b.from, b.to] {
            report(true, end.sub(a.from).dot(u) / u.dot(u));
        }
        for end in [a.from, a.to] {
            report(false, end.sub(b.from).dot(v) / v.dot(v));
        }
    }
}

/// How often the contours go around a point.
fn winding(lines: &[Line], point: Vec2) -> i32 {
    let mut count = 0;
    for Line { from, to, .. } in lines {
        if (from.y <= point.y) != (to.y <= point.y) {
            let x = from.x + (point.y - from.y) / (to.y - from.y) * (to.x - from.x);
            if x > point.x {
                count += if to.y > from.y { 1 } else { -1 };
            }
        }
    }
    count
}

/// The channels of every part, as bits. Parts that meet at a corner have one in common.
fn divide(contours: Vec<Vec<Line>>) -> (Vec<Border>, Vec<u8>) {
    let (mut borders, mut channels) = (Vec::new(), Vec::new());
    for mut lines in contours {
        let corners = lines.iter().filter(|line| line.is_corner).count();
        // A single corner still needs parts that differ.
        if corners == 1 {
            let corner = lines.iter().position(|line| line.is_corner).unwrap_or(0);
            lines.rotate_left(corner);
            while lines.len() < 3 {
                let longest = (0..lines.len())
                    .max_by(|a, b| {
                        let length = |at: usize| lines[at].to.sub(lines[at].from).length();
                        length(*a).total_cmp(&length(*b))
                    })
                    .unwrap_or(0);
                let Line {
                    from,
                    to,
                    is_corner,
                } = lines[longest];
                let middle = from.lerp(to, 0.5);
                lines[longest] = Line {
                    from,
                    to: middle,
                    is_corner,
                };
                lines.insert(
                    longest + 1,
                    Line {
                        from: middle,
                        to,
                        is_corner: false,
                    },
                );
            }
            let third = lines.len() / 3;
            lines[third].is_corner = true;
            let last = lines.len() - third;
            lines[last].is_corner = true;
        } else if corners > 1 {
            let corner = lines.iter().position(|line| line.is_corner).unwrap_or(0);
            lines.rotate_left(corner);
        }
        let first_part = channels.len();
        let length = lines.len();
        for (index, line) in lines.iter().enumerate() {
            let is_first = index == 0 || line.is_corner;
            if is_first {
                channels.push(0);
            }
            let is_last = index + 1 == length || lines[index + 1].is_corner;
            borders.push(Border {
                line: *line,
                part: channels.len() - 1,
                // The ends of a contour without corners are no ends.
                is_first: is_first && corners > 0,
                is_last: is_last && corners > 0,
            });
        }
        let parts = &mut channels[first_part..];
        let count = parts.len();
        for (index, part) in parts.iter_mut().enumerate() {
            *part = match (corners, index) {
                (0, _) => 0b111,
                (1, 1) => 0b111,
                (1, 0) => 0b011,
                (1, _) => 0b110,
                // The last one also meets the first.
                _ if index + 1 == count && count % 2 == 1 => 0b110,
                _ if index % 2 == 0 => 0b011,
                _ => 0b101,
            };
        }
    }
    (borders, channels)
}

/// Lines next to each other with their box, to leave out most of them quickly.
struct Group {
    range: std::ops::Range<usize>,
    low: Vec2,
    high: Vec2,
}

impl Group {
    fn of(borders: &[Border]) -> Vec<Self> {
        let mut groups: Vec<Self> = Vec::new();
        for (index, border) in borders.iter().enumerate() {
            let (a, b) = (border.line.from, border.line.to);
            let low = Vec2::new(a.x.min(b.x), a.y.min(b.y));
            let high = Vec2::new(a.x.max(b.x), a.y.max(b.y));
            match groups.last_mut() {
                Some(group)
                    if group.range.len() < 8 && borders[group.range.start].part == border.part =>
                {
                    group.range.end = index + 1;
                    group.low = Vec2::new(group.low.x.min(low.x), group.low.y.min(low.y));
                    group.high = Vec2::new(group.high.x.max(high.x), group.high.y.max(high.y));
                }
                _ => groups.push(Self {
                    range: index..index + 1,
                    low,
                    high,
                }),
            }
        }
        groups
    }

    /// Square of a distance that none of the lines comes below.
    fn distance(&self, point: Vec2) -> f64 {
        let outside = |low: f64, value: f64, high: f64| (low - value).max(value - high).max(0.0);
        let x = outside(self.low.x, point.x, self.high.x);
        let y = outside(self.low.y, point.y, self.high.y);
        x * x + y * y
    }
}

#[derive(Clone, Copy)]
struct Nearest {
    /// Square of the distance.
    distance: f64,
    /// How much the line faces the point, to choose between two that meet there.
    facing: f64,
    border: usize,
}

const FAR: Nearest = Nearest {
    distance: f64::INFINITY,
    facing: -1.0,
    border: 0,
};

fn nearest_on(line: &Line, point: Vec2, border: usize) -> Nearest {
    let (along, from) = (line.to.sub(line.from), point.sub(line.from));
    let t = (from.dot(along) / along.dot(along)).clamp(0.0, 1.0);
    let away = Vec2::new(from.x - along.x * t, from.y - along.y * t);
    let distance = away.dot(away);
    let facing = if distance > 0.0 {
        (along.cross(away) / (along.length() * distance.sqrt())).abs()
    } else {
        1.0
    };
    Nearest {
        distance,
        facing,
        border,
    }
}

impl Nearest {
    fn is_closer_than(&self, other: &Self) -> bool {
        // Two lines that meet are equally far from what is beyond their corner.
        let tolerance = 1e-9 * (1.0 + self.distance);
        self.distance < other.distance - tolerance
            || (self.distance < other.distance + tolerance && self.facing > other.facing)
    }

    /// Signed distance, positive inside. Beyond the end of a part, it is the one to the extended line.
    fn signed(&self, borders: &[Border], point: Vec2) -> f64 {
        let Some(border) = borders.get(self.border) else {
            return f64::NEG_INFINITY;
        };
        let along = border.line.to.sub(border.line.from);
        let from = point.sub(border.line.from);
        let side = -along.cross(from) / along.length();
        let t = from.dot(along) / along.dot(along);
        if (t < 0.0 && border.is_first) || (t > 1.0 && border.is_last) {
            return side;
        }
        self.distance.sqrt().copysign(side)
    }
}

/// Draws the distance field as opaque RGBA pixels in rows, which is what the shader of PixiJS reads. `None` if there
/// is nothing to draw, or too much.
fn draw(shape: &Shape, width: usize, height: usize, field: DistanceField) -> Option<Vec<u8>> {
    let lines: Vec<Line> = shape.contours.iter().flatten().copied().collect();
    let is_near = |line: &Line| {
        let distance = line.to.x.abs().max(line.to.y.abs());
        distance <= MAX_DISTANCE && line.to.length().is_finite()
    };
    if lines.is_empty() || lines.len() > MAX_LINES || !lines.iter().all(is_near) {
        return None;
    }
    if width.saturating_mul(height) > MAX_PIXELS {
        return None;
    }
    let (borders, channels) = divide(merge(&shape.contours)?);
    let groups = Group::of(&borders);
    let range = f64::from(field.range).max(1e-3);
    let to_value = |distance: f64| (0.5 + distance / range).clamp(0.0, 1.0) as f32;

    let mut plain = vec![0.0_f32; width * height];
    let mut separate = vec![
        [0.0_f32; 3];
        if field.kind == DistanceFieldKind::Msdf {
            width * height
        } else {
            0
        }
    ];
    let mut crossings: Vec<(f64, i32)> = Vec::new();
    for y in 0..height {
        let row = y as f64 + 0.5;
        crossings.clear();
        for Line { from, to, .. } in &lines {
            if (from.y <= row) != (to.y <= row) {
                let x = from.x + (row - from.y) / (to.y - from.y) * (to.x - from.x);
                crossings.push((x, if to.y > from.y { 1 } else { -1 }));
            }
        }
        crossings.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
        let (mut passed, mut winding) = (0, 0);
        // The nearest lines of the last pixel are a good guess for the next one.
        let mut last = [0; 3];
        for x in 0..width {
            let point = Vec2::new(x as f64 + 0.5, row);
            while let Some((_, turn)) = crossings
                .get(passed)
                .filter(|crossing| crossing.0 < point.x)
            {
                winding += turn;
                passed += 1;
            }
            let mut nearest = last.map(|guess| match borders.get(guess) {
                Some(border) => nearest_on(&border.line, point, guess),
                None => FAR,
            });
            if field.kind == DistanceFieldKind::Msdf {
                for (channel, nearest) in nearest.iter_mut().enumerate() {
                    let part = borders.get(nearest.border).map(|border| border.part);
                    if part.is_none_or(|part| channels[part] & (1 << channel) == 0) {
                        *nearest = FAR;
                    }
                }
            }
            for group in &groups {
                let Some(part) = borders.get(group.range.start).map(|border| border.part) else {
                    continue;
                };
                let channels = if field.kind == DistanceFieldKind::Msdf {
                    channels[part]
                } else {
                    0b001
                };
                let farthest = (0..3)
                    .filter(|channel| channels & (1 << channel) != 0)
                    .map(|channel| nearest[channel].distance)
                    .fold(0.0, f64::max);
                if group.distance(point) > farthest {
                    continue;
                }
                for index in group.range.clone() {
                    let found = nearest_on(&borders[index].line, point, index);
                    for (channel, nearest) in nearest.iter_mut().enumerate() {
                        if channels & (1 << channel) != 0 && found.is_closer_than(nearest) {
                            *nearest = found;
                        }
                    }
                }
            }
            last = nearest.map(|nearest| nearest.border);

            let at = y * width + x;
            let closest = if field.kind == DistanceFieldKind::Msdf {
                nearest
                    .iter()
                    .map(|nearest| nearest.distance)
                    .fold(f64::INFINITY, f64::min)
            } else {
                nearest[0].distance
            };
            let sign = if winding == 0 { -1.0 } else { 1.0 };
            plain[at] = to_value(closest.sqrt() * sign);
            if let Some(pixel) = separate.get_mut(at) {
                *pixel = nearest.map(|nearest| to_value(nearest.signed(&borders, point)));
            }
        }
    }

    let byte = |value: f32| (value * 255.0).round() as u8;
    if field.kind == DistanceFieldKind::Sdf {
        return Some(
            plain
                .iter()
                .flat_map(|value| [byte(*value), byte(*value), byte(*value), 255])
                .collect(),
        );
    }
    correct(&mut separate, &plain, width, height, range as f32);
    Some(
        separate
            .iter()
            .flat_map(|[r, g, b]| [byte(*r), byte(*g), byte(*b), 255])
            .collect(),
    )
}

fn median([a, b, c]: [f32; 3]) -> f32 {
    a.min(b).max(a.max(b).min(c))
}

/// Uses the plain distance wherever the channels would show something else than it, apart from sharper corners.
fn correct(separate: &mut [[f32; 3]], plain: &[f32], width: usize, height: usize, range: f32) {
    // The plain distance rounds corners by less than this, in pixels.
    const ALLOWED: f32 = 0.75;
    const STEPS: usize = 4;
    let wrong = |value: [f32; 3], expected: f32| {
        let distance = (expected - 0.5) * range;
        // Near the range there is nothing to compare with.
        let limit = ALLOWED.min(range * 0.4);
        distance.abs() > limit && (median(value) > 0.5) != (expected > 0.5)
    };
    let mut is_wrong = vec![false; separate.len()];
    for y in 0..height {
        for x in 0..width {
            let at = y * width + x;
            if wrong(separate[at], plain[at]) {
                is_wrong[at] = true;
            }
            if x + 1 == width || y + 1 == height {
                continue;
            }
            let corners = [at, at + 1, at + width, at + width + 1];
            // Where all channels are on the same side everywhere, mixing them cannot change it.
            let mixed = (0..3).any(|channel| {
                let above = corners
                    .iter()
                    .filter(|at| separate[**at][channel] > 0.5)
                    .count();
                above != 0 && above != 4
            });
            if !mixed {
                continue;
            }
            let differs = (0..(STEPS + 1) * (STEPS + 1)).any(|step| {
                let (u, v) = ((step % (STEPS + 1)) as f32, (step / (STEPS + 1)) as f32);
                let (u, v) = (u / STEPS as f32, v / STEPS as f32);
                let weights = [(1.0 - u) * (1.0 - v), u * (1.0 - v), (1.0 - u) * v, u * v];
                let mix = |value: &dyn Fn(usize) -> f32| -> f32 {
                    corners
                        .iter()
                        .zip(weights)
                        .map(|(at, weight)| value(*at) * weight)
                        .sum()
                };
                let value = [0, 1, 2].map(|channel| mix(&|at| separate[at][channel]));
                wrong(value, mix(&|at| plain[at]))
            });
            if differs {
                for at in corners {
                    is_wrong[at] = true;
                }
            }
        }
    }
    for ((pixel, plain), is_wrong) in separate.iter_mut().zip(plain).zip(is_wrong) {
        if is_wrong {
            *pixel = [*plain; 3];
        }
    }
}

#[cfg(test)]
mod tests;

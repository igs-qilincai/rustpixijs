// Ported from PixiJS v8.24.0 src/scene/graphics-smooth/shared (SmoothSegmentPacker.ts,
// builders/buildSmoothContextData.ts, builders/buildSmoothFill.ts, builders/buildSmoothLine.ts and
// builders/SmoothCircleBuilder.ts, MIT, see THIRD_PARTY_NOTICES.md).

//! Geometry whose edges are smoothed by a shader. Lines have several vertices at every point, and the shader moves them
//! apart by the width of the line.

use std::cell::RefCell;

use super::shapes::{outline, ring};
use super::texture_matrix::texture_matrix;
use super::{Fill, GraphicsGeometry, SCRATCH, Scratch, Source, transform};
use crate::graphics::affine::{Affine, Vertex};
use crate::graphics::context::{GraphicsInstruction, TextureInstruction};
use crate::graphics::path::{PathShape, Primitive, ShapePath, orientation};
use crate::interface::{LineCap, LineJoin, StrokeStyle, TextureLibrary, Topology};
use crate::math::{max, min};
use crate::shapes::Rectangle;

/// Points that are closer to each other are the same.
const EPSILON: f64 = 1e-4;
const LONGEST_BISECTOR: f64 = 3.0;

/// What the shader makes of a vertex.
mod joint {
    pub const NONE: u32 = 0;
    pub const BEVEL: u32 = 4;
    pub const MITER: u32 = 8;
    pub const ROUND: u32 = 12;
    pub const BUTT_END: u32 = 16;
    pub const SQUARE_END: u32 = 18;
    pub const ROUND_END: u32 = 20;
    /// A triangle that grows by up to one pixel, with a sharp edge for each bit that is not set.
    pub const FILL: u32 = 24;
    // The start of a line, together with one of the above
    pub const BUTT_START: u32 = 1 << 5;
    pub const SQUARE_START: u32 = 2 << 5;
    pub const ROUND_START: u32 = 3 << 5;

    pub const fn vertex_count(joint: u32) -> u32 {
        if joint & !31 == ROUND_START {
            return 4;
        }
        match joint & 31 {
            4..=9 | 12..=15 | 20 | 21 => 9,
            10 | 11 | 16..=19 => 4,
            _ => 0,
        }
    }
}

#[derive(Default)]
pub(super) struct SmoothScratch {
    outline: Vec<Vertex>,
    joints: Vec<(Vertex, u32)>,
    /// The points before and after each one on its contour
    neighbors: Vec<[u32; 2]>,
    /// The third corner of the triangle at the edge that starts at each point
    owners: Vec<Option<u32>>,
    normals: Vec<Vertex>,
    bisectors: Vec<Vertex>,
}

thread_local! {
    static SMOOTH_SCRATCH: RefCell<SmoothScratch> = RefCell::default();
}

/// Everything that the vertices of a shape have in common.
struct Attributes {
    width: f32,
    /// Whether the line scales, plus the alignment.
    style: f32,
    /// The rows of the matrix to texture coordinates.
    uvs: Option<[f32; 6]>,
}

impl Attributes {
    fn new(width: f32, alignment: f64, scales: bool, matrix: Option<Affine>) -> Self {
        let scale = if scales { 1.0 } else { 0.0 };
        Self {
            width,
            style: (scale + max(0.0, min(alignment, 0.999))) as f32,
            uvs: matrix.map(|Affine { a, b, c, d, tx, ty }| {
                [a, c, tx, b, d, ty].map(|value| value as f32)
            }),
        }
    }
}

struct SmoothVertex {
    previous: Vertex,
    position: Vertex,
    end: Vertex,
    /// The point after the end, or for fills the direction in which the edge moves.
    next: Vertex,
    travel: f64,
    joint: u32,
}

impl GraphicsGeometry {
    pub fn rebuild_smooth(
        &mut self,
        instructions: &[GraphicsInstruction],
        library: &mut TextureLibrary,
    ) {
        self.clear();
        let mut scratch = SCRATCH.take();
        let mut smooth = SMOOTH_SCRATCH.take();
        scratch.start_drawing();
        for instruction in instructions {
            match instruction {
                GraphicsInstruction::Texture(quad) => {
                    self.add_smooth_texture(quad, library, &mut scratch, &mut smooth);
                }
                GraphicsInstruction::Fill { path, style, hole } => {
                    let fill = self.prepare_fill(style, None, library);
                    let shapes = path.shapes();
                    let last = shapes.shapes().len().wrapping_sub(1);
                    for (index, shape) in shapes.shapes().iter().enumerate() {
                        let hole = hole.as_deref().filter(|_| index == last);
                        let hole = hole.map(|hole| hole.shapes());
                        self.add_smooth_fill(
                            (shapes, shape),
                            hole,
                            &fill,
                            &mut scratch,
                            &mut smooth,
                        );
                    }
                }
                GraphicsInstruction::Stroke { path, style, hole } => {
                    let fill = self.prepare_fill(&style.fill, Some(style), library);
                    for path in hole.as_deref().into_iter().chain([&**path]) {
                        let shapes = path.shapes();
                        for shape in shapes.shapes() {
                            self.add_smooth_stroke(
                                (shapes, shape),
                                style,
                                &fill,
                                &mut scratch,
                                &mut smooth,
                            );
                        }
                    }
                }
            }
        }
        if scratch.is_small() {
            SCRATCH.set(scratch);
            SMOOTH_SCRATCH.set(smooth);
        }
        self.finish();
    }

    fn add_smooth_fill(
        &mut self,
        (path, shape): (&ShapePath, &PathShape),
        holes: Option<&ShapePath>,
        fill: &Fill,
        scratch: &mut Scratch,
        smooth: &mut SmoothScratch,
    ) {
        if self.is_full() {
            return;
        }
        let center = match outline_and_center(path, shape, &mut scratch.points) {
            Some(center) => center.filter(|_| holes.is_none()),
            None => return,
        };
        let attributes = smooth_attributes(fill, path, shape, |matrix| {
            Attributes::new(0.0, 0.5, false, matrix)
        });
        self.start_batch(fill.source.clone(), Topology::TriangleList);
        if let Some(center) = center {
            self.add_smooth_fan(center, &mut scratch.points, &attributes);
        } else {
            scratch.holes.clear();
            remove_duplicates(&mut scratch.points, 0);
            for hole in holes.iter().flat_map(|path| path.shapes()) {
                let start = scratch.points.len();
                let path = holes.unwrap_or(path);
                if outline(path, &hole.shape, &mut scratch.points) {
                    transform(&mut scratch.points[start..], hole.transform.as_ref());
                    remove_duplicates(&mut scratch.points, start);
                    if scratch.points.len() - start < 3 {
                        scratch.points.truncate(start);
                    } else {
                        scratch.holes.push(start as u32);
                    }
                }
            }
            self.add_smooth_polygon(scratch, smooth, &attributes);
        }
        self.end_smooth_batch(fill.color);
    }

    fn add_smooth_stroke(
        &mut self,
        (path, shape): (&ShapePath, &PathShape),
        style: &StrokeStyle,
        fill: &Fill,
        scratch: &mut Scratch,
        smooth: &mut SmoothScratch,
    ) {
        if self.is_full() {
            return;
        }
        let Some(center) = outline_and_center(path, shape, &mut scratch.points) else {
            return;
        };
        smooth.joints.clear();
        if center.is_some() {
            add_curved_joints(&scratch.points, &mut smooth.joints);
        } else {
            let closed = match shape.shape {
                Primitive::Polygon { closed, .. } => closed,
                _ => true,
            };
            if !simplify(&scratch.points, closed, &mut smooth.outline) {
                return;
            }
            add_joints(&smooth.outline, closed, style, &mut smooth.joints);
        }
        let mut alignment = f64::from(style.alignment);
        if alignment != 0.5 {
            alignment = ((alignment - 0.5) * orientation(&scratch.points)) + 0.5;
        }
        let attributes = smooth_attributes(fill, path, shape, |matrix| {
            Attributes::new(style.width, alignment, !style.pixel_line, matrix)
        });
        self.start_batch(fill.source.clone(), Topology::TriangleList);
        self.add_smooth_line(&smooth.joints, &attributes);
        self.end_smooth_batch(fill.color);
    }

    fn add_smooth_texture(
        &mut self,
        quad: &TextureInstruction,
        library: &TextureLibrary,
        scratch: &mut Scratch,
        smooth: &mut SmoothScratch,
    ) {
        let Rectangle {
            x,
            y,
            width,
            height,
        } = quad.rect(library);
        let layout = self.layout(&quad.texture, library);
        let [x, y, width, height] = [x, y, width, height].map(f64::from);
        let (right, bottom) = (x + width, y + height);
        scratch.points.clear();
        scratch
            .points
            .extend([[x, y], [right, y], [right, bottom], [x, bottom]]);
        transform(&mut scratch.points, Some(&quad.transform));
        remove_duplicates(&mut scratch.points, 0);
        scratch.holes.clear();

        let uvs = layout.map_or([[0.0; 2]; 4], |layout| layout.uvs);
        let [start, along_x, _, along_y] = uvs.map(|uv| uv.map(f64::from));
        let to_uvs = Affine::new(
            along_x[0] - start[0],
            along_x[1] - start[1],
            along_y[0] - start[0],
            along_y[1] - start[1],
            start[0],
            start[1],
        );
        let matrix = Affine::from(&quad.transform)
            .inverse()
            .then(&Affine::translation(-x, -y))
            .then(&Affine::scaling(1.0 / width, 1.0 / height))
            .then(&to_uvs);
        let attributes = Attributes::new(0.0, 0.5, false, Some(matrix));
        let [red, green, blue] = quad.tint;
        self.start_batch(
            Source::Texture(quad.texture.source()),
            Topology::TriangleList,
        );
        self.add_smooth_polygon(scratch, smooth, &attributes);
        self.end_smooth_batch([red, green, blue, quad.alpha]);
    }

    /// Ends the batch, or removes it if nothing was added.
    fn end_smooth_batch(&mut self, color: [f32; 4]) {
        if self.uvs.len() == self.triangles.positions.len() {
            self.batches.pop();
            if self.runs.last().is_some_and(|run| run.vertices.is_empty()) {
                self.runs.pop();
                // The next shape can go on with the run before.
                let start = self.runs.last().map_or(0, |run| run.vertices.start);
                self.triangles.run_start = start as usize;
            }
            return;
        }
        self.uvs.resize(self.triangles.positions.len(), [0.0; 2]);
        self.end_batch(color);
    }

    fn push_smooth(&mut self, vertex: &SmoothVertex, attributes: &Attributes) {
        let SmoothVertex {
            previous,
            position,
            end,
            next,
            travel,
            joint,
        } = vertex;
        self.triangles
            .positions
            .push(position.map(|value| value as f32));
        let points = [previous, end, next];
        self.extras
            .extend(points.into_iter().flatten().map(|value| *value as f32));
        self.extras.extend([
            *travel as f32,
            *joint as f32,
            attributes.width,
            attributes.style,
        ]);
        self.extras.extend(attributes.uvs.iter().flatten());
    }

    /// Adds a triangle whose corners move by up to one pixel. `corners` selects them for each vertex.
    fn add_smooth_triangle(
        &mut self,
        triangle: [Vertex; 3],
        directions: [Vertex; 3],
        joint: u32,
        corners: [u32; 3],
        attributes: &Attributes,
    ) {
        let first = self.triangles.next_index();
        let [previous, position, end] = triangle;
        for (next, corner) in directions.into_iter().zip(corners) {
            let vertex = SmoothVertex {
                previous,
                position,
                end,
                next,
                travel: 0.0,
                joint: (16 * joint) + corner,
            };
            self.push_smooth(&vertex, attributes);
        }
        self.triangles.indices.extend([first, first + 1, first + 2]);
    }

    /// Fills a convex outline.
    fn add_smooth_fan(&mut self, center: Vertex, points: &mut [Vertex], attributes: &Attributes) {
        if orientation(points) > 0.0 {
            points.reverse();
        }
        let count = points.len();
        let at = |index: usize| points[index % count];
        // The direction of a corner reaches both edges when they move by one.
        let direction = |index: usize| {
            let normal = |from: Vertex, to: Vertex| {
                let [x, y] = [to[1] - from[1], from[0] - to[0]];
                let length = ((x * x) + (y * y)).sqrt();
                [x / length, y / length]
            };
            let [x1, y1] = normal(at(index + count - 1), at(index));
            let [x2, y2] = normal(at(index), at(index + 1));
            let [x, y] = [x1 + x2, y1 + y2];
            let scale = (x2 * x) + (y2 * y);
            [x / scale, y / scale]
        };
        let mut last = direction(count.saturating_sub(1));
        for index in 0..count {
            let next = direction(index);
            let triangle = [center, at(index + count - 1), at(index)];
            let directions = [[0.0; 2], last, next];
            self.add_smooth_triangle(triangle, directions, joint::FILL + 2, [0, 1, 2], attributes);
            last = next;
        }
    }

    /// Fills the contours in `scratch`, which start at its `holes` except for the first.
    fn add_smooth_polygon(
        &mut self,
        scratch: &mut Scratch,
        smooth: &mut SmoothScratch,
        attributes: &Attributes,
    ) {
        let outer = scratch
            .holes
            .first()
            .map_or(scratch.points.len(), |hole| *hole as usize);
        if outer < 3 {
            return;
        }
        if scratch.holes.is_empty() && is_convex(&scratch.points) {
            let count = scratch.points.len() as f64;
            let sum = scratch.points.iter().fold([0.0; 2], |sum, point| {
                [sum[0] + point[0], sum[1] + point[1]]
            });
            let center = sum.map(|value| value / count);
            self.add_smooth_fan(center, &mut scratch.points, attributes);
            return;
        }

        smooth.neighbors.clear();
        for index in 0..=scratch.holes.len() {
            let boundary = |index: usize| scratch.holes.get(index).map(|hole| *hole as usize);
            let start = index.checked_sub(1).and_then(boundary).unwrap_or(0);
            let end = boundary(index).unwrap_or(scratch.points.len());
            let contour = &mut scratch.points[start..end];
            let is_hole = index > 0;
            if (orientation(contour) > 0.0) != is_hole {
                contour.reverse();
            }
            let (first, last) = (start as u32, end as u32 - 1);
            smooth.neighbors.extend((first..=last).map(|point| {
                let previous = if point == first { last } else { point - 1 };
                let next = if point == last { first } else { point + 1 };
                [previous, next]
            }));
        }
        if !scratch.divide() {
            return;
        }
        let points = &scratch.points[..];
        let (triangles, _) = scratch.indices.as_chunks::<3>();
        smooth.find_directions(points, triangles);
        let SmoothScratch {
            neighbors,
            owners,
            normals,
            bisectors,
            ..
        } = smooth;

        // The triangles end one pixel inside of the shape. From there, a strip along each edge leads to one pixel
        // outside. Strips meet at the bisectors of the corners, so nothing is drawn twice.
        let inside = |index: u32| bisectors[index as usize].map(|value| -value);
        for triangle in triangles {
            if self.is_full() {
                return;
            }
            let corners = triangle.map(|index| points[index as usize]);
            let directions = triangle.map(inside);
            self.add_smooth_triangle(corners, directions, joint::FILL, [0, 1, 2], attributes);
        }
        for (start, [_, end]) in neighbors.iter().enumerate() {
            let Some(owner) = owners[start].filter(|_| normals[start] != [0.0; 2]) else {
                continue;
            };
            if self.is_full() {
                return;
            }
            let corners = [owner, start as u32, *end].map(|index| points[index as usize]);
            let (inner1, inner2) = (inside(start as u32), inside(*end));
            let (outer1, outer2) = (bisectors[start], bisectors[*end as usize]);
            // Bit 8 and up select the corners upstream, and are not part of the vertex.
            let strips = [
                ([inner1, inner2, outer2], [1, 2, 2]),
                ([inner1, outer2, outer1], [1, 2, 1]),
            ];
            for (directions, selected) in strips {
                self.add_smooth_triangle(
                    corners,
                    directions,
                    joint::FILL + 2,
                    selected,
                    attributes,
                );
            }
        }
    }

    fn add_smooth_line(&mut self, joints: &[(Vertex, u32)], attributes: &Attributes) {
        let at = |index: usize| joints.get(index).map_or([0.0; 2], |(point, _)| *point);
        let mut travel = 0.0;
        for (index, (position, joint)) in joints.iter().enumerate() {
            let count = joint::vertex_count(*joint);
            if count == 0 || index == 0 {
                continue;
            }
            // A line can have millions of points.
            if self.is_full() {
                break;
            }
            let end = at(index + 1);
            let [dx, dy] = [end[0] - position[0], end[1] - position[1]];
            let length = ((dx * dx) + (dy * dy)).sqrt();
            let kind = joint & 31;
            if joint::vertex_count(kind) == 0 {
                travel -= length;
            }
            let next = if kind & !2 == joint::BUTT_END {
                *position
            } else {
                at(index + 2)
            };
            let first = self.triangles.next_index();
            for corner in 0..count {
                let vertex = SmoothVertex {
                    previous: at(index - 1),
                    position: *position,
                    end,
                    next,
                    travel,
                    joint: (16 * joint) + corner,
                };
                self.push_smooth(&vertex, attributes);
            }
            travel += length;
            let quad = [0, 1, 2, 0, 2, 3].map(|index| first + index);
            self.triangles.indices.extend(quad);
            for corner in 5..count.saturating_sub(1) {
                let fan = [4, corner, corner + 1].map(|index| first + index);
                self.triangles.indices.extend(fan);
            }
        }
    }
}

impl SmoothScratch {
    fn find_directions(&mut self, points: &[Vertex], triangles: &[[u32; 3]]) {
        self.owners.clear();
        self.owners.resize(points.len(), None);
        for [a, b, c] in triangles {
            for [a, b, c] in [[*a, *b, *c], [*b, *c, *a], [*c, *a, *b]] {
                if self.neighbors[a as usize][1] == b {
                    self.owners[a as usize] = Some(c);
                } else if self.neighbors[b as usize][1] == a {
                    self.owners[b as usize] = Some(c);
                }
            }
        }

        // Unit vectors that point away from the triangle at the edge
        self.normals.clear();
        for (index, start) in points.iter().enumerate() {
            let end = points[self.neighbors[index][1] as usize];
            let [dx, dy] = [end[0] - start[0], end[1] - start[1]];
            let length = ((dx * dx) + (dy * dy)).sqrt();
            let normal = match self.owners[index] {
                Some(owner) if length > EPSILON => {
                    let owner = points[owner as usize];
                    let [x, y] = [dy / length, -dx / length];
                    let side = (x * (owner[0] - start[0])) + (y * (owner[1] - start[1]));
                    if side > 0.0 { [-x, -y] } else { [x, y] }
                }
                _ => [0.0; 2],
            };
            self.normals.push(normal);
        }

        // Moving a corner along its bisector moves both edges by one.
        self.bisectors.clear();
        for (index, [previous, _]) in self.neighbors.iter().enumerate() {
            let mut before = self.normals[*previous as usize];
            let mut after = self.normals[index];
            if before == [0.0; 2] {
                before = after;
            } else if after == [0.0; 2] {
                after = before;
            }
            let [mut x, mut y] = [before[0] + after[0], before[1] + after[1]];
            let scale = (x * before[0]) + (y * before[1]);
            if scale < EPSILON {
                // The edges go back on themselves.
                [x, y] = before;
            } else {
                x /= scale;
                y /= scale;
            }
            let length = ((x * x) + (y * y)).sqrt();
            if length > LONGEST_BISECTOR {
                x *= LONGEST_BISECTOR / length;
                y *= LONGEST_BISECTOR / length;
            }
            self.bisectors.push([x, y]);
        }
    }
}

fn smooth_attributes(
    fill: &Fill,
    path: &ShapePath,
    shape: &PathShape,
    attributes: impl FnOnce(Option<Affine>) -> Attributes,
) -> Attributes {
    attributes(fill.texture.as_ref().map(|texture| {
        let bounds = path.shape_bounds(&shape.shape);
        texture_matrix(texture, &bounds, shape.transform.as_ref())
    }))
}

/// Finds the transformed outline, and the center if the shape is curved. Returns `None` if there is nothing to draw.
fn outline_and_center(
    path: &ShapePath,
    shape: &PathShape,
    points: &mut Vec<Vertex>,
) -> Option<Option<Vertex>> {
    points.clear();
    let curve = match &shape.shape {
        Primitive::Circle(circle) => {
            let radius = f64::from(circle.radius);
            Some(([circle.x, circle.y], [radius; 2], [0.0; 2]))
        }
        Primitive::Ellipse(ellipse) => {
            let radii = [ellipse.half_width, ellipse.half_height].map(f64::from);
            Some(([ellipse.x, ellipse.y], radii, [0.0; 2]))
        }
        Primitive::RoundedRectangle(rect) => {
            let half = [rect.width, rect.height].map(|size| f64::from(size) / 2.0);
            let radius = max(0.0, min(f64::from(rect.radius), min(half[0], half[1])));
            let gap = half.map(|half| half - radius);
            let center = [f64::from(rect.x) + half[0], f64::from(rect.y) + half[1]];
            let mut center = [center];
            if gap[0] < 0.0 || gap[1] < 0.0 || !ring(center[0], gap, [radius; 2], points) {
                return None;
            }
            transform(points, shape.transform.as_ref());
            transform(&mut center, shape.transform.as_ref());
            return Some(Some(center[0]));
        }
        _ => None,
    };
    let mut center = None;
    if let Some((position, radii, gap)) = curve {
        let mut position = [position.map(f64::from)];
        let is_drawn = radii[0] >= 0.0 && radii[1] >= 0.0;
        if !is_drawn || !ring(position[0], gap, radii, points) {
            return None;
        }
        transform(&mut position, shape.transform.as_ref());
        center = Some(position[0]);
    } else if !outline(path, &shape.shape, points) {
        return None;
    }
    transform(points, shape.transform.as_ref());
    Some(center)
}

/// Removes points that follow a point at the same place, from `start` on.
fn remove_duplicates(points: &mut Vec<Vertex>, start: usize) {
    let mut count = start;
    for index in start..points.len() {
        let point = points[index];
        if count == start || !is_near(point, points[count - 1]) {
            points[count] = point;
            count += 1;
        }
    }
    while count > start + 1 && is_near(points[start], points[count - 1]) {
        count -= 1;
    }
    points.truncate(count);
}

fn is_near(a: Vertex, b: Vertex) -> bool {
    (a[0] - b[0]).abs() < EPSILON && (a[1] - b[1]).abs() < EPSILON
}

fn is_convex(points: &[Vertex]) -> bool {
    let mut sign = 0.0;
    let count = points.len();
    for (index, a) in points.iter().enumerate() {
        let b = points[(index + 1) % count];
        let c = points[(index + 2) % count];
        let cross = ((b[0] - a[0]) * (c[1] - b[1])) - ((b[1] - a[1]) * (c[0] - b[0]));
        if cross.abs() < EPSILON {
            continue;
        }
        if sign == 0.0 {
            sign = cross.signum();
        } else if sign != cross.signum() {
            return false;
        }
    }
    true
}

/// Leaves out points that would break the joints. Returns `false` if there is nothing left to draw.
fn simplify(points: &[Vertex], closed: bool, out: &mut Vec<Vertex>) -> bool {
    const EPSILON2: f64 = EPSILON * EPSILON;

    out.clear();
    let mut pairs = points.windows(2);
    let distinct = std::iter::from_fn(|| {
        pairs.find_map(|pair| match pair {
            [previous, point] if !is_near(*previous, *point) => Some(*point),
            _ => None,
        })
    });
    let mut distinct = points.first().copied().into_iter().chain(distinct);
    let (Some(first), Some(second)) = (distinct.next(), distinct.next()) else {
        return false;
    };
    out.push(first);
    let (mut previous, mut point) = (first, second);
    for next in distinct {
        let [dx1, dy1] = [previous[0] - point[0], previous[1] - point[1]];
        let [dx2, dy2] = [next[0] - point[0], next[1] - point[1]];
        let is_straight = ((dx2 * dy1) - (dy2 * dx1)).abs() < EPSILON2;
        if !(is_straight && (dx1 * dx2) + (dy1 * dy2) < -EPSILON2) {
            out.push(point);
        }
        previous = point;
        point = next;
    }
    out.push(point);
    if closed && is_near(first, point) {
        out.pop();
    }
    true
}

fn add_joints(
    points: &[Vertex],
    closed: bool,
    style: &StrokeStyle,
    joints: &mut Vec<(Vertex, u32)>,
) {
    let &[first, second, ..] = points else {
        return;
    };
    let join = match style.join {
        LineJoin::Bevel => joint::BEVEL,
        LineJoin::Round => joint::ROUND,
        LineJoin::Miter => joint::MITER,
    };
    let (mut start, end) = match style.cap {
        LineCap::Butt => (joint::BUTT_START, joint::BUTT_END),
        LineCap::Square => (joint::SQUARE_START, joint::SQUARE_END),
        LineCap::Round => (joint::NONE, joint::ROUND_END),
    };
    let count = points.len();
    if closed {
        start = joint::NONE;
        joints.push((points[count - 1], joint::NONE));
    } else if style.cap == LineCap::Round {
        joints.push((first, joint::NONE));
        joints.push((second, joint::ROUND_START));
    } else {
        joints.push((second, joint::NONE));
    }
    for (index, point) in points.iter().enumerate() {
        let joint = match count - index {
            1 if !closed => joint::NONE,
            2 if !closed => end,
            _ => join,
        };
        joints.push((*point, joint + std::mem::take(&mut start)));
    }
    if closed {
        joints.extend([(first, joint::NONE), (second, joint::NONE)]);
    } else {
        joints.push((points[count - 2], joint::NONE));
    }
}

/// Curves are divided so finely that their joints need no corners.
fn add_curved_joints(points: &[Vertex], joints: &mut Vec<(Vertex, u32)>) {
    let &[first, second, .., last] = points else {
        return;
    };
    let joint = if points.len() == 4 {
        joint::MITER
    } else {
        joint::MITER + 3
    };
    joints.push((last, joint::NONE));
    joints.extend(points.iter().map(|point| (*point, joint)));
    joints.extend([(first, joint::NONE), (second, joint::NONE)]);
}

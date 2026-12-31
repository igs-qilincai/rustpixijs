// Ported from PixiJS v8.24.0 src/scene/graphics/shared/utils/buildContextBatches.ts, triangulateWithHoles.ts and
// buildGeometryFromPath.ts (MIT, see THIRD_PARTY_NOTICES.md).

//! Divides shapes into triangles.

mod effort;
mod holes;
mod line;
mod shapes;
mod smooth;
mod texture_matrix;

use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;

use earcut::Earcut;
use effort::Effort;
use holes::Holes;
use shapes::outline;

use super::affine::{Affine, Vertex};
use super::context::GraphicsInstruction;
use super::gradient;
use super::path::{GraphicsPath, PathShape, Primitive, ShapePath};
use crate::interface::{
    FillStyle, Gradient, Paint, Repetition, StrokeStyle, Texture, TextureId, TextureLayout,
    TextureLibrary, TextureSpace, Topology, WrapMode,
};
use crate::math::{GroupD8, Matrix};
use crate::shapes::Rectangle;
use texture_matrix::{TextureFill, texture_matrix};

/// A drawing with more vertices ends with the shape that reaches this.
const MOST_VERTICES: usize = 1 << 23;

/// Positions with the indices of their triangles or lines.
#[derive(Debug, Default)]
pub(crate) struct Triangles {
    pub positions: Vec<[f32; 2]>,
    /// Relative to the first vertex of the run.
    pub indices: Vec<u32>,
    run_start: usize,
}

impl Triangles {
    /// The index that the next vertex will have.
    fn next_index(&self) -> u32 {
        (self.positions.len() - self.run_start) as u32
    }

    const fn is_full(&self) -> bool {
        self.positions.len() >= MOST_VERTICES
    }
}

/// What a shape is filled with.
#[derive(Clone, Debug, Default)]
pub(crate) enum Source {
    #[default]
    Solid,
    Texture(TextureId),
    /// Its texture belongs to a scene, whereas the triangles can be shared by several of them.
    Gradient(Rc<Gradient>),
}

impl PartialEq for Source {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Solid, Self::Solid) => true,
            (Self::Texture(a), Self::Texture(b)) => a == b,
            (Self::Gradient(a), Self::Gradient(b)) => a.id() == b.id(),
            _ => false,
        }
    }
}

/// The triangles of one shape.
#[derive(Clone, Debug)]
pub(crate) struct Batch {
    pub vertices: Range<u32>,
    pub indices: Range<u32>,
    pub color: [f32; 4],
}

/// Shapes after each other that can be drawn as one element.
#[derive(Clone, Debug)]
pub(crate) struct Run {
    pub vertices: Range<u32>,
    pub indices: Range<u32>,
    pub source: Source,
    pub topology: Topology,
    batches: Range<u32>,
    extras: Range<u32>,
    /// Where the colors start if they are not all the same.
    colors: Option<u32>,
}

/// Everything that a context draws.
#[derive(Debug, Default)]
pub(crate) struct GraphicsGeometry {
    triangles: Triangles,
    uvs: Vec<[f32; 2]>,
    colors: Vec<[f32; 4]>,
    /// For smooth graphics: 10 numbers for each vertex, or 16 if the run has a texture.
    extras: Vec<f32>,
    batches: Vec<Batch>,
    runs: Vec<Run>,
    /// The textures whose layout the texture coordinates depend on.
    textures: Vec<(Texture, Option<TextureLayout>)>,
    /// Changes if the number of elements or their indices do.
    pub structure: u64,
}

fn slice<'a, T>(list: &'a [T], range: &Range<u32>) -> &'a [T] {
    list.get(range.start as usize..range.end as usize)
        .unwrap_or_default()
}

impl GraphicsGeometry {
    pub fn runs(&self) -> &[Run] {
        &self.runs
    }

    pub fn batches(&self) -> &[Batch] {
        &self.batches
    }

    #[cfg(test)]
    pub fn run_batches(&self, run: &Run) -> &[Batch] {
        slice(&self.batches, &run.batches)
    }

    pub fn positions(&self, range: &Range<u32>) -> &[[f32; 2]] {
        slice(&self.triangles.positions, range)
    }

    pub fn uvs(&self, range: &Range<u32>) -> &[[f32; 2]] {
        slice(&self.uvs, range)
    }

    pub fn indices(&self, range: &Range<u32>) -> &[u32] {
        slice(&self.triangles.indices, range)
    }

    /// The color of all vertices, or one for each of them.
    pub fn colors(&self, run: &Run) -> Result<[f32; 4], &[[f32; 4]]> {
        match run.colors {
            Some(start) => {
                let count = run.vertices.end - run.vertices.start;
                Err(slice(&self.colors, &(start..start + count)))
            }
            None => {
                let first = slice(&self.batches, &run.batches).first();
                Ok(first.map_or([1.0; 4], |batch| batch.color))
            }
        }
    }

    pub fn extras(&self, run: &Run) -> &[f32] {
        slice(&self.extras, &run.extras)
    }

    pub fn textures(&self) -> impl Iterator<Item = &Texture> {
        self.textures.iter().map(|(texture, _)| texture)
    }

    /// Whether the textures still have the size and frame that the geometry was built with.
    pub fn is_current(&self, library: &TextureLibrary) -> bool {
        // Without a shortcut: reading the layout is what makes a view run again when it changes.
        self.textures
            .iter()
            .fold(true, |current, (texture, layout)| {
                (library.layout(texture) == *layout) && current
            })
    }

    pub fn has_same_structure(&self, other: &Self) -> bool {
        let is_same = |(a, b): (&Run, &Run)| {
            a.vertices == b.vertices
                && a.indices == b.indices
                && a.extras == b.extras
                && a.topology == b.topology
                && a.colors.is_some() == b.colors.is_some()
        };
        self.runs.len() == other.runs.len()
            && self.runs.iter().zip(&other.runs).all(is_same)
            && self.triangles.indices == other.triangles.indices
    }

    /// Keeps the memory.
    fn clear(&mut self) {
        self.triangles.positions.clear();
        self.triangles.indices.clear();
        self.triangles.run_start = 0;
        self.uvs.clear();
        self.colors.clear();
        self.extras.clear();
        self.batches.clear();
        self.runs.clear();
        self.textures.clear();
    }

    pub fn rebuild(&mut self, instructions: &[GraphicsInstruction], library: &mut TextureLibrary) {
        self.clear();
        let mut scratch = SCRATCH.take();
        scratch.effort.reset();
        for instruction in instructions {
            self.add_instruction(instruction, library, &mut scratch);
        }
        SCRATCH.set(scratch);
        self.finish();
    }

    fn finish(&mut self) {
        if self.triangles.is_full() {
            log::warn!("a drawing has too many vertices to show all of it");
        }
        self.color_runs();
    }

    fn add_instruction(
        &mut self,
        instruction: &GraphicsInstruction,
        library: &mut TextureLibrary,
        scratch: &mut Scratch,
    ) {
        match instruction {
            GraphicsInstruction::Texture(quad) => {
                scratch.points.clear();
                let has_area = shapes::rectangle(&quad.rect(library), &mut scratch.points);
                let layout = self.layout(&quad.texture, library);
                if !has_area {
                    return;
                }
                transform(&mut scratch.points, Some(&quad.transform));
                let [red, green, blue] = quad.tint;
                let color = [red, green, blue, quad.alpha];
                let source = Source::Texture(quad.texture.source());
                self.start_batch(source, Topology::TriangleList);
                quad_triangles(&scratch.points, &mut self.triangles);
                let [a, b, c, d] = layout.map_or([[0.0; 2]; 4], |layout| layout.uvs);
                self.uvs.extend([a, b, d, c]);
                self.end_batch(color);
            }
            GraphicsInstruction::Fill { path, style, hole } => {
                let fill = self.prepare_fill(style, None, library);
                let shapes = path.shapes();
                let last = shapes.shapes().len().wrapping_sub(1);
                for (index, shape) in shapes.shapes().iter().enumerate() {
                    // Cut out of the last shape instead of the holes that it already had
                    let holes = match hole.as_deref().filter(|_| index == last) {
                        Some(hole) => (hole.shapes(), hole.shapes().shapes()),
                        None => (shapes, &shape.holes[..]),
                    };
                    self.add_fill((shapes, shape), holes, &fill, scratch);
                }
            }
            GraphicsInstruction::Stroke { path, style, hole } => {
                let fill = self.prepare_fill(&style.fill, Some(style), library);
                let paths = hole.as_deref().into_iter().chain([&**path]);
                for shapes in paths.map(GraphicsPath::shapes) {
                    for shape in shapes.shapes() {
                        self.add_stroke((shapes, shape), style, &fill, scratch);
                    }
                }
            }
        }
    }

    /// Looks up the size of a texture and remembers it.
    fn layout(&mut self, texture: &Texture, library: &TextureLibrary) -> Option<TextureLayout> {
        let known = self
            .textures
            .iter()
            .find(|(known, _)| known.same_as(texture));
        if let Some((_, layout)) = known {
            return *layout;
        }
        let layout = library.layout(texture);
        self.textures.push((texture.clone(), layout));
        layout
    }

    fn prepare_fill(
        &mut self,
        style: &FillStyle,
        stroke: Option<&StrokeStyle>,
        library: &mut TextureLibrary,
    ) -> Fill {
        let [red, green, blue] = style.color;
        let width = stroke.map_or(0.0, |stroke| f64::from(stroke.width));
        let (source, texture) = match &style.paint {
            Paint::Solid => (Source::Solid, None),
            Paint::Gradient(gradient) => {
                let fill = TextureFill::new(
                    Some(gradient::matrix(gradient)),
                    gradient.options().space,
                    width,
                    gradient::size(gradient),
                );
                (Source::Gradient(Rc::clone(gradient)), Some(fill))
            }
            Paint::Texture {
                texture,
                matrix,
                space,
            } => {
                repeat(library, texture.source(), None);
                let fill = self.texture_fill(texture, matrix.as_ref(), *space, width, library);
                (Source::Texture(texture.source()), Some(fill))
            }
            Paint::Pattern(pattern) => {
                let texture = &pattern.texture;
                repeat(library, texture.source(), Some(pattern.repetition));
                let matrix = Some(&pattern.transform);
                let fill = self.texture_fill(texture, matrix, pattern.space, width, library);
                (Source::Texture(texture.source()), Some(fill))
            }
        };
        Fill {
            source,
            texture,
            color: [red, green, blue, style.alpha],
        }
    }

    fn texture_fill(
        &mut self,
        texture: &Texture,
        matrix: Option<&Matrix>,
        space: TextureSpace,
        width: f64,
        library: &TextureLibrary,
    ) -> TextureFill {
        let layout = self.layout(texture, library);
        let size = library.size(texture.source());
        let is_rotated = texture.frame().rotate != GroupD8::E;
        let matrix = matrix.map(Affine::from);
        TextureFill::from_layout(matrix, space, width, layout, size, is_rotated)
    }

    fn start_batch(&mut self, source: Source, topology: Topology) {
        let vertex = self.triangles.positions.len() as u32;
        let index = self.triangles.indices.len() as u32;
        let batch = self.batches.len() as u32;
        let extra = self.extras.len() as u32;
        let fits = |run: &Run| run.source == source && run.topology == topology;
        if !self.runs.last().is_some_and(fits) {
            self.triangles.run_start = vertex as usize;
            self.runs.push(Run {
                vertices: vertex..vertex,
                indices: index..index,
                source,
                topology,
                batches: batch..batch,
                extras: extra..extra,
                colors: None,
            });
        }
        self.batches.push(Batch {
            vertices: vertex..vertex,
            indices: index..index,
            color: [1.0; 4],
        });
    }

    fn end_batch(&mut self, color: [f32; 4]) {
        let vertex = self.triangles.positions.len() as u32;
        let index = self.triangles.indices.len() as u32;
        if let Some(batch) = self.batches.last_mut() {
            batch.vertices.end = vertex;
            batch.indices.end = index;
            batch.color = color;
        }
        if let Some(run) = self.runs.last_mut() {
            run.vertices.end = vertex;
            run.indices.end = index;
            run.batches.end = self.batches.len() as u32;
            run.extras.end = self.extras.len() as u32;
        }
    }

    fn add_fill(
        &mut self,
        (path, shape): (&ShapePath, &PathShape),
        (hole_path, holes): (&ShapePath, &[PathShape]),
        fill: &Fill,
        scratch: &mut Scratch,
    ) {
        scratch.points.clear();
        if self.triangles.is_full() || !outline(path, &shape.shape, &mut scratch.points) {
            return;
        }
        transform(&mut scratch.points, shape.transform.as_ref());
        self.start_batch(fill.source.clone(), Topology::TriangleList);
        if holes.is_empty() {
            triangulate(&shape.shape, scratch, &mut self.triangles);
        } else {
            scratch.holes.clear();
            for hole in holes {
                let start = scratch.points.len() as u32;
                if outline(hole_path, &hole.shape, &mut scratch.points) {
                    scratch.holes.push(start);
                }
            }
            scratch.earcut(&mut self.triangles);
        }
        self.add_uvs(fill, path, shape);
        self.end_batch(fill.color);
    }

    fn add_stroke(
        &mut self,
        (path, shape): (&ShapePath, &PathShape),
        style: &StrokeStyle,
        fill: &Fill,
        scratch: &mut Scratch,
    ) {
        scratch.points.clear();
        if self.triangles.is_full() || !outline(path, &shape.shape, &mut scratch.points) {
            return;
        }
        transform(&mut scratch.points, shape.transform.as_ref());
        let closed = match shape.shape {
            Primitive::Polygon { closed, .. } => closed,
            _ => true,
        };
        if style.pixel_line {
            self.start_batch(fill.source.clone(), Topology::LineList);
            line::pixel_line(&scratch.points, closed, &mut self.triangles);
        } else {
            self.start_batch(fill.source.clone(), Topology::TriangleList);
            line::stroke(&scratch.points, style, closed, &mut self.triangles);
        }
        self.add_uvs(fill, path, shape);
        self.end_batch(fill.color);
    }

    fn add_uvs(&mut self, fill: &Fill, path: &ShapePath, shape: &PathShape) {
        let first = self.uvs.len();
        let Some(texture) = &fill.texture else {
            self.uvs.resize(self.triangles.positions.len(), [0.0; 2]);
            return;
        };
        let bounds = path.shape_bounds(&shape.shape);
        let matrix = texture_matrix(texture, &bounds, shape.transform.as_ref());
        let added = &self.triangles.positions[first..];
        self.uvs.extend(uvs(added, &matrix));
    }

    fn color_runs(&mut self) {
        for run in &mut self.runs {
            let batches = slice(&self.batches, &run.batches);
            let Some((first, others)) = batches.split_first() else {
                continue;
            };
            if others.iter().all(|batch| batch.color == first.color) {
                continue;
            }
            run.colors = Some(self.colors.len() as u32);
            for batch in batches {
                let count = batch.vertices.len();
                self.colors.resize(self.colors.len() + count, batch.color);
            }
        }
    }
}

/// A fill or stroke style, ready for any number of shapes.
struct Fill {
    source: Source,
    texture: Option<TextureFill>,
    color: [f32; 4],
}

#[derive(Default)]
pub(crate) struct Scratch {
    points: Vec<Vertex>,
    holes: Vec<u32>,
    indices: Vec<u32>,
    earcut: Earcut<f64>,
    effort: Effort,
    merged: Holes,
    /// Indices of points
    ring: Vec<u32>,
}

thread_local! {
    static SCRATCH: RefCell<Scratch> = RefCell::default();
}

impl Scratch {
    /// Adds the triangles of `points`, from which `holes` are cut out.
    fn earcut(&mut self, out: &mut Triangles) {
        let first = out.next_index();
        let is_allowed = self.effort.allows(&self.points, &self.holes);
        let mut has_infinite = false;
        out.positions.extend(self.points.iter().map(|point| {
            has_infinite |= point.iter().any(|value| value.is_infinite());
            point.map(|value| value as f32)
        }));
        if !is_allowed {
            return;
        }
        if has_infinite {
            // Neither can be drawn, but with these, earcut gives up much earlier.
            let infinite = self.points.iter_mut().flatten();
            infinite
                .filter(|value| value.is_infinite())
                .for_each(|value| *value = f64::NAN);
        }
        self.divide();
        out.indices
            .extend(self.indices.iter().map(|index| first + index));
    }

    /// Replaces `indices` by those of the triangles, if `effort` allowed the polygon.
    fn divide(&mut self) {
        if self.merged.are_safe(&self.points, &self.holes) {
            let points = self.points.iter().copied();
            self.earcut.earcut(points, &self.holes, &mut self.indices);
            return;
        }
        self.ring.clear();
        self.ring
            .extend(self.merged.connected(&self.points, &self.holes));
        let points = self.ring.iter().map(|index| self.points[*index as usize]);
        self.earcut.earcut(points, &[], &mut self.indices);
        for index in &mut self.indices {
            *index = self.ring[*index as usize];
        }
    }
}

fn uvs(positions: &[[f32; 2]], matrix: &Affine) -> impl Iterator<Item = [f32; 2]> {
    positions.iter().map(|position| {
        let uv = matrix.apply(position.map(f64::from));
        uv.map(|value| value as f32)
    })
}

fn transform(points: &mut [Vertex], matrix: Option<&Matrix>) {
    if let Some(matrix) = matrix.filter(|matrix| !matrix.is_identity()) {
        let matrix = Affine::from(matrix);
        for point in points {
            *point = matrix.apply(*point);
        }
    }
}

/// Adds the triangles of the outline in `scratch`.
fn triangulate(shape: &Primitive, scratch: &mut Scratch, out: &mut Triangles) {
    match shape {
        Primitive::Rectangle(_) => quad_triangles(&scratch.points, out),
        Primitive::Polygon { .. } => {
            scratch.holes.clear();
            scratch.earcut(out);
        }
        _ => shapes::fan(&scratch.points, out),
    }
}

fn quad_triangles(points: &[Vertex], out: &mut Triangles) {
    let &[a, b, c, d] = points else {
        return;
    };
    let first = out.next_index();
    let narrow = |point: Vertex| point.map(|value| value as f32);
    out.positions.extend([a, b, d, c].map(narrow));
    out.indices
        .extend([0, 1, 2, 1, 3, 2].map(|index| first + index));
}

/// Makes a texture repeat, as fills need it.
///
/// As upstream, it repeats in both directions whenever it does not repeat horizontally, whatever the pattern says.
fn repeat(library: &mut TextureLibrary, texture: TextureId, repetition: Option<Repetition>) {
    let Some(source) = library.get(texture) else {
        return;
    };
    let mut style = source.descriptor().style;
    let old = style.wrap;
    match repetition {
        Some(Repetition::RepeatX) => {
            style.wrap[0] = WrapMode::Repeat;
            style.wrap[1] = WrapMode::ClampToEdge;
        }
        Some(_) => style.wrap = [WrapMode::Repeat; 3],
        None if old[0] == WrapMode::ClampToEdge => style.wrap = [WrapMode::Repeat; 3],
        None => {}
    }
    if style.wrap != old {
        // The texture was found just now.
        _ = library.set_style(texture, style);
    }
}

/// Triangles for a mesh.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PathGeometry {
    pub positions: Vec<[f32; 2]>,
    pub uvs: Vec<[f32; 2]>,
    pub indices: Vec<u32>,
}

/// Divides the inside of a path into triangles for a mesh, ignoring holes.
///
/// `texture_matrix` leads from positions to texture coordinates. Without it, those are 0. As upstream, the transform of
/// a shape, for example one that [`GraphicsPath::transform`] gave it, also changes the texture coordinates of all
/// shapes after it.
pub fn build_geometry_from_path(
    path: &GraphicsPath,
    texture_matrix: Option<&Matrix>,
) -> PathGeometry {
    let mut out = Triangles::default();
    let mut geometry = PathGeometry::default();
    let mut matrix = texture_matrix.map(Affine::from);
    let mut scratch = SCRATCH.take();
    scratch.effort.reset();
    let shapes = path.shapes();
    for shape in shapes.shapes() {
        if out.is_full() {
            log::warn!("a path has too many vertices for a mesh with all of it");
            break;
        }
        // As upstream, the matrix also changes for the shapes that follow.
        if let (Some(matrix), Some(transform)) = (&mut matrix, &shape.transform) {
            *matrix = Affine::from(transform).inverse().then(matrix);
        }
        scratch.points.clear();
        if !outline(shapes, &shape.shape, &mut scratch.points) {
            continue;
        }
        transform(&mut scratch.points, shape.transform.as_ref());
        let first = out.positions.len();
        triangulate(&shape.shape, &mut scratch, &mut out);
        match &matrix {
            Some(matrix) => geometry.uvs.extend(uvs(&out.positions[first..], matrix)),
            None => geometry.uvs.resize(out.positions.len(), [0.0; 2]),
        }
    }
    SCRATCH.set(scratch);
    geometry.positions = out.positions;
    geometry.indices = out.indices;
    geometry
}

/// Bounds of a shape as the texture matrix needs them.
fn padded(bounds: &Rectangle, padding: f64) -> [f64; 4] {
    let [x, y, width, height] = [bounds.x, bounds.y, bounds.width, bounds.height].map(f64::from);
    [
        x - padding,
        y - padding,
        width + (padding * 2.0),
        height + (padding * 2.0),
    ]
}

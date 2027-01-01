// Ported from PixiJS v8.24.0 src/scene/mesh-plane/{MeshPlane,PlaneGeometry}.ts,
// src/scene/mesh-perspective/{PerspectiveMesh,PerspectivePlaneGeometry}.ts and
// src/scene/mesh-simple/{MeshRope,RopeGeometry}.ts (MIT, see THIRD_PARTY_NOTICES.md).

//! Meshes with generated vertex data.

use super::*;
use crate::interface::{BufferError, TextureLibrary, WrapMode};

/// Reasons a generated mesh cannot be built.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum MeshError {
    #[error("a plane needs at least two vertices on each axis")]
    SmallGrid,
    #[error("the requested mesh is too large")]
    TooLarge,
    #[error("the mesh texture is gone")]
    MissingTexture,
    #[error("a vertex or texture coordinate is not finite")]
    NonFinite,
    #[error("the four corners do not define a finite projective mapping")]
    Singular,
    #[error("the generated buffer layout was replaced")]
    ChangedLayout,
    #[error(transparent)]
    Buffer(#[from] BufferError),
}

fn texture_size(texture: &Texture, textures: &TextureLibrary) -> Option<Point> {
    let size = textures.layout(texture)?.orig;
    Some(Point::new(size.width, size.height))
}

fn reserve<T>(len: u32) -> Result<Vec<T>, MeshError> {
    let mut values = Vec::new();
    values
        .try_reserve_exact(len as usize)
        .map_err(|_| MeshError::TooLarge)?;
    Ok(values)
}

fn replace<T: bytemuck::Pod>(buffer: &Buffer, values: &[T]) -> Result<(), MeshError> {
    let bytes = bytemuck::cast_slice(values);
    let (changed, resize) =
        buffer.read(|previous| (previous != bytes, previous.len() != bytes.len()));
    if resize {
        buffer.replace(bytes.to_vec())?;
    } else if changed {
        buffer.write(0, bytes)?;
    }
    Ok(())
}

fn pair(x: f64, y: f64) -> Result<[f32; 2], MeshError> {
    let values = [x as f32, y as f32];
    if !values.into_iter().all(f32::is_finite) {
        return Err(MeshError::NonFinite);
    }
    Ok(values)
}

fn grid_size([columns, rows]: [u32; 2]) -> Result<(u32, u32), MeshError> {
    if columns < 2 || rows < 2 {
        return Err(MeshError::SmallGrid);
    }
    let vertices = columns.checked_mul(rows).ok_or(MeshError::TooLarge)?;
    let indices = ((columns - 1) * (rows - 1))
        .checked_mul(6)
        .ok_or(MeshError::TooLarge)?;
    Ok((vertices, indices))
}

fn grid_points(
    grid: [u32; 2],
    map: impl Fn(f64, f64) -> Result<[f32; 2], MeshError>,
) -> Result<Vec<[f32; 2]>, MeshError> {
    let (vertices, _) = grid_size(grid)?;
    let mut positions = reserve(vertices)?;
    let [columns, rows] = grid;
    for y in 0..rows {
        let v = f64::from(y) / f64::from(rows - 1);
        for x in 0..columns {
            let u = f64::from(x) / f64::from(columns - 1);
            positions.push(map(u, v)?);
        }
    }
    Ok(positions)
}

fn grid_geometry(grid: [u32; 2], positions: &[[f32; 2]]) -> Result<Geometry, MeshError> {
    let (_, count) = grid_size(grid)?;
    let [columns, rows] = grid;
    let uvs = grid_points(grid, pair)?;
    let mut indices = reserve(count)?;
    for y in 0..rows - 1 {
        for x in 0..columns - 1 {
            let a = y * columns + x;
            let b = a + columns;
            indices.extend([a, a + 1, b, a + 1, b + 1, b]);
        }
    }
    Ok(mesh_geometry(positions, &uvs, Some(&indices)))
}

// Generated data is tightly packed. Never write it over a user-supplied interleaved layout.
fn generated_buffers(geometry: &Geometry) -> Result<[&Buffer; 3], MeshError> {
    let generated = |name: &str| {
        triangles::attribute(geometry, name)
            .filter(|attribute| {
                attribute.format == VertexFormat::Float32x2
                    && attribute.offset == 0
                    && attribute_stride(attribute) == 8
                    && attribute.buffer.usage() == BufferUsage::Vertex
            })
            .map(|attribute| &attribute.buffer)
            .ok_or(MeshError::ChangedLayout)
    };
    let positions = generated("aPosition")?;
    let uvs = generated("aUV")?;
    if positions.id() == uvs.id() {
        return Err(MeshError::ChangedLayout);
    }
    let indices = geometry
        .indices
        .as_ref()
        .filter(|buffer| buffer.usage() == BufferUsage::Index)
        .ok_or(MeshError::ChangedLayout)?;
    Ok([positions, uvs, indices])
}

fn replace_positions(mesh: &Mesh, points: &[[f32; 2]]) -> Result<(), MeshError> {
    let [positions, ..] = generated_buffers(&mesh.geometry)?;
    replace(positions, points)
}

fn planar(size: Point, grid: [u32; 2]) -> Result<Vec<[f32; 2]>, MeshError> {
    grid_points(grid, |u, v| {
        pair(u * f64::from(size.x), v * f64::from(size.y))
    })
}

/// A regular grid from the origin to `size`. `grid` counts the vertices along each axis.
pub fn plane_geometry(size: impl Into<Point>, grid: [u32; 2]) -> Result<Geometry, MeshError> {
    grid_geometry(grid, &planar(size.into(), grid)?)
}

const DEFAULT_GRID: [u32; 2] = [10, 10];

/// A textured grid whose size follows the texture's original logical dimensions.
/// Change the position buffer to deform it. On a resize, the grid becomes flat again.
#[derive(Debug)]
pub struct MeshPlane {
    pub mesh: Mesh,
    pub auto_resize: bool,
    grid: [u32; 2],
    size: Point,
}

impl MeshPlane {
    /// Starts with a ten by ten grid.
    pub fn new(texture: impl Into<Texture>, textures: &TextureLibrary) -> Result<Self, MeshError> {
        Self::with_grid(texture, textures, DEFAULT_GRID)
    }

    pub fn with_grid(
        texture: impl Into<Texture>,
        textures: &TextureLibrary,
        grid: [u32; 2],
    ) -> Result<Self, MeshError> {
        let texture = texture.into();
        let size = texture_size(&texture, textures).ok_or(MeshError::MissingTexture)?;
        let mesh = Mesh::new(plane_geometry(size, grid)?, texture);
        Ok(Self {
            mesh,
            grid,
            auto_resize: true,
            size,
        })
    }

    pub const fn size(&self) -> Point {
        self.size
    }

    pub const fn grid(&self) -> [u32; 2] {
        self.grid
    }

    /// Rebuilds the positions. Turn off `auto_resize` to keep a custom size.
    pub fn resize(&mut self, size: impl Into<Point>) -> Result<(), MeshError> {
        let size = size.into();
        let points = planar(size, self.grid)?;
        replace_positions(&self.mesh, &points)?;
        self.size = size;
        Ok(())
    }

    fn before_prepare(&mut self, ctx: &mut PrepareContext<'_>) -> Result<(), MeshError> {
        if self.auto_resize
            && let Some(texture) = &self.mesh.texture
            && let Some(size) = texture_size(texture, ctx.textures())
            && self.size != size
        {
            self.mesh.observed = None;
            self.resize(size)?;
        }
        Ok(())
    }
}

// A homography from the unit square. Normalizing the source first makes this independent of
// texture size. The denominator must keep its sign throughout the grid.
fn projected(corners: [Point; 4], grid: [u32; 2]) -> Result<Vec<[f32; 2]>, MeshError> {
    let [[x0, y0], [x1, y1], [x2, y2], [x3, y3]] =
        corners.map(|p| [f64::from(p.x), f64::from(p.y)]);
    let (ax, ay) = (x1 - x2, y1 - y2);
    let (bx, by) = (x3 - x2, y3 - y2);
    let (dx, dy) = (x0 - x1 + x2 - x3, y0 - y1 + y2 - y3);
    let determinant = ax * by - ay * bx;
    if determinant == 0.0 || !determinant.is_finite() {
        return Err(MeshError::Singular);
    }
    let g = (dx * by - dy * bx) / determinant;
    let h = (ax * dy - ay * dx) / determinant;
    if (1. + g).min(1. + h).min(1. + g + h) <= 0.0 {
        return Err(MeshError::Singular);
    }
    grid_points(grid, |u, v| {
        let w = 1. + g * u + h * v;
        let value =
            |p: f64, q: f64, r: f64| (p + (q * (1. + g) - p) * u + (r * (1. + h) - p) * v) / w;
        pair(value(x0, x1, x3), value(y0, y1, y3))
    })
}

/// A rectangular grid projected onto four corners, ordered clockwise from the top left.
pub fn perspective_geometry(corners: [Point; 4], grid: [u32; 2]) -> Result<Geometry, MeshError> {
    grid_geometry(grid, &projected(corners, grid)?)
}

/// A projected grid. Its corners stay in local space when the texture changes.
#[derive(Debug)]
pub struct PerspectiveMesh {
    pub mesh: Mesh,
    corners: [Point; 4],
    grid: [u32; 2],
}

impl PerspectiveMesh {
    /// Starts at the origin with a 100 by 100 square, ten vertices per axis.
    pub fn new(texture: impl Into<Texture>) -> Self {
        let corners = [
            Point::ZERO,
            Point::new(100., 0.),
            Point::splat(100.),
            Point::new(0., 100.),
        ];
        Self::with_grid(texture, corners, DEFAULT_GRID).expect("a regular square has a projection")
    }

    pub fn with_grid(
        texture: impl Into<Texture>,
        corners: [Point; 4],
        grid: [u32; 2],
    ) -> Result<Self, MeshError> {
        let geometry = perspective_geometry(corners, grid)?;
        Ok(Self {
            mesh: Mesh::new(geometry, texture),
            corners,
            grid,
        })
    }

    pub const fn corners(&self) -> [Point; 4] {
        self.corners
    }

    pub const fn grid(&self) -> [u32; 2] {
        self.grid
    }

    /// Invalid corners leave the previous projection intact.
    pub fn set_corners(&mut self, corners: [Point; 4]) -> Result<(), MeshError> {
        replace_positions(&self.mesh, &projected(corners, self.grid)?)?;
        self.corners = corners;
        Ok(())
    }

    fn before_prepare(&mut self, _: &mut PrepareContext<'_>) -> Result<(), MeshError> {
        Ok(())
    }
}

struct RopeData {
    positions: Vec<[f32; 2]>,
    uvs: Vec<[f32; 2]>,
    indices: Vec<u32>,
}

impl RopeData {
    fn build(points: &[Point], width: f32, texture_scale: f32) -> Result<Self, MeshError> {
        if !width.is_finite() || !texture_scale.is_finite() {
            return Err(MeshError::NonFinite);
        }
        let count = u32::try_from(points.len()).map_err(|_| MeshError::TooLarge)?;
        let index_count = count
            .saturating_sub(1)
            .checked_mul(6)
            .ok_or(MeshError::TooLarge)?;
        let mut positions = reserve(count * 2)?;
        let mut uvs = reserve(count * 2)?;
        let mut indices = reserve(index_count)?;
        let repeats = texture_scale > 0.;
        let width = f64::from(width)
            * if repeats {
                f64::from(texture_scale)
            } else {
                1.
            };
        let mut along = 0.;
        let difference = |a: Point, b: Point| {
            (
                f64::from(a.x) - f64::from(b.x),
                f64::from(a.y) - f64::from(b.y),
            )
        };
        for (i, &p) in points.iter().enumerate() {
            let last = points[i.saturating_sub(1)];
            let next = points.get(i + 1).copied().unwrap_or(p);
            let (dx, dy) = difference(next, last);
            let length = (dx * dx + dy * dy).sqrt();
            let (x, y) = (f64::from(p.x), f64::from(p.y));
            let (nx, ny) = if length < 1e-6 {
                (0., 0.)
            } else {
                (dy / length * width / 2., -dx / length * width / 2.)
            };
            positions.extend([pair(x + nx, y + ny)?, pair(x - nx, y - ny)?]);
            if repeats {
                if width != 0. {
                    let (dx, dy) = difference(p, last);
                    along += (dx * dx + dy * dy).sqrt() / width;
                }
            } else if count > 1 {
                along = i as f64 / f64::from(count - 1);
            }
            uvs.extend([pair(along, 0.)?, pair(along, 1.)?]);
            if i + 1 < points.len() {
                let base = i as u32 * 2;
                indices.extend([base, base + 1, base + 2, base + 2, base + 1, base + 3]);
            }
        }
        Ok(Self {
            positions,
            uvs,
            indices,
        })
    }
}

/// Two vertices per point. A positive texture scale repeats by distance, zero stretches the texture along the rope.
pub fn rope_geometry(
    points: &[Point],
    width: f32,
    texture_scale: f32,
) -> Result<Geometry, MeshError> {
    let rope = RopeData::build(points, width, texture_scale)?;
    Ok(mesh_geometry(
        &rope.positions,
        &rope.uvs,
        Some(&rope.indices),
    ))
}

/// A strip along a polyline. Editing its points through `Scene::view_mut` updates the positions and bounds
/// at the next query or frame. Its width follows the logical height of the texture.
#[derive(Debug)]
pub struct MeshRope {
    pub mesh: Mesh,
    pub points: Vec<Point>,
    /// Rebuild vertex data when a point moves. Call [`Self::refresh`] to do this manually.
    pub auto_update: bool,
    /// A positive value also switches the texture source to repeat for all its users.
    pub texture_scale: f32,
    width: f32,
    last_scale: f32,
    last_points: Vec<Point>,
}

impl MeshRope {
    pub fn new(
        texture: impl Into<Texture>,
        textures: &TextureLibrary,
        points: Vec<Point>,
    ) -> Result<Self, MeshError> {
        let texture = texture.into();
        let width = texture_size(&texture, textures)
            .ok_or(MeshError::MissingTexture)?
            .y;
        let mesh = Mesh::new(rope_geometry(&points, width, 0.)?, texture);
        Ok(Self {
            mesh,
            width,
            auto_update: true,
            texture_scale: 0.,
            last_scale: 0.,
            last_points: points.clone(),
            points,
        })
    }

    /// The width before applying `texture_scale`.
    pub const fn width(&self) -> f32 {
        self.width
    }

    pub fn refresh(&mut self) -> Result<(), MeshError> {
        self.rebuild(self.width)
    }

    fn rebuild(&mut self, width: f32) -> Result<(), MeshError> {
        let [positions, uvs, indices] = generated_buffers(&self.mesh.geometry)?;
        if [positions, uvs, indices].into_iter().any(Buffer::is_in_use) {
            return Err(BufferError::InUse.into());
        }
        let data = RopeData::build(&self.points, width, self.texture_scale)?;
        replace(positions, &data.positions)?;
        replace(uvs, &data.uvs)?;
        replace(indices, &data.indices)?;
        self.width = width;
        self.last_scale = self.texture_scale;
        self.last_points.clone_from(&self.points);
        Ok(())
    }

    fn before_prepare(&mut self, ctx: &mut PrepareContext<'_>) -> Result<(), MeshError> {
        let Some(texture) = &self.mesh.texture else {
            return Ok(());
        };
        let textures = ctx.textures();
        let Some(size) = texture_size(texture, textures) else {
            return Ok(());
        };
        let id = texture.source();
        if size.y != self.width
            || self.texture_scale != self.last_scale
            || (self.auto_update && self.points != self.last_points)
        {
            self.mesh.observed = None;
            self.rebuild(size.y)?;
        }
        if self.texture_scale > 0.
            && let Some(source) = textures.get(id)
        {
            let mut style = source.descriptor().style;
            if style.wrap != [WrapMode::Repeat; 3] {
                style.wrap = [WrapMode::Repeat; 3];
                textures
                    .set_style(id, style)
                    .map_err(|_| MeshError::MissingTexture)?;
            }
        }
        Ok(())
    }
}

macro_rules! mesh_view {
    ($name:ident) => {
        impl View for $name {
            fn prepare(&mut self, ctx: &mut PrepareContext<'_>) {
                if let Err(error) = self.before_prepare(ctx) {
                    if matches!(error, MeshError::Buffer(BufferError::InUse)) {
                        // A later update or bounds query collects this after the reader can return.
                        ctx.notifier().notify();
                    }
                    ctx.report(error);
                }
                self.mesh.prepare(ctx);
            }

            fn bounds(&self) -> Bounds {
                self.mesh.bounds()
            }

            fn contains_point(&self, point: Point) -> bool {
                self.mesh.contains_point(point)
            }

            fn validate(&mut self, ctx: &mut ValidateContext<'_>) -> Structure {
                self.mesh.validate(ctx)
            }

            fn emit(&self, ctx: &mut EmitContext<'_>) {
                self.mesh.emit(ctx);
            }

            fn update(&self, ctx: &mut UpdateContext<'_>) {
                self.mesh.update(ctx);
            }

            fn removed(&mut self, ctx: &mut RemoveContext<'_>) {
                self.mesh.removed(ctx);
            }

            fn default_label(&self) -> Option<&'static str> {
                Some(stringify!($name))
            }
        }
    };
}

mesh_view!(MeshPlane);
mesh_view!(PerspectiveMesh);
mesh_view!(MeshRope);

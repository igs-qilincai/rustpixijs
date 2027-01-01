// Ported from PixiJS v8.24.0 src/scene/mesh/shared/{Mesh,MeshGeometry,BatchableMesh,MeshPipe}.ts
// (MIT, see THIRD_PARTY_NOTICES.md).

//! Textured and shaded geometry. Add a [`Mesh`] with [`Scene::create_view`](crate::scene::Scene::create_view).

mod geometry;
#[cfg(test)]
mod surface_tests;
mod surfaces;
#[cfg(test)]
mod tests;
mod triangles;

pub use geometry::{attribute_stride, draw_range, geometry_bounds, vertex_count};
pub use surfaces::{
    MeshError, MeshPlane, MeshRope, PerspectiveMesh, perspective_geometry, plane_geometry,
    rope_geometry,
};

use crate::bounds::Bounds;
use crate::interface::{
    Attribute, BlendMode, Buffer, BufferUsage, ChangeNotifier, ElementDesc, ElementKey,
    EmitContext, Geometry, GeometryRef, Payload, PipeId, PrepareContext, RemoveContext, Shader,
    State, StepMode, Structure, Texture, TextureId, TextureMatrix, Topology, UpdateContext,
    ValidateContext, VertexFormat, View,
};
use crate::math::{Matrix, Point};

const KEY: ElementKey = ElementKey(0);

/// Pipe for a mesh drawn in a separate draw call.
pub const PIPE: PipeId = PipeId("mesh");

/// Ordinary mesh geometry with normalized texture coordinates. Without indices, vertices are
/// drawn in order. Cloning the geometry shares its buffers, including edits to their contents.
pub fn mesh_geometry(
    positions: &[[f32; 2]],
    uvs: &[[f32; 2]],
    indices: Option<&[u32]>,
) -> Geometry {
    let points = |name: &str, data: &[[f32; 2]]| Attribute {
        name: name.into(),
        buffer: Buffer::new(BufferUsage::Vertex, bytemuck::cast_slice(data).to_vec()),
        format: VertexFormat::Float32x2,
        stride: 0,
        offset: 0,
        step: StepMode::Vertex,
    };
    Geometry {
        attributes: vec![points("aPosition", positions), points("aUV", uvs)],
        indices: indices
            .map(|data| Buffer::new(BufferUsage::Index, bytemuck::cast_slice(data).to_vec())),
        ..Geometry::default()
    }
}

/// Batch compatible meshes together, or keep a mesh in its own draw call.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BatchMode {
    /// Batch at most 100 vertices per mesh.
    #[default]
    Auto,
    /// Ignore the size limit. Custom shaders, instances, depth and culling still require their own draw calls.
    Batch,
    NoBatch,
}

/// The material of a mesh drawn in its own call.
#[derive(Debug)]
pub enum Material {
    Texture {
        source: TextureId,
        map: Matrix,
    },
    Shader {
        shader: Shader,
        straight_alpha: bool,
    },
}

/// What the mesh pipe receives.
#[derive(Debug)]
pub struct MeshDraw {
    pub geometry: Geometry,
    pub material: Material,
    pub state: State,
    pub start: u32,
    pub count: Option<u32>,
}

#[derive(Debug)]
enum Draw {
    Empty,
    Batch {
        blend: BlendMode,
        source: TextureId,
        positions: Vec<[f32; 2]>,
        uvs: Vec<[f32; 2]>,
        indices: Vec<u32>,
    },
    Separate {
        blend: BlendMode,
        payload: Payload,
    },
}

impl Draw {
    fn same_structure(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Empty, Self::Empty) => true,
            (
                Self::Batch {
                    blend,
                    positions,
                    indices,
                    ..
                },
                Self::Batch {
                    blend: b,
                    positions: p,
                    indices: i,
                    ..
                },
            ) => blend == b && positions.len() == p.len() && indices == i,
            (Self::Separate { blend, .. }, Self::Separate { blend: b, .. }) => blend == b,
            _ => false,
        }
    }

    fn element(&self) -> Option<ElementDesc<'_>> {
        let Self::Batch {
            blend,
            source,
            positions,
            uvs,
            indices,
        } = self
        else {
            return None;
        };
        Some(ElementDesc {
            blend: *blend,
            texture: Some(*source),
            ..ElementDesc::new(
                KEY,
                GeometryRef::Mesh {
                    positions,
                    uvs,
                    indices,
                },
            )
        })
    }
}

#[derive(Debug)]
struct Observed {
    notifier: ChangeNotifier,
    buffers: Vec<Buffer>,
    texture: Option<Texture>,
}

impl Drop for Observed {
    fn drop(&mut self) {
        for buffer in &self.buffers {
            buffer.stop_observing(&self.notifier);
        }
        if let Some(texture) = &self.texture {
            texture.stop_observing(&self.notifier);
        }
    }
}

/// Geometry drawn with a texture or a custom shader. Bounds and hits use the local
/// `aPosition` coordinates before vertex shading and instancing. Hit tests respect the
/// draw range and the actual triangle topology, including strip restarts. A draw with
/// out-of-range indices is skipped.
#[derive(Debug)]
pub struct Mesh {
    pub geometry: Geometry,
    /// With no shader, `None` draws nothing.
    pub texture: Option<Texture>,
    /// Replaces the texture material. Bind its textures and uniforms on the shader itself.
    pub shader: Option<Shader>,
    /// Blending convention of the custom shader's output. The texture material reads it from the source.
    pub straight_alpha: bool,
    pub state: State,
    pub batch_mode: BatchMode,
    /// First index, or first vertex for a non-indexed draw.
    pub start: u32,
    /// Overrides [`Geometry::count`] when set.
    pub count: Option<u32>,
    observed: Option<Observed>,
    draw: Draw,
}

impl Mesh {
    fn from_geometry(geometry: Geometry) -> Self {
        Self {
            geometry,
            texture: None,
            shader: None,
            straight_alpha: false,
            state: State::DEFAULT_2D,
            batch_mode: BatchMode::Auto,
            start: 0,
            count: None,
            observed: None,
            draw: Draw::Empty,
        }
    }

    /// Draws a mesh with the built-in texture material. The attributes are `aPosition`
    /// and `aUV`, as supplied by [`mesh_geometry`].
    pub fn new(geometry: Geometry, texture: impl Into<Texture>) -> Self {
        Self {
            texture: Some(texture.into()),
            ..Self::from_geometry(geometry)
        }
    }

    /// Draws a mesh with a custom WGSL program. The geometry supplies the named vertex inputs.
    pub fn with_shader(geometry: Geometry, shader: Shader) -> Self {
        Self {
            shader: Some(shader),
            ..Self::from_geometry(geometry)
        }
    }

    /// Whether the material and geometry are compatible with the batcher.
    pub fn batched(&self) -> bool {
        let geometry = &self.geometry;
        self.shader.is_none()
            && self.texture.is_some()
            && !self.state.depth_test
            && !self.state.culling
            && geometry::valid_layout(geometry)
            && geometry.instance_count.is_none()
            && matches!(
                geometry.topology,
                Topology::TriangleList | Topology::TriangleStrip
            )
            && geometry
                .attributes
                .iter()
                .all(|a| a.step == StepMode::Vertex)
            && ["aPosition", "aUV"].iter().all(|name| {
                triangles::attribute(geometry, name)
                    .is_some_and(|a| a.format == VertexFormat::Float32x2)
            })
            && match self.batch_mode {
                BatchMode::Auto => vertex_count(geometry) <= 100,
                BatchMode::Batch => true,
                BatchMode::NoBatch => false,
            }
    }

    fn drawing(&self, ctx: &mut ValidateContext<'_>) -> Draw {
        let Some(range) = triangles::range(&self.geometry, self.start, self.count) else {
            return Draw::Empty;
        };
        let blend = self.state.blend;
        let material = if let Some(shader) = &self.shader {
            Material::Shader {
                shader: shader.clone(),
                straight_alpha: self.straight_alpha,
            }
        } else {
            let Some(texture) = &self.texture else {
                return Draw::Empty;
            };
            let Some(matrix) = TextureMatrix::new(texture, ctx.textures()) else {
                return Draw::Empty;
            };
            let source = texture.source();
            if self.batched() {
                let mut indices = Vec::with_capacity(range.len());
                triangles::triangles(&self.geometry, range, |face| {
                    indices.extend(face);
                    false
                });
                if indices.is_empty() {
                    return Draw::Empty;
                }
                let count = vertex_count(&self.geometry);
                let values = |name: &str| {
                    let attr = triangles::attribute(&self.geometry, name).unwrap();
                    attr.buffer.read(|bytes| {
                        (0..count)
                            .map(|i| triangles::point(attr, bytes, i))
                            .collect::<Vec<_>>()
                    })
                };
                let mut uvs = values("aUV");
                matrix.multiply_uvs(&mut uvs);
                return Draw::Batch {
                    blend,
                    source,
                    positions: values("aPosition"),
                    uvs,
                    indices,
                };
            }
            Material::Texture {
                source,
                map: matrix.map_coord,
            }
        };
        let payload = Payload::new(MeshDraw {
            geometry: self.geometry.clone(),
            material,
            state: self.state,
            start: self.start,
            count: self.count,
        });
        Draw::Separate { blend, payload }
    }
}

impl View for Mesh {
    fn prepare(&mut self, ctx: &mut PrepareContext<'_>) {
        let geometry = &self.geometry;
        let buffers = geometry
            .attributes
            .iter()
            .map(|a| &a.buffer)
            .chain(&geometry.indices);
        if let Some(previous) = &self.observed {
            let same_texture = match (&previous.texture, &self.texture) {
                (None, None) => true,
                (Some(old), Some(new)) => old.same_as(new),
                _ => false,
            };
            if same_texture
                && previous
                    .buffers
                    .iter()
                    .map(Buffer::id)
                    .eq(buffers.clone().map(Buffer::id))
            {
                return;
            }
        }
        self.observed = None;
        let notifier = ctx.notifier();
        let buffers: Vec<_> = buffers.cloned().collect();
        for buffer in &buffers {
            buffer.observe(&notifier);
        }
        if let Some(texture) = &self.texture {
            texture.observe(&notifier);
        }
        self.observed = Some(Observed {
            notifier,
            buffers,
            texture: self.texture.clone(),
        });
    }

    fn bounds(&self) -> Bounds {
        if geometry::valid_layout(&self.geometry) {
            geometry_bounds(&self.geometry, "aPosition")
        } else {
            Bounds::default()
        }
    }

    fn contains_point(&self, point: Point) -> bool {
        triangles::contains(&self.geometry, self.start, self.count, point)
    }

    fn validate(&mut self, ctx: &mut ValidateContext<'_>) -> Structure {
        let next = self.drawing(ctx);
        let same = self.draw.same_structure(&next);
        self.draw = next;
        if same {
            Structure::Unchanged
        } else {
            Structure::Changed
        }
    }

    fn emit(&self, ctx: &mut EmitContext<'_>) {
        if let Draw::Separate { blend, payload } = &self.draw {
            ctx.custom(KEY, PIPE, *blend, payload.clone());
        } else if let Some(element) = self.draw.element() {
            ctx.element(&element);
        }
    }

    fn update(&self, ctx: &mut UpdateContext<'_>) {
        if let Draw::Separate { payload, .. } = &self.draw {
            ctx.custom(KEY, payload.clone());
        } else if let Some(element) = self.draw.element() {
            ctx.element(&element);
        }
    }

    fn removed(&mut self, _: &mut RemoveContext<'_>) {
        self.observed = None;
        self.draw = Draw::Empty;
    }

    fn default_label(&self) -> Option<&'static str> {
        Some("Mesh")
    }
}

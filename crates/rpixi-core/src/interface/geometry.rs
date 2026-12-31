use super::{BlendMode, Buffer, VertexFormat};

/// How vertices are connected.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Topology {
    PointList,
    LineList,
    LineStrip,
    #[default]
    TriangleList,
    TriangleStrip,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum StepMode {
    #[default]
    Vertex,
    Instance,
}

/// An attribute of a [`Geometry`], matched with the vertex input of the same name in the shader.
#[derive(Clone, Debug)]
pub struct Attribute {
    pub name: String,
    pub buffer: Buffer,
    pub format: VertexFormat,
    /// Bytes from one vertex to the next. 0 if the buffer holds nothing else.
    pub stride: u32,
    /// Bytes before the first vertex.
    pub offset: u32,
    pub step: StepMode,
}

/// Vertices for a pipe that does not use the batcher. Views and shaders can share its buffers.
#[derive(Clone, Debug, Default)]
pub struct Geometry {
    pub label: String,
    pub attributes: Vec<Attribute>,
    /// `u32` indices. Without them the vertices are used in order.
    pub indices: Option<Buffer>,
    /// How many indices, or vertices if there are none, to draw. `None` draws all.
    pub count: Option<u32>,
    pub topology: Topology,
    /// `None` for geometry without instances.
    pub instance_count: Option<u32>,
}

/// What the GPU does besides shading.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct State {
    /// [`BlendMode::None`] turns blending off.
    pub blend: BlendMode,
    pub depth_test: bool,
    pub depth_write: bool,
    /// Skips triangles that show their back.
    pub culling: bool,
    pub clockwise_front_face: bool,
    /// Depth bias. 0 for none.
    pub polygon_offset: f32,
}

impl State {
    /// Blending without depth and culling.
    pub const DEFAULT_2D: Self = Self {
        blend: BlendMode::Inherit,
        depth_test: false,
        depth_write: true,
        culling: false,
        clockwise_front_face: false,
        polygon_offset: 0.0,
    };
}

impl Default for State {
    fn default() -> Self {
        Self::DEFAULT_2D
    }
}

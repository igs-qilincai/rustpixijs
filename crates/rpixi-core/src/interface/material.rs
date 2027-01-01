use super::instruction::ElementRef;

/// Selects how the vertices of an element are packed and shaded. Materials are registered with the
/// renderer under their id. Elements of one batch have the same material.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct MaterialId(pub &'static str);

impl MaterialId {
    /// Texture times color, with the 24-byte vertex of PixiJS. It needs no extra data.
    pub const DEFAULT: Self = Self("default");
    /// Two-color tinting: dark texels take a second color. The extra data is one straight RGBA color with
    /// 8 bits per channel for each vertex.
    pub const TWO_COLOR: Self = Self("two-color");
    /// Glyphs whose texture has distances to their outline in place of colors, in one channel or in three. The extra
    /// data is the distance range in pixels of the texture at the size of the element, as one `f32` for each vertex.
    pub const DISTANCE_FIELD: Self = Self("distance-field");
}

impl Default for MaterialId {
    fn default() -> Self {
        Self::DEFAULT
    }
}

macro_rules! vertex_formats {
    ($($name:ident: $size:literal),* $(,)?) => {
        /// Type of a vertex attribute, named as in WebGPU.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        #[non_exhaustive]
        pub enum VertexFormat {
            $($name,)*
        }

        impl VertexFormat {
            /// Size in bytes.
            pub const fn size(self) -> u32 {
                match self {
                    $(Self::$name => $size,)*
                }
            }
        }
    };
}

vertex_formats! {
    Uint8x2: 2, Uint8x4: 4, Sint8x2: 2, Sint8x4: 4, Unorm8x2: 2, Unorm8x4: 4, Snorm8x2: 2, Snorm8x4: 4,
    Uint16x2: 4, Uint16x4: 8, Sint16x2: 4, Sint16x4: 8, Unorm16x2: 4, Unorm16x4: 8, Snorm16x2: 4,
    Snorm16x4: 8, Float16x2: 4, Float16x4: 8, Float32: 4, Float32x2: 8, Float32x3: 12, Float32x4: 16,
    Uint32: 4, Uint32x2: 8, Uint32x3: 12, Uint32x4: 16, Sint32: 4, Sint32x2: 8, Sint32x3: 12,
    Sint32x4: 16,
}

/// The vertex of a [`BatchMaterial`]. Attribute `i` is `@location(i)` in the shader, and all of them
/// follow each other without gaps.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct VertexLayout {
    pub attributes: Vec<VertexFormat>,
}

impl VertexLayout {
    /// Bytes per vertex.
    pub fn stride(&self) -> usize {
        self.attributes
            .iter()
            .map(|format| format.size() as usize)
            .sum()
    }
}

/// A vertex format of the batcher together with its shader.
///
/// The renderer brings [`MaterialId::DEFAULT`] along. Everything else that wants to be batched, such as
/// two-color tinting, distance fields or smooth lines, registers its own material.
pub trait BatchMaterial {
    fn id(&self) -> MaterialId;

    fn layout(&self) -> VertexLayout;

    /// Bytes of [`ElementRef::extras`] per vertex. The renderer leaves out elements that have another
    /// amount and reports them.
    fn extra_stride(&self) -> usize {
        0
    }

    /// The WGSL module with the entry points `vs_main` and `fs_main`, for batches of up to
    /// `max_textures` textures. The bindings are those of the batcher in `rpixi-render`.
    fn wgsl(&self, max_textures: usize) -> String;

    /// Writes one vertex after the other to `out`, which is [`VertexLayout::stride`] bytes long for each of
    /// them. It may still contain other data, so every byte has to be written.
    ///
    /// The material applies the transform, tint and alpha in `element.node`, except where `alpha` replaces
    /// the alpha of the node: inside of a section that is composited on its own.
    fn pack(&self, element: &ElementRef<'_>, placement: &BatchPlacement, out: &mut [u8]);
}

/// What the batcher decided about an element.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BatchPlacement {
    /// Index of the texture in the batch.
    pub texture_slot: u16,
    /// The alpha to use instead of the one of the node.
    pub alpha: f32,
    /// Whether vertices snap to whole pixels, from the node or for the whole renderer.
    pub round_pixels: bool,
}

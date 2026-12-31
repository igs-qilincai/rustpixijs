/// How texels are stored. Compressed formats will be added with the loaders that need them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum TextureFormat {
    R8Unorm,
    Rg8Unorm,
    #[default]
    Rgba8Unorm,
    Rgba8UnormSrgb,
    Bgra8Unorm,
    Bgra8UnormSrgb,
    R16Float,
    Rg16Float,
    Rgba16Float,
    R32Float,
    Rg32Float,
    Rgba32Float,
}

/// The smallest unit of a format, a single texel unless the format is compressed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BlockSize {
    pub width: u32,
    pub height: u32,
    pub bytes: usize,
}

impl BlockSize {
    /// Bytes of tightly packed blocks that cover an area. `None` if that overflows.
    pub fn byte_length(self, width: u32, height: u32) -> Option<usize> {
        let columns = width.div_ceil(self.width) as usize;
        let rows = height.div_ceil(self.height) as usize;
        columns.checked_mul(rows)?.checked_mul(self.bytes)
    }
}

impl TextureFormat {
    pub const fn block_size(self) -> BlockSize {
        let bytes = match self {
            Self::R8Unorm => 1,
            Self::Rg8Unorm | Self::R16Float => 2,
            Self::Rgba8Unorm
            | Self::Rgba8UnormSrgb
            | Self::Bgra8Unorm
            | Self::Bgra8UnormSrgb
            | Self::Rg16Float
            | Self::R32Float => 4,
            Self::Rgba16Float | Self::Rg32Float => 8,
            Self::Rgba32Float => 16,
        };
        BlockSize {
            width: 1,
            height: 1,
            bytes,
        }
    }
}

/// How the pixels in the library relate to those on the GPU.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum AlphaMode {
    /// The pixels have straight alpha. The renderer multiplies it in when it uploads them.
    #[default]
    PremultiplyOnUpload,
    /// The pixels are premultiplied already.
    Premultiplied,
    /// The pixels are uploaded as they are, and the renderer picks blend equations for straight alpha.
    /// Also for data that is no color, such as distance fields.
    Straight,
}

/// Dimension of a texture and of the view that shaders get.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TextureShape {
    #[default]
    D2,
    D2Array {
        layers: u32,
    },
    /// Six square layers.
    Cube,
    D3 {
        depth: u32,
    },
}

impl TextureShape {
    /// Layers, or slices of a 3D texture at the given mipmap level.
    pub fn layers(self, mip_level: u32) -> u32 {
        match self {
            Self::D2 => 1,
            Self::D2Array { layers } => layers,
            Self::Cube => 6,
            Self::D3 { depth } => depth.checked_shr(mip_level).unwrap_or(0).max(1),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ScaleMode {
    Nearest,
    #[default]
    Linear,
}

/// What a texture shows outside of its edges.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum WrapMode {
    #[default]
    ClampToEdge,
    Repeat,
    MirrorRepeat,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CompareFunction {
    Never,
    Less,
    Equal,
    LessEqual,
    Greater,
    NotEqual,
    GreaterEqual,
    Always,
}

/// How a texture is sampled. Every texture has exactly one style, because WebGL2 leaves no room for
/// separate samplers in a batch. Renderers compare styles by value.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SamplerStyle {
    /// Along u, v and w.
    pub wrap: [WrapMode; 3],
    /// Used when a texel covers more than a pixel.
    pub mag_filter: ScaleMode,
    /// Used when a texel covers less than a pixel.
    pub min_filter: ScaleMode,
    pub mipmap_filter: ScaleMode,
    pub lod_min_clamp: f32,
    pub lod_max_clamp: f32,
    pub compare: Option<CompareFunction>,
    /// 1 to 16. Above 1 all filters are linear.
    pub max_anisotropy: u16,
}

impl Default for SamplerStyle {
    fn default() -> Self {
        Self::new(WrapMode::default(), ScaleMode::default())
    }
}

impl SamplerStyle {
    pub const fn new(wrap: WrapMode, filter: ScaleMode) -> Self {
        Self {
            wrap: [wrap; 3],
            mag_filter: filter,
            min_filter: filter,
            mipmap_filter: filter,
            lod_min_clamp: 0.0,
            lod_max_clamp: 32.0,
            compare: None,
            max_anisotropy: 1,
        }
    }
}

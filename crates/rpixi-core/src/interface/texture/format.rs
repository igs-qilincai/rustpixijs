/// How texels are stored.
///
/// What an `Srgb` format holds is converted to linear colors when it is sampled. Blending happens on encoded values, as
/// in PixiJS, so images in these formats look darker unless a shader encodes them again.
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
    Rgba8Snorm,
    /// Packed unsigned floating point. Red and green take eleven bits each, blue takes ten.
    Rg11b10Ufloat,
    /// A GPU-only depth and stencil attachment. Its nominal four-byte size does not
    /// describe a CPU transfer format. The device chooses the depth representation.
    Depth24PlusStencil8,
    // Integer data is used verbatim, including the fourth component.
    R8Uint,
    R8Sint,
    Rg8Uint,
    Rg8Sint,
    Rgba8Uint,
    Rgba8Sint,
    R16Uint,
    R16Sint,
    Rg16Uint,
    Rg16Sint,
    Rgba16Uint,
    Rgba16Sint,
    R32Uint,
    R32Sint,
    Rg32Uint,
    Rg32Sint,
    Rgba32Uint,
    Rgba32Sint,
    /// Red is in the lowest bits.
    Rgb10a2Unorm,
    Bc1RgbaUnorm,
    Bc1RgbaUnormSrgb,
    Bc2RgbaUnorm,
    Bc2RgbaUnormSrgb,
    Bc3RgbaUnorm,
    Bc3RgbaUnormSrgb,
    Bc4RUnorm,
    Bc4RSnorm,
    Bc5RgUnorm,
    Bc5RgSnorm,
    Bc6hRgbUfloat,
    Bc6hRgbFloat,
    Bc7RgbaUnorm,
    Bc7RgbaUnormSrgb,
    Etc2Rgb8Unorm,
    Etc2Rgb8UnormSrgb,
    Etc2Rgb8A1Unorm,
    Etc2Rgb8A1UnormSrgb,
    Etc2Rgba8Unorm,
    Etc2Rgba8UnormSrgb,
    EacR11Unorm,
    EacR11Snorm,
    EacRg11Unorm,
    EacRg11Snorm,
    Astc {
        block: AstcBlock,
        srgb: bool,
    },
}

/// Compressed formats that a device supports either all or not at all.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum TextureCompression {
    /// BC1 to BC7, which are also known as S3TC or DXT, RGTC and BPTC. Mostly on desktops.
    Bc,
    /// ETC2 and EAC. Mostly on phones.
    Etc2,
    /// ASTC without high dynamic range. Mostly on phones and on Apple GPUs.
    Astc,
}

/// Width and height of the blocks of an ASTC texture, which take 16 bytes each.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AstcBlock {
    B4x4,
    B5x4,
    B5x5,
    B6x5,
    B6x6,
    B8x5,
    B8x6,
    B8x8,
    B10x5,
    B10x6,
    B10x8,
    B10x10,
    B12x10,
    B12x12,
}

impl AstcBlock {
    pub const ALL: [Self; 14] = [
        Self::B4x4,
        Self::B5x4,
        Self::B5x5,
        Self::B6x5,
        Self::B6x6,
        Self::B8x5,
        Self::B8x6,
        Self::B8x8,
        Self::B10x5,
        Self::B10x6,
        Self::B10x8,
        Self::B10x10,
        Self::B12x10,
        Self::B12x12,
    ];

    pub const fn size(self) -> (u32, u32) {
        match self {
            Self::B4x4 => (4, 4),
            Self::B5x4 => (5, 4),
            Self::B5x5 => (5, 5),
            Self::B6x5 => (6, 5),
            Self::B6x6 => (6, 6),
            Self::B8x5 => (8, 5),
            Self::B8x6 => (8, 6),
            Self::B8x8 => (8, 8),
            Self::B10x5 => (10, 5),
            Self::B10x6 => (10, 6),
            Self::B10x8 => (10, 8),
            Self::B10x10 => (10, 10),
            Self::B12x10 => (12, 10),
            Self::B12x12 => (12, 12),
        }
    }

    /// `None` if there are no such blocks.
    pub fn from_size(width: u32, height: u32) -> Option<Self> {
        let size = (width, height);
        Self::ALL.into_iter().find(|block| block.size() == size)
    }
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
        let (width, height, bytes) = match self {
            Self::R8Unorm | Self::R8Uint | Self::R8Sint => (1, 1, 1),
            Self::Rg8Unorm
            | Self::Rg8Uint
            | Self::Rg8Sint
            | Self::R16Float
            | Self::R16Uint
            | Self::R16Sint => (1, 1, 2),
            Self::Rgba8Unorm
            | Self::Rgba8Uint
            | Self::Rgba8Sint
            | Self::Rg16Uint
            | Self::Rg16Sint
            | Self::R32Uint
            | Self::R32Sint
            | Self::Rg11b10Ufloat
            | Self::Depth24PlusStencil8
            | Self::Rgba8UnormSrgb
            | Self::Rgba8Snorm
            | Self::Bgra8Unorm
            | Self::Bgra8UnormSrgb
            | Self::Rgb10a2Unorm
            | Self::Rg16Float
            | Self::R32Float => (1, 1, 4),
            Self::Rgba16Float
            | Self::Rgba16Uint
            | Self::Rgba16Sint
            | Self::Rg32Float
            | Self::Rg32Uint
            | Self::Rg32Sint => (1, 1, 8),
            Self::Rgba32Float | Self::Rgba32Uint | Self::Rgba32Sint => (1, 1, 16),
            Self::Bc1RgbaUnorm
            | Self::Bc1RgbaUnormSrgb
            | Self::Bc4RUnorm
            | Self::Bc4RSnorm
            | Self::Etc2Rgb8Unorm
            | Self::Etc2Rgb8UnormSrgb
            | Self::Etc2Rgb8A1Unorm
            | Self::Etc2Rgb8A1UnormSrgb
            | Self::EacR11Unorm
            | Self::EacR11Snorm => (4, 4, 8),
            Self::Bc2RgbaUnorm
            | Self::Bc2RgbaUnormSrgb
            | Self::Bc3RgbaUnorm
            | Self::Bc3RgbaUnormSrgb
            | Self::Bc5RgUnorm
            | Self::Bc5RgSnorm
            | Self::Bc6hRgbUfloat
            | Self::Bc6hRgbFloat
            | Self::Bc7RgbaUnorm
            | Self::Bc7RgbaUnormSrgb
            | Self::Etc2Rgba8Unorm
            | Self::Etc2Rgba8UnormSrgb
            | Self::EacRg11Unorm
            | Self::EacRg11Snorm => (4, 4, 16),
            Self::Astc { block, .. } => {
                let (width, height) = block.size();
                (width, height, 16)
            }
        };
        BlockSize {
            width,
            height,
            bytes,
        }
    }

    /// What a device has to support for this format. `None` if it is not compressed.
    pub const fn compression(self) -> Option<TextureCompression> {
        match self {
            Self::Bc1RgbaUnorm
            | Self::Bc1RgbaUnormSrgb
            | Self::Bc2RgbaUnorm
            | Self::Bc2RgbaUnormSrgb
            | Self::Bc3RgbaUnorm
            | Self::Bc3RgbaUnormSrgb
            | Self::Bc4RUnorm
            | Self::Bc4RSnorm
            | Self::Bc5RgUnorm
            | Self::Bc5RgSnorm
            | Self::Bc6hRgbUfloat
            | Self::Bc6hRgbFloat
            | Self::Bc7RgbaUnorm
            | Self::Bc7RgbaUnormSrgb => Some(TextureCompression::Bc),
            Self::Etc2Rgb8Unorm
            | Self::Etc2Rgb8UnormSrgb
            | Self::Etc2Rgb8A1Unorm
            | Self::Etc2Rgb8A1UnormSrgb
            | Self::Etc2Rgba8Unorm
            | Self::Etc2Rgba8UnormSrgb
            | Self::EacR11Unorm
            | Self::EacR11Snorm
            | Self::EacRg11Unorm
            | Self::EacRg11Snorm => Some(TextureCompression::Etc2),
            Self::Astc { .. } => Some(TextureCompression::Astc),
            _ => None,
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

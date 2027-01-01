//! Textures in GPU formats and optional Basis Universal transcoding.

use std::ops::Range;

use rpixi_core::interface::{AlphaMode, BlockSize, TextureCompression, TextureFormat};

use super::{AssetError, LoadContext};

mod astc;
#[cfg(feature = "basis")]
mod basis;
mod dds;
mod ktx;
mod ktx2;

/// What the header of a file says about its content.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Container {
    pub format: TextureFormat,
    pub alpha_mode: AlphaMode,
    pub width: u32,
    pub height: u32,
    /// Where the mipmap levels are in the file.
    pub levels: Vec<Range<usize>>,
    /// Whether the file has pixels of three bytes, which no GPU supports.
    pub lacks_alpha: bool,
}

/// The kinds of files.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ContainerKind {
    Astc,
    #[cfg(feature = "basis")]
    Basis,
    Dds,
    Ktx,
    Ktx2,
}

impl ContainerKind {
    pub const ALL: &'static [Self] = &[
        Self::Astc,
        #[cfg(feature = "basis")]
        Self::Basis,
        Self::Dds,
        Self::Ktx,
        Self::Ktx2,
    ];

    pub const fn extension(self) -> &'static str {
        match self {
            Self::Astc => ".astc",
            #[cfg(feature = "basis")]
            Self::Basis => ".basis",
            Self::Dds => ".dds",
            Self::Ktx => ".ktx",
            Self::Ktx2 => ".ktx2",
        }
    }

    /// Finds the texture in a file. Files of the other kinds say for themselves whether they have `srgb` colors.
    pub async fn decode(
        self,
        bytes: &[u8],
        srgb: bool,
        ctx: &LoadContext,
    ) -> Result<(Container, Vec<Vec<u8>>), AssetError> {
        let container = match self {
            #[cfg(feature = "basis")]
            Self::Basis => return basis::read(bytes, ctx).await,
            Self::Astc => astc::read(bytes, srgb),
            Self::Dds => dds::read(bytes),
            Self::Ktx => ktx::read(bytes),
            Self::Ktx2 => match ktx2::read(bytes, ctx)? {
                ktx2::Image::Native(image) => Ok(image),
                #[cfg(feature = "basis")]
                ktx2::Image::Uastc { image, zstd } => {
                    return basis::read_ktx2(bytes, image, zstd, ctx).await;
                }
            },
        }?;
        let (width, height) = container.whole_size();
        ctx.limits().check_image(width, height)?;
        if !ctx.supports_format(container.format) {
            return Err(AssetError::Unsupported(format!(
                "the GPU does not support textures in the format {:?}, the asset needs another file for it",
                container.format
            )));
        }
        let levels = container.take_levels(bytes);
        Ok((container, levels))
    }
}

impl Container {
    /// The size that is a multiple of the blocks. WebGPU and wgpu only create compressed textures of such a size.
    pub fn whole_size(&self) -> (u32, u32) {
        let block = self.format.block_size();
        let round = |size: u32, block: u32| size.div_ceil(block).saturating_mul(block);
        (
            round(self.width, block.width),
            round(self.height, block.height),
        )
    }

    /// The pixels of all mipmap levels of a texture of [`Container::whole_size`].
    pub fn take_levels(&self, bytes: &[u8]) -> Vec<Vec<u8>> {
        let whole = self.whole_size();
        let levels = (0..).zip(&self.levels);
        levels
            .map(|(level, range)| {
                let data = bytes.get(range.clone()).unwrap_or_default();
                if self.lacks_alpha {
                    return add_alpha(data);
                }
                let shrink = |(width, height): (u32, u32)| {
                    let shrink = |size: u32| size.checked_shr(level).unwrap_or(0).max(1);
                    (shrink(width), shrink(height))
                };
                let block = self.format.block_size();
                let (from, to) = (shrink((self.width, self.height)), shrink(whole));
                extend_blocks(data, block, blocks(block, from), blocks(block, to))
            })
            .collect()
    }
}

/// Columns and rows of blocks.
fn blocks(block: BlockSize, (width, height): (u32, u32)) -> (usize, usize) {
    let columns = width.div_ceil(block.width) as usize;
    let rows = height.div_ceil(block.height) as usize;
    (columns, rows)
}

/// Repeats the last column and row of blocks. Rounding can make a mipmap level of the whole size larger than that in
/// the file.
fn extend_blocks(
    data: &[u8],
    block: BlockSize,
    (columns, rows): (usize, usize),
    (wanted_columns, wanted_rows): (usize, usize),
) -> Vec<u8> {
    if (columns, rows) == (wanted_columns, wanted_rows) {
        return data.to_vec();
    }
    let mut extended = Vec::with_capacity(wanted_columns * wanted_rows * block.bytes);
    for row in 0..wanted_rows {
        let start = row.min(rows - 1) * columns * block.bytes;
        let row = data.get(start..start + columns * block.bytes);
        let row = row.unwrap_or_default();
        extended.extend_from_slice(row);
        for _ in columns..wanted_columns {
            extended.extend_from_slice(&row[row.len().saturating_sub(block.bytes)..]);
        }
    }
    extended
}

fn add_alpha(data: &[u8]) -> Vec<u8> {
    let pixels = data.as_chunks::<3>().0.iter();
    pixels.flat_map(|&[r, g, b]| [r, g, b, 255]).collect()
}

/// The names that PixiJS has for formats in the names of files, such as `image.bc7.dds`, best first.
const FORMAT_NAMES: [(&str, TextureCompression); 10] = [
    ("bc7", TextureCompression::Bc),
    ("bc6h", TextureCompression::Bc),
    ("astc", TextureCompression::Astc),
    ("etc2", TextureCompression::Etc2),
    ("bc5", TextureCompression::Bc),
    ("bc4", TextureCompression::Bc),
    ("bc3", TextureCompression::Bc),
    ("bc2", TextureCompression::Bc),
    ("bc1", TextureCompression::Bc),
    ("eac", TextureCompression::Etc2),
];

pub(super) fn format_names(
    supported: &[TextureCompression],
) -> impl Iterator<Item = &'static str> + '_ {
    let names = FORMAT_NAMES.iter();
    names.filter_map(|(name, compression)| supported.contains(compression).then_some(*name))
}

pub(super) fn is_format_name(name: &str) -> bool {
    name == "basis" || FORMAT_NAMES.iter().any(|(known, _)| *known == name)
}

/// Reads numbers from the header of a file, which can end at any point.
#[derive(Clone, Copy)]
struct Header<'a> {
    kind: &'static str,
    bytes: &'a [u8],
    is_big_endian: bool,
}

impl<'a> Header<'a> {
    const fn new(kind: &'static str, bytes: &'a [u8]) -> Self {
        Self {
            kind,
            bytes,
            is_big_endian: false,
        }
    }

    fn array<const N: usize>(&self, at: usize) -> Result<[u8; N], AssetError> {
        let bytes = self.bytes.get(at..).and_then(|rest| rest.first_chunk());
        bytes.copied().ok_or_else(|| self.truncated())
    }

    fn u32(&self, at: usize) -> Result<u32, AssetError> {
        let bytes = self.array(at)?;
        Ok(if self.is_big_endian {
            u32::from_be_bytes(bytes)
        } else {
            u32::from_le_bytes(bytes)
        })
    }

    fn u64(&self, at: usize) -> Result<u64, AssetError> {
        Ok(u64::from_le_bytes(self.array(at)?))
    }

    fn truncated(&self) -> AssetError {
        self.invalid("it is truncated")
    }

    fn invalid(&self, message: impl ToString) -> AssetError {
        AssetError::invalid(self.kind, message)
    }

    /// The part of the file with the mipmap level that begins at `start`. `None` stands for numbers that overflow.
    fn level(
        &self,
        start: Option<usize>,
        length: Option<usize>,
    ) -> Result<Range<usize>, AssetError> {
        let range = start
            .zip(length)
            .and_then(|(start, length)| Some(start..start.checked_add(length)?))
            .filter(|range| range.end <= self.bytes.len());
        range.ok_or_else(|| self.truncated())
    }

    /// Fails for images without pixels and for more mipmap levels than the size allows.
    fn check_size(&self, width: u32, height: u32, level_count: u32) -> Result<(), AssetError> {
        if width == 0 || height == 0 {
            return Err(self.invalid("it has no pixels"));
        }
        let most = width.max(height).ilog2() + 1;
        if level_count > most {
            let message =
                format!("{level_count} mipmap levels are more than {width}x{height} pixels have");
            return Err(self.invalid(message));
        }
        Ok(())
    }
}

/// Bytes of a mipmap level. `None` if that overflows.
fn level_length(format: TextureFormat, (width, height): (u32, u32), level: u32) -> Option<usize> {
    let shrink = |size: u32| size.checked_shr(level).unwrap_or(0).max(1);
    format
        .block_size()
        .byte_length(shrink(width), shrink(height))
}

fn unsupported(kind: &str, what: impl std::fmt::Display) -> AssetError {
    AssetError::Unsupported(format!("{kind}s with {what} are not supported"))
}

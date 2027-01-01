// The choice of what to support is that of PixiJS v8.24.0 src/compressed-textures/ktx2. The reader follows the
// specification of KTX 2.0.

use std::ops::Range;

use rpixi_core::interface::{AlphaMode, AstcBlock, TextureFormat};

use super::{Container, Header, level_length, unsupported};
use crate::assets::{AssetError, LoadContext};

#[cfg(feature = "basis")]
mod basislz;

const KIND: &str = "KTX2 file";
const IDENTIFIER: [u8; 12] = *b"\xabKTX 20\xbb\r\n\x1a\n";
const LEVEL_INDEX: usize = 80;
const LEVEL_ENTRY_SIZE: usize = 24;

pub(super) enum Image {
    Native(Container),
    #[cfg(feature = "basis")]
    Basis((Container, Vec<Vec<u8>>)),
}

pub(super) async fn read(bytes: &[u8], _ctx: &LoadContext) -> Result<Image, AssetError> {
    let header = Header::new(KIND, bytes);
    if header.array(0)? != IDENTIFIER {
        return Err(header.invalid("it does not begin like one"));
    }
    let vk_format = header.u32(12)?;
    let (width, height) = (header.u32(20)?, header.u32(24)?.max(1));
    if header.u32(28)? > 1 {
        return Err(unsupported(KIND, "3D textures"));
    }
    if header.u32(32)? > 1 {
        return Err(unsupported(KIND, "arrays of textures"));
    }
    if header.u32(36)? != 1 {
        return Err(unsupported(KIND, "cube maps"));
    }
    // 0 asks for mipmaps to be generated.
    let level_count = header.u32(40)?.max(1);
    header.check_size(width, height, level_count)?;
    let scheme = header.u32(44)?;
    #[cfg(feature = "basis")]
    if vk_format == 0 && matches!(scheme, 0..=2) {
        let (image, source) = if scheme == 1 {
            basislz::parse(header, width, height, level_count, _ctx)?
        } else {
            uastc(header, width, height, level_count, scheme == 2, _ctx)?
        };
        if header.u32(16)? != 1
            || header.u32(24)? == 0
            || header.u32(28)? != 0
            || header.u32(32)? != 0
            || header.u32(40)? == 0
        {
            return Err(header.invalid("expected a single 2D Basis texture with explicit levels"));
        }
        return super::basis::read_ktx2(header, image, source, _ctx)
            .await
            .map(Image::Basis);
    }
    if vk_format == 0 || scheme == 1 {
        return Err(unsupported(KIND, "Basis Universal"));
    }
    if scheme != 0 {
        return Err(unsupported(
            KIND,
            format_args!("the supercompression {scheme}"),
        ));
    }
    let (format, lacks_alpha) = texture_format(vk_format)
        .ok_or_else(|| unsupported(KIND, format_args!("the Vulkan format {vk_format}")))?;

    // The index and metadata precede the images. The smallest image comes first in the file,
    // while the index starts with the largest one.
    let index_end = LEVEL_INDEX + level_count as usize * LEVEL_ENTRY_SIZE;
    let (alpha_mode, data_start) = metadata(&header, index_end)?;
    let levels = levels(header, level_count, data_start, false, |level| {
        let length = level_length(format, (width, height), level)?;
        Some(if lacks_alpha { length / 4 * 3 } else { length })
    })?;
    Ok(Image::Native(Container {
        format,
        alpha_mode,
        width,
        height,
        levels,
        lacks_alpha,
    }))
}

// KTX 2.0 section 3.10.3 and the KHR_DF_MODEL_UASTC basic descriptor.
// Target choice from PixiJS v8.24.0 src/compressed-textures/ktx2/worker/ktx.worker.ts
// (MIT, see THIRD_PARTY_NOTICES.md).
#[cfg(feature = "basis")]
fn uastc<'a>(
    header: Header<'a>,
    width: u32,
    height: u32,
    count: u32,
    zstd: bool,
    ctx: &LoadContext,
) -> Result<(Container, super::basis::Source<'a>), AssetError> {
    let index_end = LEVEL_INDEX + count as usize * LEVEL_ENTRY_SIZE;
    let (alpha_mode, data_start) = metadata(&header, index_end)?;
    if header.u32(52)? != 44 || header.bytes[index_end + 12] != 166 {
        return Err(unsupported(
            KIND,
            "a Basis Universal format other than UASTC LDR",
        ));
    }
    // One basic descriptor of 40 bytes, one 128-bit color sample per 4 x 4 block.
    // Channels RGB, RGBA, RRR, RRRG and RG retain their encoded component layout.
    // Earlier KTX2 writers used zero instead of 16 bytes for supercompressed blocks.
    let plane_bytes = header.u64(index_end + 20)?;
    let dfd = &header.bytes[index_end..index_end + 44];
    if header.u32(index_end)? != 44
        || header.u32(index_end + 4)? != 0
        || dfd[8..12] != [2, 0, 40, 0]
        || !matches!(dfd[14], 1 | 2)
        || dfd[15] > 1
        || dfd[16..20] != [3, 3, 0, 0]
        || !(plane_bytes == 16 || zstd && plane_bytes == 0)
        || dfd[28..31] != [0, 0, 127]
        || !matches!(dfd[31], 0 | 3..=6)
        || header.u64(index_end + 32)? != 0
        || header.u32(index_end + 40)? != u32::MAX
    {
        return Err(header.invalid("inconsistent UASTC data format descriptor"));
    }
    let levels = levels(header, count, data_start, zstd, |level| {
        let columns = (width >> level).max(1).div_ceil(4) as usize;
        let rows = (height >> level).max(1).div_ceil(4) as usize;
        columns.checked_mul(rows)?.checked_mul(16)
    })?;
    if !zstd && levels.iter().any(|range| range.start % 16 != 0) {
        return Err(header.invalid("misaligned UASTC blocks"));
    }
    Ok((
        Container {
            format: super::basis::target(ctx),
            alpha_mode,
            width,
            height,
            levels,
            lacks_alpha: false,
        },
        super::basis::Source::Uastc { zstd },
    ))
}

fn levels(
    header: Header<'_>,
    level_count: u32,
    data_start: usize,
    zstd: bool,
    expected: impl Fn(u32) -> Option<usize>,
) -> Result<Vec<Range<usize>>, AssetError> {
    let mut end = header.bytes.len();
    let levels = (0..level_count).map(|level| {
        let entry = LEVEL_INDEX + level as usize * LEVEL_ENTRY_SIZE;
        let start = usize::try_from(header.u64(entry)?).ok();
        let declared = header.u64(entry + 8)?;
        let expanded = header.u64(entry + 16)?;
        if expected(level).map(|length| length as u64) != Some(expanded)
            || declared == 0
            || !zstd && declared != expanded
        {
            let message = format!("mipmap level {level} has the wrong length");
            return Err(header.invalid(message));
        }
        let range = header.level(start, usize::try_from(declared).ok())?;
        if range.start < data_start || range.end > end {
            return Err(header.invalid(format!("mipmap level {level} overlaps other data")));
        }
        end = range.start;
        Ok(range)
    });
    levels.collect()
}

/// Validate the data format descriptor and the optional key/value data before reading the alpha flag.
fn metadata(header: &Header<'_>, index_end: usize) -> Result<(AlphaMode, usize), AssetError> {
    let descriptor = header.level(
        Some(header.u32(48)? as usize),
        Some(header.u32(52)? as usize),
    )?;
    if descriptor.start != index_end || descriptor.len() < 28 {
        return Err(header.invalid("invalid data format descriptor"));
    }
    let mut end = descriptor.end;
    let offset = header.u32(56)? as usize;
    let length = header.u32(60)? as usize;
    if offset != 0 || length != 0 {
        let entries = header.level(Some(offset), Some(length))?;
        if entries.start < end || entries.is_empty() {
            return Err(header.invalid("invalid key/value data"));
        }
        end = entries.end;
    }
    if header.u32(44)? != 1 && (header.u64(64)? != 0 || header.u64(72)? != 0) {
        return Err(header.invalid("unexpected supercompression global data"));
    }
    let model = header.u32(descriptor.start + 12)?;
    let [_, _, _, flags] = model.to_le_bytes();
    let alpha_mode = if flags & 1 == 0 {
        AlphaMode::Straight
    } else {
        AlphaMode::Premultiplied
    };
    Ok((alpha_mode, end))
}

/// By `VkFormat`, and whether the file has no alpha to go with it.
fn texture_format(format: u32) -> Option<(TextureFormat, bool)> {
    let known = match format {
        9 => TextureFormat::R8Unorm,
        16 => TextureFormat::Rg8Unorm,
        23 => return Some((TextureFormat::Rgba8Unorm, true)),
        29 => return Some((TextureFormat::Rgba8UnormSrgb, true)),
        37 => TextureFormat::Rgba8Unorm,
        38 => TextureFormat::Rgba8Snorm,
        43 => TextureFormat::Rgba8UnormSrgb,
        44 => TextureFormat::Bgra8Unorm,
        50 => TextureFormat::Bgra8UnormSrgb,
        64 => TextureFormat::Rgb10a2Unorm,
        76 => TextureFormat::R16Float,
        83 => TextureFormat::Rg16Float,
        97 => TextureFormat::Rgba16Float,
        100 => TextureFormat::R32Float,
        103 => TextureFormat::Rg32Float,
        109 => TextureFormat::Rgba32Float,
        // RGB without and with alpha
        131 | 133 => TextureFormat::Bc1RgbaUnorm,
        132 | 134 => TextureFormat::Bc1RgbaUnormSrgb,
        135 => TextureFormat::Bc2RgbaUnorm,
        136 => TextureFormat::Bc2RgbaUnormSrgb,
        137 => TextureFormat::Bc3RgbaUnorm,
        138 => TextureFormat::Bc3RgbaUnormSrgb,
        139 => TextureFormat::Bc4RUnorm,
        140 => TextureFormat::Bc4RSnorm,
        141 => TextureFormat::Bc5RgUnorm,
        142 => TextureFormat::Bc5RgSnorm,
        143 => TextureFormat::Bc6hRgbUfloat,
        144 => TextureFormat::Bc6hRgbFloat,
        145 => TextureFormat::Bc7RgbaUnorm,
        146 => TextureFormat::Bc7RgbaUnormSrgb,
        147 => TextureFormat::Etc2Rgb8Unorm,
        148 => TextureFormat::Etc2Rgb8UnormSrgb,
        149 => TextureFormat::Etc2Rgb8A1Unorm,
        150 => TextureFormat::Etc2Rgb8A1UnormSrgb,
        151 => TextureFormat::Etc2Rgba8Unorm,
        152 => TextureFormat::Etc2Rgba8UnormSrgb,
        153 => TextureFormat::EacR11Unorm,
        154 => TextureFormat::EacR11Snorm,
        155 => TextureFormat::EacRg11Unorm,
        156 => TextureFormat::EacRg11Snorm,
        157..=184 => TextureFormat::Astc {
            block: *AstcBlock::ALL.get((format - 157) as usize / 2)?,
            srgb: format.is_multiple_of(2),
        },
        _ => return None,
    };
    Some((known, false))
}

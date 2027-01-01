// The choice of what to support is that of PixiJS v8.24.0 src/compressed-textures/ktx2. The reader follows the
// specification of KTX 2.0.

use rpixi_core::interface::{AlphaMode, AstcBlock, TextureFormat};

use super::{Container, Header, level_length, unsupported};
use crate::assets::AssetError;

const KIND: &str = "KTX2 file";
const IDENTIFIER: [u8; 12] = *b"\xabKTX 20\xbb\r\n\x1a\n";
const LEVEL_INDEX: usize = 80;
const LEVEL_ENTRY_SIZE: usize = 24;

pub fn read(bytes: &[u8]) -> Result<Container, AssetError> {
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
    let mut end = bytes.len();
    let levels = (0..level_count).map(|level| {
        let entry = LEVEL_INDEX + level as usize * LEVEL_ENTRY_SIZE;
        let start = usize::try_from(header.u64(entry)?).ok();
        let mut length = level_length(format, (width, height), level);
        if lacks_alpha {
            length = length.map(|length| length / 4 * 3);
        }
        let declared = header.u64(entry + 8)?;
        if length.map(|length| length as u64) != Some(declared)
            || declared != header.u64(entry + 16)?
        {
            let message = format!("mipmap level {level} has the wrong length");
            return Err(header.invalid(message));
        }
        let range = header.level(start, length)?;
        if range.start < data_start || range.end > end {
            return Err(header.invalid(format!("mipmap level {level} overlaps other data")));
        }
        end = range.start;
        Ok(range)
    });
    Ok(Container {
        format,
        alpha_mode,
        width,
        height,
        levels: levels.collect::<Result<_, _>>()?,
        lacks_alpha,
    })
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
    if header.u64(64)? != 0 || header.u64(72)? != 0 {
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

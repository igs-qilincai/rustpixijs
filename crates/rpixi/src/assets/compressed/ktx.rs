// Ported from PixiJS v8.24.0 src/compressed-textures/ktx/parseKTX.ts and ktx2/const.ts (MIT, see
// THIRD_PARTY_NOTICES.md).

use rpixi_core::interface::{AlphaMode, AstcBlock, TextureFormat};

use super::{Container, Header, level_length, unsupported};
use crate::assets::AssetError;

const KIND: &str = "KTX file";
const IDENTIFIER: [u8; 12] = *b"\xabKTX 11\xbb\r\n\x1a\n";
const HEADER_SIZE: usize = 64;
const SWAPPED_ENDIANNESS: u32 = 0x0102_0304;

pub fn read(bytes: &[u8]) -> Result<Container, AssetError> {
    let mut header = Header::new(KIND, bytes);
    if header.array(0)? != IDENTIFIER {
        return Err(header.invalid("it does not begin like one"));
    }
    header.is_big_endian = match header.u32(12)? {
        0x0403_0201 => false,
        SWAPPED_ENDIANNESS => true,
        _ => return Err(header.invalid("invalid endianness")),
    };
    let (gl_type, type_size) = (header.u32(16)?, header.u32(20)?);
    let (gl_format, internal_format) = (header.u32(24)?, header.u32(28)?);
    let (width, height) = (header.u32(36)?, header.u32(40)?.max(1));
    if header.u32(44)? > 1 {
        return Err(unsupported(KIND, "3D textures"));
    }
    if header.u32(48)? > 1 {
        return Err(unsupported(KIND, "arrays of textures"));
    }
    if header.u32(52)? != 1 {
        return Err(unsupported(KIND, "cube maps"));
    }
    // 0 asks for mipmaps to be generated.
    let level_count = header.u32(56)?.max(1);
    header.check_size(width, height, level_count)?;
    let format = match gl_type {
        0 => compressed_format(internal_format),
        _ => uncompressed_format(internal_format, gl_format, gl_type),
    };
    let format = format.ok_or_else(|| {
        let what =
            format_args!("the format {internal_format:#x} of {gl_format:#x} and {gl_type:#x}");
        unsupported(KIND, what)
    })?;
    if header.is_big_endian && type_size > 1 {
        return Err(unsupported(KIND, "pixels in big-endian order"));
    }

    let mut levels = Vec::with_capacity(level_count as usize);
    let mut at = (header.u32(60)? as usize).checked_add(HEADER_SIZE);
    for level in 0..level_count {
        let size_at = at.ok_or_else(|| header.truncated())?;
        let size = header.u32(size_at)? as usize;
        // The size in the file can include padding.
        let length = level_length(format, (width, height), level);
        let Some(length) = length.filter(|&length| length <= size) else {
            return Err(header.invalid(format!("mipmap level {level} is too short")));
        };
        let range = header.level(size_at.checked_add(4), Some(size))?;
        at = range.end.checked_next_multiple_of(4);
        levels.push(range.start..range.start + length);
    }
    Ok(Container {
        format,
        alpha_mode: AlphaMode::Straight,
        width,
        height,
        levels,
        lacks_alpha: false,
    })
}

/// By the internal format of OpenGL.
fn compressed_format(format: u32) -> Option<TextureFormat> {
    Some(match format {
        // RGB without and with alpha
        0x83f0 | 0x83f1 => TextureFormat::Bc1RgbaUnorm,
        0x83f2 => TextureFormat::Bc2RgbaUnorm,
        0x83f3 => TextureFormat::Bc3RgbaUnorm,
        0x8c4c | 0x8c4d => TextureFormat::Bc1RgbaUnormSrgb,
        0x8c4e => TextureFormat::Bc2RgbaUnormSrgb,
        0x8c4f => TextureFormat::Bc3RgbaUnormSrgb,
        0x8dbb => TextureFormat::Bc4RUnorm,
        0x8dbc => TextureFormat::Bc4RSnorm,
        0x8dbd => TextureFormat::Bc5RgUnorm,
        0x8dbe => TextureFormat::Bc5RgSnorm,
        0x8e8c => TextureFormat::Bc7RgbaUnorm,
        0x8e8d => TextureFormat::Bc7RgbaUnormSrgb,
        0x8e8e => TextureFormat::Bc6hRgbFloat,
        0x8e8f => TextureFormat::Bc6hRgbUfloat,
        0x9270 => TextureFormat::EacR11Unorm,
        0x9271 => TextureFormat::EacR11Snorm,
        0x9272 => TextureFormat::EacRg11Unorm,
        0x9273 => TextureFormat::EacRg11Snorm,
        0x9274 => TextureFormat::Etc2Rgb8Unorm,
        0x9275 => TextureFormat::Etc2Rgb8UnormSrgb,
        0x9276 => TextureFormat::Etc2Rgb8A1Unorm,
        0x9277 => TextureFormat::Etc2Rgb8A1UnormSrgb,
        0x9278 => TextureFormat::Etc2Rgba8Unorm,
        0x9279 => TextureFormat::Etc2Rgba8UnormSrgb,
        0x93b0..=0x93bd => astc(format - 0x93b0, false)?,
        0x93d0..=0x93dd => astc(format - 0x93d0, true)?,
        _ => return None,
    })
}

fn astc(index: u32, srgb: bool) -> Option<TextureFormat> {
    let block = *AstcBlock::ALL.get(index as usize)?;
    Some(TextureFormat::Astc { block, srgb })
}

/// By the internal format, format and type of OpenGL. Only pixels of 4, 8 and 16 bytes, because rows of others can have
/// padding.
const fn uncompressed_format(internal: u32, format: u32, kind: u32) -> Option<TextureFormat> {
    const BYTE: u32 = 0x1401;
    const SIGNED_BYTE: u32 = 0x1400;
    const FLOAT: u32 = 0x1406;
    const HALF_FLOAT: u32 = 0x140b;
    const PACKED_10_10_10_2: u32 = 0x8368;
    const RGBA: u32 = 0x1908;
    const BGRA: u32 = 0x80e1;
    Some(match (internal, format, kind) {
        (RGBA | 0x8058, RGBA, BYTE) => TextureFormat::Rgba8Unorm,
        (RGBA | 0x8058, BGRA, BYTE) => TextureFormat::Bgra8Unorm,
        (0x8c43, RGBA, BYTE) => TextureFormat::Rgba8UnormSrgb,
        (0x8c43, BGRA, BYTE) => TextureFormat::Bgra8UnormSrgb,
        (0x8f97, RGBA, SIGNED_BYTE) => TextureFormat::Rgba8Snorm,
        (0x8059, RGBA, PACKED_10_10_10_2) => TextureFormat::Rgb10a2Unorm,
        (0x881a, RGBA, HALF_FLOAT) => TextureFormat::Rgba16Float,
        (0x8814, RGBA, FLOAT) => TextureFormat::Rgba32Float,
        _ => return None,
    })
}

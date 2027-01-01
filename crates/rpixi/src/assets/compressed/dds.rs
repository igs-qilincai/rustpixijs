// Ported from PixiJS v8.24.0 src/compressed-textures/dds/parseDDS.ts and const.ts (MIT, see THIRD_PARTY_NOTICES.md).

use rpixi_core::interface::{AlphaMode, TextureFormat};

use super::{Container, Header, level_length, unsupported};
use crate::assets::AssetError;

const KIND: &str = "DDS file";
/// With the magic number.
const HEADER_SIZE: usize = 128;
/// Follows the header if the format is `DX10`.
const DX10_HEADER_SIZE: usize = 20;

// Flags of the pixel format
const FOUR_CC: u32 = 0x4;
const RGB: u32 = 0x40;

const DDSD_DEPTH: u32 = 0x80_0000;
const CAPS2_CUBE_AND_FACES: u32 = 0xfe00;
const CAPS2_VOLUME: u32 = 0x20_0000;

const DX10_CUBE: u32 = 0x4;
const TEXTURE_1D: u32 = 2;
const TEXTURE_2D: u32 = 3;
const TEXTURE_3D: u32 = 4;
const ALPHA_MODE: u32 = 0x7;
const PREMULTIPLIED: u32 = 2;

pub fn read(bytes: &[u8]) -> Result<Container, AssetError> {
    let header = Header::new(KIND, bytes);
    if header.array(0)? != *b"DDS " {
        return Err(header.invalid("it does not begin like one"));
    }
    if header.u32(4)? != 124 || header.u32(76)? != 32 {
        return Err(header.invalid("the header has the wrong size"));
    }
    let caps2 = header.u32(112)?;
    if caps2 & CAPS2_CUBE_AND_FACES != 0 {
        return Err(unsupported(KIND, "cube maps"));
    }
    if caps2 & CAPS2_VOLUME != 0 || header.u32(8)? & DDSD_DEPTH != 0 || header.u32(24)? > 1 {
        return Err(unsupported(KIND, "3D textures"));
    }
    let (height, width) = (header.u32(12)?, header.u32(16)?);
    let level_count = header.u32(28)?.max(1);
    header.check_size(width, height, level_count)?;

    let mut data = HEADER_SIZE;
    let flags = header.u32(80)?;
    let four_cc = header.array(84)?;
    // PixiJS takes all of them for straight.
    let mut is_premultiplied = false;
    let format = if flags & FOUR_CC != 0 {
        if four_cc == *b"DX10" {
            data += DX10_HEADER_SIZE;
            match header.u32(HEADER_SIZE + 4)? {
                TEXTURE_1D if height == 1 => {}
                TEXTURE_2D => {}
                TEXTURE_3D => return Err(unsupported(KIND, "3D textures")),
                _ => return Err(header.invalid("invalid texture dimension")),
            }
            if header.u32(HEADER_SIZE + 8)? & DX10_CUBE != 0 {
                return Err(unsupported(KIND, "cube maps"));
            }
            match header.u32(HEADER_SIZE + 12)? {
                0 => return Err(header.invalid("the array size is zero")),
                1 => {}
                _ => return Err(unsupported(KIND, "arrays of textures")),
            }
            is_premultiplied = header.u32(HEADER_SIZE + 16)? & ALPHA_MODE == PREMULTIPLIED;
            let format = header.u32(HEADER_SIZE)?;
            dxgi_format(format)
                .ok_or_else(|| unsupported(KIND, format_args!("the DXGI format {format}")))?
        } else {
            is_premultiplied = matches!(&four_cc, b"DXT2" | b"DXT4");
            four_cc_format(four_cc).ok_or_else(|| {
                let name = four_cc.escape_ascii();
                unsupported(KIND, format_args!("the format {name}"))
            })?
        }
    } else if flags & RGB != 0 {
        let bits = header.u32(88)?;
        let masks = [
            header.u32(92)?,
            header.u32(96)?,
            header.u32(100)?,
            header.u32(104)?,
        ];
        uncompressed_format(bits, masks).ok_or_else(|| {
            let what = format_args!("{bits} bits per pixel and the masks {masks:x?}");
            unsupported(KIND, what)
        })?
    } else {
        return Err(unsupported(KIND, "anything but colors"));
    };

    let mut levels = Vec::with_capacity(level_count as usize);
    for level in 0..level_count {
        let length = level_length(format, (width, height), level);
        let range = header.level(Some(data), length)?;
        data = range.end;
        levels.push(range);
    }
    Ok(Container {
        format,
        alpha_mode: if is_premultiplied {
            AlphaMode::Premultiplied
        } else {
            AlphaMode::Straight
        },
        width,
        height,
        levels,
        lacks_alpha: false,
    })
}

const fn four_cc_format(four_cc: [u8; 4]) -> Option<TextureFormat> {
    Some(match &four_cc {
        b"DXT1" => TextureFormat::Bc1RgbaUnorm,
        b"DXT2" | b"DXT3" => TextureFormat::Bc2RgbaUnorm,
        b"DXT4" | b"DXT5" => TextureFormat::Bc3RgbaUnorm,
        b"ATI1" | b"BC4U" => TextureFormat::Bc4RUnorm,
        b"BC4S" => TextureFormat::Bc4RSnorm,
        b"ATI2" | b"BC5U" => TextureFormat::Bc5RgUnorm,
        b"BC5S" => TextureFormat::Bc5RgSnorm,
        // Numbers of `D3DFORMAT`
        [111, 0, 0, 0] => TextureFormat::R16Float,
        [112, 0, 0, 0] => TextureFormat::Rg16Float,
        [113, 0, 0, 0] => TextureFormat::Rgba16Float,
        [114, 0, 0, 0] => TextureFormat::R32Float,
        [115, 0, 0, 0] => TextureFormat::Rg32Float,
        [116, 0, 0, 0] => TextureFormat::Rgba32Float,
        _ => return None,
    })
}

const fn dxgi_format(format: u32) -> Option<TextureFormat> {
    Some(match format {
        2 => TextureFormat::Rgba32Float,
        10 => TextureFormat::Rgba16Float,
        16 => TextureFormat::Rg32Float,
        24 => TextureFormat::Rgb10a2Unorm,
        28 => TextureFormat::Rgba8Unorm,
        29 => TextureFormat::Rgba8UnormSrgb,
        31 => TextureFormat::Rgba8Snorm,
        34 => TextureFormat::Rg16Float,
        41 => TextureFormat::R32Float,
        49 => TextureFormat::Rg8Unorm,
        54 => TextureFormat::R16Float,
        61 => TextureFormat::R8Unorm,
        70 | 71 => TextureFormat::Bc1RgbaUnorm,
        72 => TextureFormat::Bc1RgbaUnormSrgb,
        73 | 74 => TextureFormat::Bc2RgbaUnorm,
        75 => TextureFormat::Bc2RgbaUnormSrgb,
        76 | 77 => TextureFormat::Bc3RgbaUnorm,
        78 => TextureFormat::Bc3RgbaUnormSrgb,
        79 | 80 => TextureFormat::Bc4RUnorm,
        81 => TextureFormat::Bc4RSnorm,
        82 | 83 => TextureFormat::Bc5RgUnorm,
        84 => TextureFormat::Bc5RgSnorm,
        87 => TextureFormat::Bgra8Unorm,
        91 => TextureFormat::Bgra8UnormSrgb,
        94 | 95 => TextureFormat::Bc6hRgbUfloat,
        96 => TextureFormat::Bc6hRgbFloat,
        97 | 98 => TextureFormat::Bc7RgbaUnorm,
        99 => TextureFormat::Bc7RgbaUnormSrgb,
        _ => return None,
    })
}

/// By the bits of red, green, blue and alpha.
const fn uncompressed_format(bits: u32, masks: [u32; 4]) -> Option<TextureFormat> {
    Some(match (bits, masks) {
        (32, [0xff, 0xff00, 0xff_0000, 0xff00_0000]) => TextureFormat::Rgba8Unorm,
        (32, [0xff_0000, 0xff00, 0xff, 0xff00_0000]) => TextureFormat::Bgra8Unorm,
        // Common tools have red and blue the wrong way round here.
        (32, [0x3ff0_0000, 0xf_fc00, 0x3ff, 0xc000_0000]) => TextureFormat::Rgb10a2Unorm,
        (32, [0xffff_ffff, 0, 0, 0]) => TextureFormat::R32Float,
        (16, [0xff, 0, 0, 0xff00]) => TextureFormat::Rg8Unorm,
        (8, [0xff, 0, 0, 0]) => TextureFormat::R8Unorm,
        _ => return None,
    })
}

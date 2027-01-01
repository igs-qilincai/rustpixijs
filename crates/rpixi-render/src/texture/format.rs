//! Texture formats and how their pixels are premultiplied.

use rpixi_core::interface::{AstcBlock, TextureFormat};

/// `None` for formats this renderer does not know.
pub fn gpu_format(format: TextureFormat) -> Option<wgpu::TextureFormat> {
    Some(match format {
        TextureFormat::R8Unorm => wgpu::TextureFormat::R8Unorm,
        TextureFormat::Rg8Unorm => wgpu::TextureFormat::Rg8Unorm,
        TextureFormat::Rgba8Unorm => wgpu::TextureFormat::Rgba8Unorm,
        TextureFormat::Rgba8UnormSrgb => wgpu::TextureFormat::Rgba8UnormSrgb,
        TextureFormat::Bgra8Unorm => wgpu::TextureFormat::Bgra8Unorm,
        TextureFormat::Bgra8UnormSrgb => wgpu::TextureFormat::Bgra8UnormSrgb,
        TextureFormat::R16Float => wgpu::TextureFormat::R16Float,
        TextureFormat::Rg16Float => wgpu::TextureFormat::Rg16Float,
        TextureFormat::Rgba16Float => wgpu::TextureFormat::Rgba16Float,
        TextureFormat::R32Float => wgpu::TextureFormat::R32Float,
        TextureFormat::Rg32Float => wgpu::TextureFormat::Rg32Float,
        TextureFormat::Rgba32Float => wgpu::TextureFormat::Rgba32Float,
        TextureFormat::Rgba8Snorm => wgpu::TextureFormat::Rgba8Snorm,
        TextureFormat::Rg11b10Ufloat => wgpu::TextureFormat::Rg11b10Ufloat,
        TextureFormat::Depth24PlusStencil8 => wgpu::TextureFormat::Depth24PlusStencil8,
        TextureFormat::R8Uint => wgpu::TextureFormat::R8Uint,
        TextureFormat::R8Sint => wgpu::TextureFormat::R8Sint,
        TextureFormat::Rg8Uint => wgpu::TextureFormat::Rg8Uint,
        TextureFormat::Rg8Sint => wgpu::TextureFormat::Rg8Sint,
        TextureFormat::Rgba8Uint => wgpu::TextureFormat::Rgba8Uint,
        TextureFormat::Rgba8Sint => wgpu::TextureFormat::Rgba8Sint,
        TextureFormat::R16Uint => wgpu::TextureFormat::R16Uint,
        TextureFormat::R16Sint => wgpu::TextureFormat::R16Sint,
        TextureFormat::Rg16Uint => wgpu::TextureFormat::Rg16Uint,
        TextureFormat::Rg16Sint => wgpu::TextureFormat::Rg16Sint,
        TextureFormat::Rgba16Uint => wgpu::TextureFormat::Rgba16Uint,
        TextureFormat::Rgba16Sint => wgpu::TextureFormat::Rgba16Sint,
        TextureFormat::R32Uint => wgpu::TextureFormat::R32Uint,
        TextureFormat::R32Sint => wgpu::TextureFormat::R32Sint,
        TextureFormat::Rg32Uint => wgpu::TextureFormat::Rg32Uint,
        TextureFormat::Rg32Sint => wgpu::TextureFormat::Rg32Sint,
        TextureFormat::Rgba32Uint => wgpu::TextureFormat::Rgba32Uint,
        TextureFormat::Rgba32Sint => wgpu::TextureFormat::Rgba32Sint,
        TextureFormat::Rgb10a2Unorm => wgpu::TextureFormat::Rgb10a2Unorm,
        TextureFormat::Bc1RgbaUnorm => wgpu::TextureFormat::Bc1RgbaUnorm,
        TextureFormat::Bc1RgbaUnormSrgb => wgpu::TextureFormat::Bc1RgbaUnormSrgb,
        TextureFormat::Bc2RgbaUnorm => wgpu::TextureFormat::Bc2RgbaUnorm,
        TextureFormat::Bc2RgbaUnormSrgb => wgpu::TextureFormat::Bc2RgbaUnormSrgb,
        TextureFormat::Bc3RgbaUnorm => wgpu::TextureFormat::Bc3RgbaUnorm,
        TextureFormat::Bc3RgbaUnormSrgb => wgpu::TextureFormat::Bc3RgbaUnormSrgb,
        TextureFormat::Bc4RUnorm => wgpu::TextureFormat::Bc4RUnorm,
        TextureFormat::Bc4RSnorm => wgpu::TextureFormat::Bc4RSnorm,
        TextureFormat::Bc5RgUnorm => wgpu::TextureFormat::Bc5RgUnorm,
        TextureFormat::Bc5RgSnorm => wgpu::TextureFormat::Bc5RgSnorm,
        TextureFormat::Bc6hRgbUfloat => wgpu::TextureFormat::Bc6hRgbUfloat,
        TextureFormat::Bc6hRgbFloat => wgpu::TextureFormat::Bc6hRgbFloat,
        TextureFormat::Bc7RgbaUnorm => wgpu::TextureFormat::Bc7RgbaUnorm,
        TextureFormat::Bc7RgbaUnormSrgb => wgpu::TextureFormat::Bc7RgbaUnormSrgb,
        TextureFormat::Etc2Rgb8Unorm => wgpu::TextureFormat::Etc2Rgb8Unorm,
        TextureFormat::Etc2Rgb8UnormSrgb => wgpu::TextureFormat::Etc2Rgb8UnormSrgb,
        TextureFormat::Etc2Rgb8A1Unorm => wgpu::TextureFormat::Etc2Rgb8A1Unorm,
        TextureFormat::Etc2Rgb8A1UnormSrgb => wgpu::TextureFormat::Etc2Rgb8A1UnormSrgb,
        TextureFormat::Etc2Rgba8Unorm => wgpu::TextureFormat::Etc2Rgba8Unorm,
        TextureFormat::Etc2Rgba8UnormSrgb => wgpu::TextureFormat::Etc2Rgba8UnormSrgb,
        TextureFormat::EacR11Unorm => wgpu::TextureFormat::EacR11Unorm,
        TextureFormat::EacR11Snorm => wgpu::TextureFormat::EacR11Snorm,
        TextureFormat::EacRg11Unorm => wgpu::TextureFormat::EacRg11Unorm,
        TextureFormat::EacRg11Snorm => wgpu::TextureFormat::EacRg11Snorm,
        TextureFormat::Astc { block, srgb } => wgpu::TextureFormat::Astc {
            block: astc_block(block),
            channel: if srgb {
                wgpu::AstcChannel::UnormSrgb
            } else {
                wgpu::AstcChannel::Unorm
            },
        },
        _ => return None,
    })
}

const fn astc_block(block: AstcBlock) -> wgpu::AstcBlock {
    match block {
        AstcBlock::B4x4 => wgpu::AstcBlock::B4x4,
        AstcBlock::B5x4 => wgpu::AstcBlock::B5x4,
        AstcBlock::B5x5 => wgpu::AstcBlock::B5x5,
        AstcBlock::B6x5 => wgpu::AstcBlock::B6x5,
        AstcBlock::B6x6 => wgpu::AstcBlock::B6x6,
        AstcBlock::B8x5 => wgpu::AstcBlock::B8x5,
        AstcBlock::B8x6 => wgpu::AstcBlock::B8x6,
        AstcBlock::B8x8 => wgpu::AstcBlock::B8x8,
        AstcBlock::B10x5 => wgpu::AstcBlock::B10x5,
        AstcBlock::B10x6 => wgpu::AstcBlock::B10x6,
        AstcBlock::B10x8 => wgpu::AstcBlock::B10x8,
        AstcBlock::B10x10 => wgpu::AstcBlock::B10x10,
        AstcBlock::B12x10 => wgpu::AstcBlock::B12x10,
        AstcBlock::B12x12 => wgpu::AstcBlock::B12x12,
    }
}

/// Whether pixels have an alpha that [`premultiply`] can multiply in.
pub(crate) const fn has_alpha(format: TextureFormat) -> bool {
    matches!(
        format,
        TextureFormat::Rgba8Unorm
            | TextureFormat::Rgba8UnormSrgb
            | TextureFormat::Bgra8Unorm
            | TextureFormat::Bgra8UnormSrgb
            | TextureFormat::Rgba8Snorm
            | TextureFormat::Rgb10a2Unorm
            | TextureFormat::Rgba16Float
            | TextureFormat::Rgba32Float
    )
}

/// Multiplies the colors of tightly packed pixels by their alpha.
pub(crate) fn premultiply(format: TextureFormat, pixels: &mut [u8]) {
    match format {
        TextureFormat::Rgba16Float => {
            for pixel in pixels.as_chunks_mut::<8>().0 {
                let [r, g, b, a] = bytemuck::cast::<[u8; 8], [[u8; 2]; 4]>(*pixel);
                let alpha = half_to_f32(u16::from_ne_bytes(a));
                let scale = |channel| {
                    f32_to_half(half_to_f32(u16::from_ne_bytes(channel)) * alpha).to_ne_bytes()
                };
                *pixel = bytemuck::cast([scale(r), scale(g), scale(b), a]);
            }
        }
        TextureFormat::Rgba32Float => {
            for pixel in pixels.as_chunks_mut::<16>().0 {
                let [r, g, b, a] = bytemuck::cast::<[u8; 16], [[u8; 4]; 4]>(*pixel);
                let alpha = f32::from_ne_bytes(a);
                let scale = |channel| (f32::from_ne_bytes(channel) * alpha).to_ne_bytes();
                *pixel = bytemuck::cast([scale(r), scale(g), scale(b), a]);
            }
        }
        TextureFormat::Rgba8Snorm => {
            for [r, g, b, a] in pixels.as_chunks_mut::<4>().0 {
                // -128 means -1 like -127, and a negative alpha does not exist.
                let alpha = f32::from(a.cast_signed().max(0)) / 127.0;
                for channel in [r, g, b] {
                    let value = f32::from(channel.cast_signed().max(-127));
                    *channel = ((value * alpha).round() as i8).cast_unsigned();
                }
            }
        }
        TextureFormat::Rgb10a2Unorm => {
            for pixel in pixels.as_chunks_mut::<4>().0 {
                let bits = u32::from_le_bytes(*pixel);
                let alpha = bits >> 30;
                let scale = |shift: u32| (((bits >> shift & 0x3ff) * alpha + 1) / 3) << shift;
                *pixel = (alpha << 30 | scale(20) | scale(10) | scale(0)).to_le_bytes();
            }
        }
        _ if has_alpha(format) => {
            for [r, g, b, a] in pixels.as_chunks_mut::<4>().0 {
                let alpha = u32::from(*a);
                if alpha != 255 {
                    for channel in [r, g, b] {
                        *channel = ((u32::from(*channel) * alpha + 127) / 255) as u8;
                    }
                }
            }
        }
        _ => {}
    }
}

fn half_to_f32(half: u16) -> f32 {
    let sign = if half & 0x8000 == 0 { 1.0 } else { -1.0 };
    let exponent = (half >> 10) & 0x1f;
    let fraction = f32::from(half & 0x3ff);
    sign * match exponent {
        0 => fraction * 2.0_f32.powi(-24),
        31 if fraction == 0.0 => f32::INFINITY,
        31 => f32::NAN,
        _ => (1.0 + fraction / 1024.0) * 2.0_f32.powi(i32::from(exponent) - 15),
    }
}

/// Rounds towards zero.
fn f32_to_half(value: f32) -> u16 {
    let bits = value.to_bits();
    let sign = ((bits >> 16) & 0x8000) as u16;
    let magnitude = value.abs();
    sign | if value.is_nan() {
        0x7e00
    } else if magnitude >= 65536.0 {
        0x7c00
    } else if magnitude < 2.0_f32.powi(-14) {
        (magnitude * 2.0_f32.powi(24)) as u16
    } else {
        (((bits & 0x7fff_ffff) >> 13) - (112 << 10)) as u16
    }
}

#[cfg(test)]
mod tests {
    use rpixi_core::interface::TextureCompression;

    use super::*;

    #[test]
    fn colors_are_multiplied_by_alpha() {
        let mut pixels = [255, 128, 3, 128, 9, 9, 9, 0, 7, 8, 9, 255];
        premultiply(TextureFormat::Rgba8Unorm, &mut pixels);
        assert_eq!(pixels, [128, 64, 2, 128, 0, 0, 0, 0, 7, 8, 9, 255]);

        let mut pixels = bytemuck::cast::<[f32; 4], [u8; 16]>([1.0, 0.5, 4.0, 0.5]);
        premultiply(TextureFormat::Rgba32Float, &mut pixels);
        assert_eq!(bytemuck::cast::<_, [f32; 4]>(pixels), [0.5, 0.25, 2.0, 0.5]);

        let half = [1.0, 0.5, 4.0, 0.5].map(f32_to_half);
        let mut pixels = bytemuck::cast::<[u16; 4], [u8; 8]>(half);
        premultiply(TextureFormat::Rgba16Float, &mut pixels);
        let result = bytemuck::cast::<_, [u16; 4]>(pixels).map(half_to_f32);
        assert_eq!(result, [0.5, 0.25, 2.0, 0.5]);

        let mut pixels = [200, 100];
        premultiply(TextureFormat::Rg8Unorm, &mut pixels);
        assert_eq!(pixels, [200, 100]);

        let mut pixels = [127, -127, 3, 64, 9, 9, 9, -5].map(i8::cast_unsigned);
        premultiply(TextureFormat::Rgba8Snorm, &mut pixels);
        let expected = [64, -64, 2, 64, 0, 0, 0, -5].map(i8::cast_unsigned);
        assert_eq!(pixels, expected);

        for (alpha, expected) in [(0, [0, 0, 0]), (1, [341, 171, 1]), (3, [1023, 512, 3])] {
            let pack = |[r, g, b]: [u32; 3]| (alpha << 30 | b << 20 | g << 10 | r).to_le_bytes();
            let mut pixels = pack([1023, 512, 3]);
            premultiply(TextureFormat::Rgb10a2Unorm, &mut pixels);
            assert_eq!(pixels, pack(expected));
        }
    }

    #[test]
    fn integer_and_packed_float_texels_keep_all_their_bits() {
        use TextureFormat as F;
        use wgpu::TextureSampleType::{Float, Sint, Uint};
        for (format, sample) in [
            (F::Rg11b10Ufloat, Float { filterable: true }),
            (F::R8Uint, Uint),
            (F::R8Sint, Sint),
            (F::Rg8Uint, Uint),
            (F::Rg8Sint, Sint),
            (F::Rgba8Uint, Uint),
            (F::Rgba8Sint, Sint),
            (F::R16Uint, Uint),
            (F::R16Sint, Sint),
            (F::Rg16Uint, Uint),
            (F::Rg16Sint, Sint),
            (F::Rgba16Uint, Uint),
            (F::Rgba16Sint, Sint),
            (F::R32Uint, Uint),
            (F::R32Sint, Sint),
            (F::Rg32Uint, Uint),
            (F::Rg32Sint, Sint),
            (F::Rgba32Uint, Uint),
            (F::Rgba32Sint, Sint),
        ] {
            let gpu = gpu_format(format).unwrap();
            assert_eq!(format!("{gpu:?}"), format!("{format:?}"));
            let block = format.block_size();
            assert_eq!((block.width, block.height), (1, 1));
            assert_eq!(
                block.byte_length(5, 3),
                Some(15 * gpu.block_copy_size(None).unwrap() as usize)
            );
            assert_eq!(format.compression(), None);
            assert_eq!(gpu.sample_type(None, None), Some(sample));
            assert!(!has_alpha(format));
            let original = [0xfe, 0x67, 0xff, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12];
            let mut data = original;
            premultiply(format, &mut data);
            assert_eq!(data, original);
        }
    }

    #[test]
    fn compressed_formats_mean_the_same_for_the_gpu() {
        use TextureFormat as F;
        let astc = AstcBlock::ALL
            .into_iter()
            .flat_map(|block| [false, true].map(|srgb| F::Astc { block, srgb }));
        let others = [
            F::Bc1RgbaUnorm,
            F::Bc1RgbaUnormSrgb,
            F::Bc2RgbaUnorm,
            F::Bc2RgbaUnormSrgb,
            F::Bc3RgbaUnorm,
            F::Bc3RgbaUnormSrgb,
            F::Bc4RUnorm,
            F::Bc4RSnorm,
            F::Bc5RgUnorm,
            F::Bc5RgSnorm,
            F::Bc6hRgbUfloat,
            F::Bc6hRgbFloat,
            F::Bc7RgbaUnorm,
            F::Bc7RgbaUnormSrgb,
            F::Etc2Rgb8Unorm,
            F::Etc2Rgb8UnormSrgb,
            F::Etc2Rgb8A1Unorm,
            F::Etc2Rgb8A1UnormSrgb,
            F::Etc2Rgba8Unorm,
            F::Etc2Rgba8UnormSrgb,
            F::EacR11Unorm,
            F::EacR11Snorm,
            F::EacRg11Unorm,
            F::EacRg11Snorm,
            F::Rgba8Snorm,
            F::Rgb10a2Unorm,
        ];
        for format in others.into_iter().chain(astc) {
            let gpu = gpu_format(format).unwrap();
            let block = format.block_size();
            assert_eq!(gpu.block_dimensions(), (block.width, block.height));
            assert_eq!(gpu.block_copy_size(None), Some(block.bytes as u32));
            let feature = match format.compression() {
                Some(TextureCompression::Bc) => wgpu::Features::TEXTURE_COMPRESSION_BC,
                Some(TextureCompression::Etc2) => wgpu::Features::TEXTURE_COMPRESSION_ETC2,
                Some(TextureCompression::Astc) => wgpu::Features::TEXTURE_COMPRESSION_ASTC,
                _ => wgpu::Features::empty(),
            };
            assert_eq!(gpu.required_features(), feature);
            match (format, gpu) {
                (F::Astc { block, srgb }, wgpu::TextureFormat::Astc { channel, .. }) => {
                    assert_eq!(channel == wgpu::AstcChannel::UnormSrgb, srgb, "{block:?}");
                }
                // `Bc1RgbaUnormSrgb` in both, for example.
                _ => assert_eq!(format!("{gpu:?}"), format!("{format:?}")),
            }
        }
    }

    #[test]
    fn half_floats_survive_the_conversion() {
        for half in 0..=u16::MAX {
            let value = half_to_f32(half);
            if value.is_nan() {
                assert!(half_to_f32(f32_to_half(value)).is_nan());
            } else {
                assert_eq!(f32_to_half(value), half);
            }
        }
        assert_eq!(f32_to_half(1e9), 0x7c00);
    }
}

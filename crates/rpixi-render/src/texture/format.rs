//! Texture formats and how their pixels are premultiplied.

use rpixi_core::interface::TextureFormat;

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
        _ => return None,
    })
}

pub(crate) const fn has_alpha(format: TextureFormat) -> bool {
    !matches!(
        format,
        TextureFormat::R8Unorm
            | TextureFormat::Rg8Unorm
            | TextureFormat::R16Float
            | TextureFormat::Rg16Float
            | TextureFormat::R32Float
            | TextureFormat::Rg32Float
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

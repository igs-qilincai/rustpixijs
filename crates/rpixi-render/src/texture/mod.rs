//! Texture sources, views and GPU uploads.

use crate::gpu::Gpu;

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
#[non_exhaustive]
pub enum TextureError {
    #[error("texture size {width}x{height} is not between 1 and {max}")]
    Size { width: u32, height: u32, max: u32 },
    #[error("{expected} bytes of RGBA8 data expected, got {actual}")]
    DataLength { expected: usize, actual: usize },
}

/// Checks a texture size and returns the byte length of its RGBA8 data.
pub(crate) fn check_size(gpu: &Gpu, width: u32, height: u32) -> Result<usize, TextureError> {
    let max = gpu.device.limits().max_texture_dimension_2d;
    if !(1..=max).contains(&width) || !(1..=max).contains(&height) {
        return Err(TextureError::Size { width, height, max });
    }
    Ok(width as usize * height as usize * 4)
}

/// A texture and the one sampler it is used with.
pub struct Texture {
    pub(crate) view: wgpu::TextureView,
    pub(crate) sampler: wgpu::Sampler,
}

impl Texture {
    /// Uploads tightly packed RGBA8 pixels whose alpha is not premultiplied.
    pub fn from_rgba8(
        gpu: &Gpu,
        width: u32,
        height: u32,
        data: &[u8],
        filter: wgpu::FilterMode,
    ) -> Result<Self, TextureError> {
        let expected = check_size(gpu, width, height)?;
        if data.len() != expected {
            return Err(TextureError::DataLength {
                expected,
                actual: data.len(),
            });
        }

        let size = wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        };
        let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            texture_binding_view_dimension: None,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        gpu.queue.write_texture(
            texture.as_image_copy(),
            &premultiplied(data),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width * 4),
                rows_per_image: None,
            },
            size,
        );
        Ok(Self {
            view: texture.create_view(&wgpu::TextureViewDescriptor::default()),
            sampler: gpu.device.create_sampler(&wgpu::SamplerDescriptor {
                mag_filter: filter,
                min_filter: filter,
                ..Default::default()
            }),
        })
    }
}

fn premultiplied(data: &[u8]) -> Vec<u8> {
    let (pixels, _) = data.as_chunks::<4>();
    pixels
        .iter()
        .flat_map(|&[r, g, b, a]| {
            let scale = |channel: u8| ((u32::from(channel) * u32::from(a) + 127) / 255) as u8;
            [scale(r), scale(g), scale(b), a]
        })
        .collect()
}

//! Offscreen rendering and pixel readback.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use crate::gpu::Gpu;
use crate::texture::{TextureError, check_size};

#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum ExtractError {
    #[error(transparent)]
    Size(#[from] TextureError),
    #[error("cannot read back a texture of format {0:?}")]
    Format(wgpu::TextureFormat),
    #[error("mapping the readback buffer failed: {0}")]
    Map(String),
    #[error("the device was lost: {0}")]
    Lost(String),
    #[error("the GPU did not finish within {MAX_WAIT_MS} ms")]
    Timeout,
}

const MAX_WAIT_MS: u32 = 10_000;

/// Tightly packed RGBA8 pixels: sRGB-encoded, alpha not premultiplied, top left pixel first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pixels {
    pub width: u32,
    pub height: u32,
    pub data: Vec<u8>,
}

/// Creates a texture that can be rendered to and read back with [`read_texture`].
pub fn create_target(gpu: &Gpu, width: u32, height: u32) -> Result<wgpu::Texture, ExtractError> {
    check_size(gpu, width, height)?;
    Ok(gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("offscreen target"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        texture_binding_view_dimension: None,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    }))
}

/// Reads back a texture that holds premultiplied colors.
pub async fn read_texture(gpu: &Gpu, texture: &wgpu::Texture) -> Result<Pixels, ExtractError> {
    let format = texture.format();
    let swap_red_blue = match format {
        wgpu::TextureFormat::Rgba8Unorm => false,
        wgpu::TextureFormat::Bgra8Unorm => true,
        _ => return Err(ExtractError::Format(format)),
    };
    let (width, height) = (texture.width(), texture.height());
    let row = width * 4;
    let padded_row = row.next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
    let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("readback"),
        size: u64::from(padded_row) * u64::from(height),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = gpu.device.create_command_encoder(&Default::default());
    encoder.copy_texture_to_buffer(
        texture.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded_row),
                rows_per_image: None,
            },
        },
        texture.size(),
    );
    gpu.queue.submit([encoder.finish()]);

    let bytes = read_buffer(gpu, &buffer).await?;
    let mut data = Vec::with_capacity(row as usize * height as usize);
    for padded in bytes.chunks_exact(padded_row as usize) {
        data.extend_from_slice(&padded[..row as usize]);
    }
    for pixel in data.as_chunks_mut::<4>().0 {
        if swap_red_blue {
            pixel.swap(0, 2);
        }
        unpremultiply(pixel);
    }
    Ok(Pixels {
        width,
        height,
        data,
    })
}

/// Waits until the GPU has finished everything submitted so far.
pub async fn wait_until_idle(gpu: &Gpu) -> Result<(), ExtractError> {
    let done = Arc::new(AtomicBool::new(false));
    gpu.queue.on_submitted_work_done({
        let done = Arc::clone(&done);
        move || done.store(true, Ordering::Release)
    });
    wait_for(gpu, || done.load(Ordering::Acquire).then_some(())).await
}

/// Maps `buffer`, which needs the `MAP_READ` usage, and copies its content.
pub async fn read_buffer(gpu: &Gpu, buffer: &wgpu::Buffer) -> Result<Vec<u8>, ExtractError> {
    let result = Arc::new(Mutex::new(None));
    buffer.map_async(wgpu::MapMode::Read, .., {
        let result = Arc::clone(&result);
        move |mapped| *result.lock().unwrap_or_else(PoisonError::into_inner) = Some(mapped)
    });
    let take = || result.lock().unwrap_or_else(PoisonError::into_inner).take();
    let mapped = wait_for(gpu, take).await?;
    mapped.map_err(|error| match gpu.lost_reason() {
        Some(reason) => ExtractError::Lost(reason),
        None => ExtractError::Map(error.to_string()),
    })?;
    let view = buffer
        .get_mapped_range(..)
        .map_err(|error| ExtractError::Map(error.to_string()))?;
    let bytes = view.to_vec();
    drop(view);
    buffer.unmap();
    Ok(bytes)
}

#[cfg(not(target_arch = "wasm32"))]
async fn wait_for<T>(gpu: &Gpu, mut take: impl FnMut() -> Option<T>) -> Result<T, ExtractError> {
    _ = gpu.device.poll(wgpu::PollType::Wait {
        submission_index: None,
        timeout: Some(std::time::Duration::from_millis(u64::from(MAX_WAIT_MS))),
    });
    take().ok_or(ExtractError::Timeout)
}

/// A browser neither lets a page block on the GPU nor updates the state of WebGL2 fences within a
/// task, so this has to go back to the event loop between polls.
#[cfg(target_arch = "wasm32")]
async fn wait_for<T>(gpu: &Gpu, mut take: impl FnMut() -> Option<T>) -> Result<T, ExtractError> {
    use wasm_bindgen::{JsCast, JsValue};

    let global = js_sys::global();
    // Looked up by name because `window` does not exist in a worker.
    let set_timeout = js_sys::Reflect::get(&global, &JsValue::from_str("setTimeout"))
        .and_then(|value| value.dyn_into::<js_sys::Function>())
        .map_err(|_| ExtractError::Map("setTimeout is not available".to_owned()))?;
    let start = js_sys::Date::now();
    loop {
        _ = gpu.device.poll(wgpu::PollType::Poll);
        if let Some(value) = take() {
            return Ok(value);
        }
        // The fences of a lost WebGL2 context are never signaled.
        if let Some(reason) = gpu.lost_reason() {
            return Err(ExtractError::Lost(reason));
        }
        if js_sys::Date::now() - start > f64::from(MAX_WAIT_MS) {
            return Err(ExtractError::Timeout);
        }
        let next_task = js_sys::Promise::new(&mut |resolve, _| {
            _ = set_timeout.call1(&global, &resolve);
        });
        _ = wasm_bindgen_futures::JsFuture::from(next_task).await;
    }
}

/// Ported from PixiJS v8.24.0 src/rendering/renderers/gl/texture/utils/unpremultiplyAlpha.ts (MIT,
/// see THIRD_PARTY_NOTICES.md).
fn unpremultiply([r, g, b, a]: &mut [u8; 4]) {
    if *a != 0 {
        let scale = 255.001 / f64::from(*a);
        for channel in [r, g, b] {
            *channel = (f64::from(*channel) * scale + 0.5) as u8;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::unpremultiply;

    #[test]
    fn unpremultiply_restores_colors() {
        for (premultiplied, expected) in [
            ([0, 0, 0, 0], [0, 0, 0, 0]),
            ([10, 20, 30, 255], [10, 20, 30, 255]),
            ([64, 0, 128, 128], [128, 0, 255, 128]),
            ([200, 0, 0, 100], [255, 0, 0, 100]),
        ] {
            let mut pixel = premultiplied;
            unpremultiply(&mut pixel);
            assert_eq!(pixel, expected);
        }
    }
}

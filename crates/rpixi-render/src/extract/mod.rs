//! Reading pixels back from the GPU.

use std::future::poll_fn;
use std::rc::Rc;
use std::sync::{Arc, Mutex, PoisonError};
use std::task::Poll;
use std::time::Duration;

use rpixi_core::interface::{CapturedImage, RenderError};

use crate::gpu::{Gpu, Outcome};
use crate::registry::{Clock, GpuResources, Handle};

pub use encode::{EncodeError, encode_png, png_data_url};

mod encode;

mod released {
    use std::cell::RefCell;
    use std::rc::Rc;

    use crate::registry::{GpuResources, Handle};

    /// Buffers whose pixels were read, or that nobody waits for any more.
    #[derive(Clone, Default)]
    pub struct Released(Rc<RefCell<Vec<Handle<wgpu::Buffer>>>>);

    impl Released {
        pub fn push(&self, buffer: Handle<wgpu::Buffer>) {
            self.0.borrow_mut().push(buffer);
        }

        pub fn free(&self, resources: &mut GpuResources) {
            for buffer in self.0.borrow_mut().drain(..) {
                resources.release_buffer(buffer);
            }
        }
    }
}

pub(crate) use released::Released;

type MapResult = Arc<Mutex<Option<Result<(), wgpu::BufferAsyncError>>>>;

/// Pixels on their way from the GPU. Independent of the renderer that asked for them.
pub(crate) struct Readback {
    gpu: Gpu,
    buffer: wgpu::Buffer,
    handle: Handle<wgpu::Buffer>,
    released: Released,
    width: u32,
    height: u32,
    /// Bytes from one row to the next.
    stride: u32,
    swap_red_blue: bool,
    premultiplied: bool,
}

/// Fails for formats that are no 8-bit colors.
pub(crate) fn check_format(format: wgpu::TextureFormat) -> Result<(), RenderError> {
    match format {
        wgpu::TextureFormat::Rgba8Unorm
        | wgpu::TextureFormat::Rgba8UnormSrgb
        | wgpu::TextureFormat::Bgra8Unorm
        | wgpu::TextureFormat::Bgra8UnormSrgb => Ok(()),
        _ => Err(RenderError::Gpu(format!(
            "{format:?} cannot be read back, only 8-bit colors with alpha can"
        ))),
    }
}

impl Readback {
    /// Copies a part of a texture with one of the formats of [`check_format`]. `premultiplied` says whether its colors
    /// have to be divided by alpha.
    pub fn new(
        gpu: &Gpu,
        resources: &mut GpuResources,
        released: &Released,
        encoder: &mut wgpu::CommandEncoder,
        source: wgpu::TexelCopyTextureInfo<'_>,
        (width, height): (u32, u32),
        premultiplied: bool,
    ) -> Result<Self, RenderError> {
        let format = source.texture.format();
        let stride = (width * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let size = u64::from(stride) * u64::from(height);
        if size > gpu.limits().max_buffer_size {
            return Err(RenderError::Size { width, height });
        }
        let descriptor = wgpu::BufferDescriptor {
            label: Some("readback"),
            size,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        };
        let handle = resources.create_buffer(gpu, &descriptor);
        let buffer = resources.buffers.get(handle).cloned();
        let buffer = buffer.ok_or_else(|| RenderError::Gpu("no buffer".to_owned()))?;
        encoder.copy_texture_to_buffer(
            source,
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(stride),
                    rows_per_image: None,
                },
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        Ok(Self {
            gpu: gpu.clone(),
            buffer,
            handle,
            released: released.clone(),
            width,
            height,
            stride,
            swap_red_blue: matches!(
                format,
                wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb
            ),
            premultiplied,
        })
    }

    /// Asks for the pixels. The commands have to be submitted before. If their outcome is an error, there would only be
    /// an empty image.
    pub fn start(
        self,
        outcome: Outcome,
        timeout: Duration,
        clock: Rc<dyn Clock>,
    ) -> impl Future<Output = Result<CapturedImage, RenderError>> {
        let result = MapResult::default();
        self.buffer.map_async(wgpu::MapMode::Read, .., {
            let result = Arc::clone(&result);
            move |mapped| *result.lock().unwrap_or_else(PoisonError::into_inner) = Some(mapped)
        });
        self.finish(result, outcome, timeout, clock)
    }

    async fn finish(
        self,
        result: MapResult,
        outcome: Outcome,
        timeout: Duration,
        clock: Rc<dyn Clock>,
    ) -> Result<CapturedImage, RenderError> {
        if timeout.is_zero() {
            return Err(RenderError::Timeout(timeout));
        }
        let start = clock.now_ms();
        let mut is_mapped = false;
        loop {
            let mapped = result.lock().unwrap_or_else(PoisonError::into_inner).take();
            // The fences of a lost WebGL2 context are never signaled, so waiting would not end.
            self.gpu.check()?;
            let outcome = outcome.get();
            if let Poll::Ready(Err(error)) = outcome {
                return Err(explain(&self.gpu, error).await);
            }
            match mapped {
                Some(Ok(())) => is_mapped = true,
                Some(Err(error)) => {
                    let error = RenderError::Gpu(error.to_string());
                    return Err(explain(&self.gpu, error).await);
                }
                None => {}
            }
            if is_mapped && outcome.is_ready() {
                return self.read();
            }
            if clock.now_ms() - start > timeout.as_secs_f64() * 1000.0 {
                return Err(RenderError::Timeout(timeout));
            }
            give_way(&self.gpu).await;
        }
    }

    fn read(&self) -> Result<CapturedImage, RenderError> {
        let view = self
            .buffer
            .get_mapped_range(..)
            .map_err(|error| RenderError::Gpu(error.to_string()))?;
        let row = self.width as usize * 4;
        let mut pixels = Vec::with_capacity(row * self.height as usize);
        for padded in view.chunks_exact(self.stride as usize) {
            pixels.extend_from_slice(&padded[..row]);
        }
        drop(view);
        for pixel in pixels.as_chunks_mut::<4>().0 {
            if self.swap_red_blue {
                pixel.swap(0, 2);
            }
            if self.premultiplied {
                unpremultiply(pixel);
            }
        }
        Ok(CapturedImage {
            width: self.width,
            height: self.height,
            pixels,
        })
    }
}

impl Drop for Readback {
    fn drop(&mut self) {
        self.released.push(self.handle);
    }
}

/// Lets the GPU make progress and everything else run in the meantime. A future that is polled once per frame waits for
/// a millisecond at most, and one that blocks its thread needs nobody to wake it.
#[cfg(not(target_arch = "wasm32"))]
async fn give_way(gpu: &Gpu) {
    _ = gpu.device().poll(wgpu::PollType::Wait {
        submission_index: None,
        timeout: Some(Duration::from_millis(1)),
    });
    let mut waited = false;
    poll_fn(|context| {
        if std::mem::replace(&mut waited, true) {
            return Poll::Ready(());
        }
        context.waker().wake_by_ref();
        Poll::Pending
    })
    .await;
}

/// A browser neither lets a page block on the GPU nor updates the state of WebGL2 fences within a
/// task, so this has to go back to the event loop.
#[cfg(target_arch = "wasm32")]
async fn give_way(gpu: &Gpu) {
    crate::web::sleep(0).await;
    _ = gpu.device().poll(wgpu::PollType::Poll);
}

/// How long to wait for the browser after an error, to learn whether the device is lost.
#[cfg(target_arch = "wasm32")]
const LOSS_TIMEOUT_MS: i32 = 250;

/// See [`Gpu::explain`].
#[cfg_attr(
    not(target_arch = "wasm32"),
    expect(clippy::unused_async, reason = "browsers need it")
)]
async fn explain(gpu: &Gpu, error: RenderError) -> RenderError {
    // Browsers end everything that waits for the device before they tell that it is lost, usually right afterwards.
    #[cfg(target_arch = "wasm32")]
    {
        let mut timeout = std::pin::pin!(crate::web::sleep(LOSS_TIMEOUT_MS));
        poll_fn(|context| {
            if gpu.check().is_err() {
                return Poll::Ready(());
            }
            gpu.watch(context.waker());
            timeout.as_mut().poll(context)
        })
        .await;
    }
    gpu.explain(error)
}

/// Ported from PixiJS v8.24.0 src/rendering/renderers/gl/texture/utils/unpremultiplyAlpha.ts (MIT,
/// see THIRD_PARTY_NOTICES.md).
fn unpremultiply(pixel: &mut [u8; 4]) {
    let [r, g, b, a] = pixel;
    if *a == 0 {
        *pixel = [0; 4];
    } else if *a != 255 {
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
            ([10, 0, 0, 0], [0, 0, 0, 0]),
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

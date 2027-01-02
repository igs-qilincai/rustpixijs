//! Browser video frames. The browser's color conversion for a WebGPU copy
//! can differ from what drawing into a 2D canvas would produce.

use rpixi_core::interface::{ExternalImage, TextureSource};
use web_sys::{HtmlMediaElement, HtmlVideoElement};

use super::{Gpu, RenderStats, is_straight, upload_levels};

/// A video loaded from an object URL. Wrap in a
/// [`Payload`](rpixi_core::interface::Payload) for
/// [`TextureLibrary::create_external_image`](rpixi_core::interface::TextureLibrary::create_external_image).
pub struct WebVideo {
    element: HtmlVideoElement,
    source: String,
    pixels: Box<dyn Fn() -> Option<Vec<u8>>>,
}

impl WebVideo {
    /// `pixels` supplies the same frame as RGBA for a second renderer using WebGL2.
    /// Return `None` if the video has been released.
    pub fn new(element: HtmlVideoElement, pixels: impl Fn() -> Option<Vec<u8>> + 'static) -> Self {
        Self {
            source: element.src(),
            element,
            pixels: Box::new(pixels),
        }
    }
}

pub(super) fn upload(
    gpu: &Gpu,
    texture: &wgpu::Texture,
    source: &TextureSource,
    image: &ExternalImage,
    stats: &mut RenderStats,
) -> Result<(), &'static str> {
    let video = image.get::<WebVideo>().ok_or("unknown external image")?;
    let element = &video.element;
    let descriptor = source.descriptor();
    let (width, height) = (descriptor.width, descriptor.height);
    // Only accept the original object URL. The application could have changed
    // an exposed element to a cross-origin URL since it marked the frame ready.
    if !video.source.starts_with("blob:")
        || video.source != element.current_src()
        || video.source != element.src()
        || element.seeking()
        || element.error().is_some()
        || element.ready_state() < HtmlMediaElement::HAVE_CURRENT_DATA
        || (element.video_width(), element.video_height()) != (width, height)
    {
        return Err("video frame is no longer available");
    }
    let size = wgpu::Extent3d {
        width,
        height,
        depth_or_array_layers: 1,
    };
    let usage = wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::RENDER_ATTACHMENT;
    if texture.size() != size
        || texture.format() != wgpu::TextureFormat::Rgba8Unorm
        || !texture.usage().contains(usage)
        || texture.sample_count() != 1
    {
        return Err("incompatible destination for video frame");
    }
    let bytes = u64::from(width) * u64::from(height) * 4;
    if gpu.is_webgl2() {
        let pixels = (video.pixels)()
            .filter(|rgba| rgba.len() as u64 == bytes)
            .ok_or("could not read a video frame for WebGL2")?;
        upload_levels(gpu, texture, source, &[pixels], &mut Vec::new(), stats);
        return Ok(());
    }
    let copy = wgpu::CopyExternalImageSourceInfo {
        source: wgpu::ExternalImageSource::HTMLVideoElement(element.clone()),
        origin: wgpu::Origin2d::ZERO,
        flip_y: false,
    };
    let target = texture
        .as_image_copy()
        .to_tagged(wgpu::PredefinedColorSpace::Srgb, !is_straight(descriptor));
    gpu.queue()
        .copy_external_image_to_texture(&copy, target, size);
    stats.texture_uploads += 1;
    stats.uploaded_bytes += bytes;
    Ok(())
}

use std::cell::{Cell, OnceCell};
use std::time::Duration;

use js_sys::{Array, ArrayBuffer, Function, Object, Promise, Reflect, Uint8Array};
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::JsFuture;
use web_sys::{
    Blob, BlobPropertyBag, CanvasRenderingContext2d, HtmlCanvasElement, HtmlImageElement,
    ImageBitmap, ImageBitmapOptions, OffscreenCanvas, OffscreenCanvasRenderingContext2d,
    PremultiplyAlpha, Response, WebGl2RenderingContext as Gl,
};

use super::{AssetLimits, Bytes, DecodeOptions, Platform};
use crate::assets::image::{self, ImageData};
use crate::assets::{AssetError, ImageFormat, LocalFuture, SvgOptions, svg};

// Not from `web_sys::window()`, so that this also works in workers.
#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(catch, js_name = fetch)]
    fn fetch(url: &str) -> Result<Promise, JsValue>;

    #[wasm_bindgen(catch, js_name = createImageBitmap)]
    fn create_image_bitmap(blob: &Blob, options: &ImageBitmapOptions) -> Result<Promise, JsValue>;

    #[wasm_bindgen(js_name = setTimeout)]
    fn set_timeout(callback: &Function, milliseconds: i32) -> JsValue;
}

/// Reads files with `fetch` and decodes images with `createImageBitmap`.
#[derive(Default)]
pub struct WebPlatform(());

impl WebPlatform {
    pub fn new() -> Self {
        Self::default()
    }
}

impl Platform for WebPlatform {
    fn fetch(&self, url: &str, limits: AssetLimits) -> LocalFuture<Result<Bytes, AssetError>> {
        let request = fetch(url);
        Box::pin(async move {
            let response: Response = JsFuture::from(request.map_err(io_error)?)
                .await
                .map_err(io_error)?
                .unchecked_into();
            if !response.ok() {
                return Err(AssetError::Status {
                    status: response.status(),
                    text: response.status_text(),
                });
            }
            let length = response.headers().get("content-length").ok().flatten();
            if let Some(length) = length.and_then(|length| length.parse().ok()) {
                limits.check_file(length)?;
            }
            let content = response.array_buffer().map_err(io_error)?;
            let content: ArrayBuffer = JsFuture::from(content)
                .await
                .map_err(io_error)?
                .unchecked_into();
            // The header can be missing, and does not count what was compressed.
            limits.check_file(content.byte_length().into())?;
            Ok(Uint8Array::new(&content).to_vec().into())
        })
    }

    fn decode_image(
        &self,
        bytes: Bytes,
        options: DecodeOptions,
    ) -> LocalFuture<Result<ImageData, AssetError>> {
        Box::pin(async move {
            let format = image::inspect(&bytes, options.limits)?;
            let properties = BlobPropertyBag::new();
            properties.set_type(format.mime());
            let parts = Array::of1(&Uint8Array::from(&*bytes));
            let blob = Blob::new_with_u8_array_sequence_and_options(&parts, &properties)
                .map_err(decode_error)?;
            drop(bytes);
            let settings = ImageBitmapOptions::new();
            if options.is_premultiplied {
                settings.set_premultiply_alpha(PremultiplyAlpha::None);
            }
            let bitmap = create_image_bitmap(&blob, &settings).map_err(decode_error)?;
            let bitmap: ImageBitmap = JsFuture::from(bitmap)
                .await
                .map_err(decode_error)?
                .unchecked_into();
            let pixels = read_pixels(&bitmap, options);
            bitmap.close();
            pixels
        })
    }

    /// As in `loadSVG.ts` of PixiJS, except that it uploads the canvas and rpixi its pixels.
    fn draw_svg(
        &self,
        source: String,
        options: SvgOptions,
    ) -> LocalFuture<Result<ImageData, AssetError>> {
        Box::pin(async move {
            let invalid = |error: JsValue| AssetError::invalid("SVG file", message(&error));
            let image = HtmlImageElement::new().map_err(invalid)?;
            let content = String::from(js_sys::encode_uri_component(&source));
            drop(source);
            image.set_src(&format!("data:image/svg+xml;charset=utf-8,{content}"));
            image.set_cross_origin(Some("anonymous"));
            JsFuture::from(image.decode()).await.map_err(invalid)?;
            let canvas = options.canvas((image.width().into(), image.height().into()))?;
            let pixels = draw_image(&image, &canvas).map_err(invalid)?;
            Ok(ImageData {
                width: canvas.width,
                height: canvas.height,
                pixels,
            })
        })
    }

    fn supports(&self, format: ImageFormat) -> LocalFuture<bool> {
        // Two by two gray pixels, converted from our own PNG with `sips -s format avif` of macOS.
        const AVIF: &[u8] = include_bytes!("tiny.avif");
        if format != ImageFormat::Avif {
            // Every browser with WebGL 2 or WebGPU has these.
            return Box::pin(std::future::ready(true));
        }
        let image = self.decode_image(AVIF.into(), DecodeOptions::default());
        Box::pin(async move { image.await.is_ok() })
    }

    #[cfg(feature = "video")]
    fn supports_video(&self, mime: &str) -> bool {
        web_sys::window()
            .and_then(|window| window.document())
            .and_then(|document| document.create_element("video").ok())
            .and_then(|element| element.dyn_into::<web_sys::HtmlVideoElement>().ok())
            .is_some_and(|video| !video.can_play_type(mime).is_empty())
    }

    fn sleep(&self, duration: Duration) -> LocalFuture<()> {
        let milliseconds = i32::try_from(duration.as_millis()).unwrap_or(i32::MAX);
        let timer = Promise::new(&mut |resolve, _| {
            set_timeout(&resolve, milliseconds);
        });
        Box::pin(async move {
            JsFuture::from(timer).await.ok();
        })
    }

    fn base_url(&self) -> String {
        let global = js_sys::global();
        let read = |object: &str, key: &str| {
            let object = Reflect::get(&global, &object.into()).ok()?;
            Reflect::get(&object, &key.into()).ok()?.as_string()
        };
        read("document", "baseURI")
            .or_else(|| read("location", "href"))
            .unwrap_or_default()
    }
}

/// The context has the default settings, unlike [`Canvas`]: with `willReadFrequently` Chrome draws on the
/// CPU, where edges look different.
fn draw_image(image: &HtmlImageElement, size: &svg::Canvas) -> Result<Vec<u8>, JsValue> {
    let document = web_sys::window().and_then(|window| window.document());
    let canvas = document.ok_or("there is no document")?;
    let canvas: HtmlCanvasElement = canvas.create_element("canvas")?.unchecked_into();
    canvas.set_width(size.width);
    canvas.set_height(size.height);
    let context: CanvasRenderingContext2d = canvas
        .get_context("2d")?
        .ok_or("there is no 2D context")?
        .unchecked_into();
    context.set_image_smoothing_enabled(true);
    // Missing in web-sys
    Reflect::set(&context, &"imageSmoothingQuality".into(), &"high".into())?;
    context.draw_image_with_html_image_element_and_dw_and_dh(
        image,
        0.0,
        0.0,
        size.drawn_width,
        size.drawn_height,
    )?;
    let data = context.get_image_data(0.0, 0.0, size.width.into(), size.height.into())?;
    Ok(data.data().0)
}

fn message(error: &JsValue) -> String {
    match error.dyn_ref::<js_sys::Error>() {
        Some(error) => String::from(error.message()),
        None => format!("{error:?}"),
    }
}

fn io_error(error: JsValue) -> AssetError {
    AssetError::Io(message(&error))
}

fn decode_error(error: JsValue) -> AssetError {
    AssetError::invalid("image", message(&error))
}

fn read_pixels(bitmap: &ImageBitmap, options: DecodeOptions) -> Result<ImageData, AssetError> {
    let (width, height) = (bitmap.width(), bitmap.height());
    // Formats can contain several pictures or refer to a size that is not in the first header.
    options.limits.check_image(width, height)?;
    let pixels = if options.is_premultiplied {
        read_with_webgl(bitmap, width, height)
    } else {
        None
    };
    let pixels = match pixels {
        Some(pixels) => pixels,
        None => read_with_canvas(bitmap, width, height).map_err(decode_error)?,
    };
    Ok(ImageData {
        width,
        height,
        pixels,
    })
}

/// Creating a canvas takes longer than reading a small image from it.
struct Canvas {
    canvas: OffscreenCanvas,
    context: OffscreenCanvasRenderingContext2d,
}

impl Canvas {
    fn new(width: u32, height: u32) -> Result<Self, JsValue> {
        let canvas = OffscreenCanvas::new(width, height)?;
        // Keeps the canvas out of the memory of the GPU, from where reading is slow.
        let settings = Object::new();
        Reflect::set(&settings, &"willReadFrequently".into(), &true.into())?;
        let context = canvas
            .get_context_with_context_options("2d", &settings)?
            .ok_or("there is no 2D context")?
            .unchecked_into();
        Ok(Self { canvas, context })
    }

    fn read(&self, bitmap: &ImageBitmap, width: u32, height: u32) -> Result<Vec<u8>, JsValue> {
        // Changing the size clears it as well, but takes longer.
        if self.canvas.width() < width || self.canvas.height() < height {
            self.canvas.set_width(self.canvas.width().max(width));
            self.canvas.set_height(self.canvas.height().max(height));
        } else {
            self.context
                .clear_rect(0.0, 0.0, width.into(), height.into());
        }
        self.context
            .draw_image_with_image_bitmap(bitmap, 0.0, 0.0)?;
        let data = self
            .context
            .get_image_data(0.0, 0.0, width.into(), height.into())?;
        Ok(data.data().0)
    }
}

/// Larger images get a canvas of their own, so that its memory does not stay in use.
const MAX_SHARED_SIDE: u32 = 512;

fn read_with_canvas(bitmap: &ImageBitmap, width: u32, height: u32) -> Result<Vec<u8>, JsValue> {
    if width.max(height) > MAX_SHARED_SIDE {
        return Canvas::new(width, height)?.read(bitmap, width, height);
    }
    // It is not put back after an error.
    let canvas = match CANVAS.take() {
        Some(canvas) => canvas,
        None => Canvas::new(width, height)?,
    };
    let pixels = canvas.read(bitmap, width, height)?;
    CANVAS.set(Some(canvas));
    Ok(pixels)
}

thread_local! {
    static CANVAS: Cell<Option<Canvas>> = const { Cell::new(None) };
    /// One for all images. Browsers stop the oldest context of a page if there are too many.
    static GL: OnceCell<Option<Gl>> = const { OnceCell::new() };
}

/// Reads colors that are multiplied by alpha already. A 2D canvas would divide them by alpha, and WebGL is
/// all that leaves them as they are.
fn read_with_webgl(bitmap: &ImageBitmap, width: u32, height: u32) -> Option<Vec<u8>> {
    GL.with(|context| {
        let gl = context
            .get_or_init(|| {
                let canvas = OffscreenCanvas::new(1, 1).ok()?;
                Some(canvas.get_context("webgl2").ok()??.unchecked_into())
            })
            .as_ref()
            .filter(|gl| !gl.is_context_lost())?;
        let (width, height) = (width as i32, height as i32);
        let texture = gl.create_texture();
        let framebuffer = gl.create_framebuffer();
        gl.bind_texture(Gl::TEXTURE_2D, texture.as_ref());
        gl.bind_framebuffer(Gl::FRAMEBUFFER, framebuffer.as_ref());
        let uploaded = gl.tex_image_2d_with_u32_and_u32_and_image_bitmap(
            Gl::TEXTURE_2D,
            0,
            Gl::RGBA8 as i32,
            Gl::RGBA,
            Gl::UNSIGNED_BYTE,
            bitmap,
        );
        gl.framebuffer_texture_2d(
            Gl::FRAMEBUFFER,
            Gl::COLOR_ATTACHMENT0,
            Gl::TEXTURE_2D,
            texture.as_ref(),
            0,
        );
        let mut pixels = Vec::new();
        let is_complete = gl.check_framebuffer_status(Gl::FRAMEBUFFER) == Gl::FRAMEBUFFER_COMPLETE;
        let is_read = uploaded.is_ok() && is_complete && {
            pixels.resize(width as usize * height as usize * 4, 0);
            gl.read_pixels_with_opt_u8_array(
                0,
                0,
                width,
                height,
                Gl::RGBA,
                Gl::UNSIGNED_BYTE,
                Some(&mut pixels),
            )
            .is_ok()
                && gl.get_error() == Gl::NO_ERROR
        };
        gl.delete_framebuffer(framebuffer.as_ref());
        gl.delete_texture(texture.as_ref());
        is_read.then_some(pixels)
    })
}

#[cfg(test)]
mod tests {
    use wasm_bindgen_test::wasm_bindgen_test;

    use super::*;

    fn picture(width: u32, height: u32) -> ImageBitmap {
        let Canvas { canvas, context } = Canvas::new(width, height).unwrap();
        context.set_fill_style_str("rgb(255 0 0 / 50%)");
        context.fill_rect(0.0, 0.0, width.into(), height.into());
        canvas.transfer_to_image_bitmap().unwrap()
    }

    #[wasm_bindgen_test]
    fn one_canvas_reads_images_of_all_sizes() {
        let canvas = Canvas::new(2, 2).unwrap();
        for (width, height) in [(2, 2), (2, 9), (9, 2), (3, 3), (12, 12)] {
            let pixels = canvas.read(&picture(width, height), width, height);
            let expected = [255, 0, 0, 128].repeat((width * height) as usize);
            assert_eq!(pixels.unwrap(), expected, "{width}x{height}");
        }
    }

    /// Nothing says how long the content of a data URL is.
    #[wasm_bindgen_test]
    async fn the_size_counts_without_a_header() {
        for (file_bytes, is_allowed) in [(10, true), (9, false)] {
            let limits = AssetLimits {
                file_bytes,
                ..AssetLimits::default()
            };
            let result = WebPlatform::new().fetch("data:,0123456789", limits).await;
            match result {
                Ok(bytes) => assert!(is_allowed && *bytes == *b"0123456789"),
                Err(error) => assert!(!is_allowed && matches!(error, AssetError::TooLarge { .. })),
            }
        }
    }
}

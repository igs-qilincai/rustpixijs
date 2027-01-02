// Browser implementation of PixiJS v8.24.0 VideoSource and
// src/assets/loader/parsers/textures/loadVideoTextures.ts (MIT, see THIRD_PARTY_NOTICES.md).

use std::cell::{Cell, OnceCell};
use std::rc::Rc;

use js_sys::{Array, Reflect, Uint8Array};
use rpixi_core::interface::{Payload, TextureDescriptor, TextureLibrary};
use rpixi_render::texture::WebVideo;
use wasm_bindgen::{JsCast, JsValue};
use web_sys::{
    Blob, BlobPropertyBag, HtmlMediaElement, HtmlVideoElement, OffscreenCanvas,
    OffscreenCanvasRenderingContext2d, Url,
};

use crate::assets::url::{has_extension, is_data_url_of, shorten};
use crate::assets::{
    Asset, AssetData, AssetError, AssetLimits, Assets, LoadContext, LoaderParser, LocalFuture,
    ResolvedAsset, TextureOptions,
};

use super::{VideoSource, wait};

pub(super) fn js_error(error: JsValue) -> AssetError {
    AssetError::invalid(
        "video",
        error.as_string().unwrap_or_else(|| format!("{error:?}")),
    )
}

pub(super) fn media_error(video: &HtmlVideoElement) -> AssetError {
    let message = video
        .error()
        .map(|error| error.message())
        .unwrap_or_else(|| "media error".to_owned());
    AssetError::invalid("video", message)
}

pub(super) struct Media {
    pub(super) element: HtmlVideoElement,
    url: Cell<Option<String>>,
    mime: String,
    canvas: OnceCell<(OffscreenCanvas, OffscreenCanvasRenderingContext2d)>,
    pub(super) pending: wait::Pending,
    pub(super) timeout_ms: i32,
    preload: bool,
    auto_update: Cell<bool>,
    fps: Cell<f64>,
    elapsed: Cell<f64>,
    last: Cell<f64>,
}

fn fps(value: f64) -> f64 {
    if value.is_finite() && value > 0. {
        value
    } else {
        0.
    }
}

impl Media {
    fn new(element: HtmlVideoElement, data: &AssetData) -> Result<Self, AssetError> {
        let preload = data.flag("preload").unwrap_or(false);
        element.set_preload(if preload { "auto" } else { "metadata" });
        element.set_muted(data.flag("muted").unwrap_or(true));
        element.set_loop(data.flag("loop").unwrap_or(false));
        element.set_autoplay(data.flag("autoPlay").unwrap_or(true));
        if data.flag("playsinline").unwrap_or(true) {
            element.set_attribute("playsinline", "").map_err(js_error)?;
        }
        Ok(Self {
            element,
            url: Cell::new(None),
            mime: String::new(),
            canvas: OnceCell::new(),
            pending: Cell::new(None),
            timeout_ms: data
                .number("preloadTimeoutMs")
                .unwrap_or(30000.)
                .clamp(1., i32::MAX as f64) as i32,
            preload,
            auto_update: Cell::new(data.flag("autoUpdate").unwrap_or(true)),
            fps: Cell::new(fps(data.number("updateFPS").unwrap_or(0.))),
            elapsed: Cell::new(0.),
            last: Cell::new(f64::NAN),
        })
    }

    fn from_bytes(bytes: &[u8], mime: &str, data: &AssetData) -> Result<Self, AssetError> {
        let document = web_sys::window()
            .and_then(|window| window.document())
            .ok_or_else(|| AssetError::Unsupported("video needs a document".to_owned()))?;
        let video = document
            .create_element("video")
            .map_err(js_error)?
            .dyn_into::<HtmlVideoElement>()
            .map_err(|_| AssetError::invalid("video", "cannot create media element"))?;
        let mut media = Self::new(video, data)?;
        let options = BlobPropertyBag::new();
        options.set_type(mime);
        let blob = Blob::new_with_u8_array_sequence_and_options(
            &Array::of1(&Uint8Array::from(bytes)),
            &options,
        )
        .map_err(js_error)?;
        let url = Url::create_object_url_with_blob(&blob).map_err(js_error)?;
        media.element.set_src(&url);
        media.url.set(Some(url));
        media.mime = mime.to_owned();
        Ok(media)
    }

    pub(super) fn close(&self) {
        wait::cancel(&self.pending);
        if let Some((canvas, _)) = self.canvas.get() {
            canvas.set_width(0);
            canvas.set_height(0);
        }
        if let Some(url) = self.url.take() {
            let _ = self.element.pause();
            let _ = self.element.remove_attribute("src");
            self.element.load();
            let _ = Url::revoke_object_url(&url);
        }
    }

    fn ready(&self) -> bool {
        self.element.ready_state() >= HtmlMediaElement::HAVE_CURRENT_DATA
            && self.element.video_width() > 0
            && self.element.video_height() > 0
            && self.element.error().is_none()
    }

    async fn load(&self) -> Result<(), AssetError> {
        let video = &self.element;
        if video.error().is_some() {
            return Err(media_error(video));
        }
        let (state, event) = if self.preload {
            (HtmlMediaElement::HAVE_ENOUGH_DATA, "canplaythrough")
        } else {
            (HtmlMediaElement::HAVE_FUTURE_DATA, "canplay")
        };
        if video.ready_state() < state {
            self.until(event, |video| {
                video.set_preload("auto");
                if video.network_state() == HtmlMediaElement::NETWORK_EMPTY {
                    video.load();
                }
                Ok(())
            })
            .await?;
        }
        if !self.ready() {
            return Err(AssetError::invalid("video", "the media has no frame"));
        }
        Ok(())
    }

    fn dimensions(&self, limits: AssetLimits) -> Result<(u32, u32), AssetError> {
        if !self.ready() || self.element.seeking() {
            return Err(AssetError::invalid("video", "a frame is not available"));
        }
        let (width, height) = (self.element.video_width(), self.element.video_height());
        limits.check_image(width, height)?;
        Ok((width, height))
    }

    fn pixels(&self, limits: AssetLimits) -> Result<Vec<u8>, AssetError> {
        let (width, height) = self.dimensions(limits)?;
        if self.canvas.get().is_none() {
            let canvas = OffscreenCanvas::new(width, height).map_err(js_error)?;
            let context = canvas
                .get_context("2d")
                .map_err(js_error)?
                .ok_or_else(|| AssetError::invalid("video", "cannot create drawing context"))?
                .dyn_into::<OffscreenCanvasRenderingContext2d>()
                .map_err(|_| AssetError::invalid("video", "cannot create 2D drawing context"))?;
            let _ = self.canvas.set((canvas, context));
        }
        let (canvas, context) = self.canvas.get().expect("the video canvas was initialized");
        if (canvas.width(), canvas.height()) != (width, height) {
            canvas.set_width(width);
            canvas.set_height(height);
        }
        context.clear_rect(0., 0., f64::from(width), f64::from(height));
        context
            .draw_image_with_html_video_element(&self.element, 0., 0.)
            .map_err(js_error)?;
        let pixels = context
            .get_image_data(0., 0., f64::from(width), f64::from(height))
            .map_err(js_error)?
            .data()
            .0;
        Ok(pixels)
    }
}

impl Drop for Media {
    fn drop(&mut self) {
        self.close();
    }
}

impl VideoSource {
    /// Uses an existing element. Its URL remains the caller's responsibility.
    /// The texture is transparent until [`Self::load`] and [`Self::refresh`].
    pub fn from_element(
        textures: &mut TextureLibrary,
        element: HtmlVideoElement,
        data: &AssetData,
    ) -> Result<Self, AssetError> {
        let media = Media::new(element, data)?;
        let descriptor = TextureOptions::from_data(data).descriptor(1, 1, "");
        let mut video = Self::create(textures, descriptor, vec![0; 4], AssetLimits::default())?;
        video.dimensions.set((0, 0));
        if data.flag("autoLoad").unwrap_or(true)
            && media.element.network_state() == HtmlMediaElement::NETWORK_EMPTY
        {
            media.element.load();
        }
        video.media = Some(Rc::new(media));
        Ok(video)
    }

    fn from_media(
        textures: &mut TextureLibrary,
        descriptor: TextureDescriptor,
        media: Media,
        limits: AssetLimits,
        direct: bool,
    ) -> Result<Self, AssetError> {
        let media = Rc::new(media);
        let mut source = if direct {
            // The renderer can fall back to the current pixels if another
            // renderer on WebGL2 draws this texture. Holding an image in the
            // library must never keep the video owner or its URL alive.
            let weak = Rc::downgrade(&media);
            let image = Payload::new(WebVideo::new(media.element.clone(), move || {
                weak.upgrade()?.pixels(limits).ok()
            }));
            let size = (descriptor.width, descriptor.height);
            let resolution = descriptor.resolution;
            let texture = textures.create_external_image(descriptor, image.clone())?;
            let mut video = Self::new(textures, texture.into(), resolution, size, limits);
            video.external = Some(image);
            video
        } else {
            Self::create(textures, descriptor, media.pixels(limits)?, limits)?
        };
        media.last.set(media.element.current_time());
        source.media = Some(media);
        Ok(source)
    }

    fn media(&self) -> Result<&Media, AssetError> {
        self.media
            .as_deref()
            .filter(|_| !self.destroyed.get())
            .ok_or_else(|| AssetError::invalid("video", "no media element"))
    }

    /// The live browser resource, if the frames come from a video element.
    pub fn element(&self) -> Option<&HtmlVideoElement> {
        self.media().ok().map(|media| &media.element)
    }

    /// Type of the file loaded through [`Assets`].
    pub fn mime_type(&self) -> Option<&str> {
        self.media()
            .ok()
            .map(|media| media.mime.as_str())
            .filter(|mime| !mime.is_empty())
    }

    pub fn is_ready(&self) -> bool {
        self.media().is_ok_and(Media::ready)
    }

    /// Media duration in seconds, or zero until metadata is available.
    pub fn duration(&self) -> f64 {
        self.element().map_or(0., |video| video.duration().max(0.))
    }

    /// Waits for decoded media. Repeated loads of ready media finish immediately.
    pub async fn load(&self) -> Result<(), AssetError> {
        let media = self.media()?;
        let loaded = media.load().await;
        // A browser event can resolve the wait before the caller polls this
        // future again. Destruction in that interval must still win.
        if self.destroyed.get() {
            return Err(AssetError::Cancelled);
        }
        loaded?;
        let (w, h) = (media.element.video_width(), media.element.video_height());
        self.limits.check_image(w, h)?;
        self.dimensions.set((w, h));
        Ok(())
    }

    /// Seek in seconds, waiting for the browser's `seeked` event. Does not borrow the texture library.
    pub async fn seek(&self, seconds: f64) -> Result<(), AssetError> {
        if !seconds.is_finite() {
            return Err(AssetError::invalid("video", "invalid time"));
        }
        let media = self.media()?;
        if !media.ready() {
            self.load().await?;
        }
        let seconds = seconds.clamp(0., self.duration());
        if !media.element.seeking() && seconds == media.element.current_time() {
            return Ok(());
        }
        let seek = media
            .until("seeked", |element| {
                Reflect::set(element, &"currentTime".into(), &seconds.into()).map_err(js_error)?;
                Ok(())
            })
            .await;
        if self.destroyed.get() {
            return Err(AssetError::Cancelled);
        }
        seek
    }

    /// Updates the shared texture. A video loaded by a WebGPU application
    /// is copied straight from the element on the next draw. Leave the
    /// element at the requested time through that draw.
    pub fn refresh(&self, textures: &mut TextureLibrary) -> Result<(), AssetError> {
        self.check_library(textures)?;
        let media = self.media()?;
        let (width, height) = media.dimensions(self.limits)?;
        if let Some(image) = &self.external {
            textures.set_external_image(self.texture.source(), width, height, image.clone())?;
        } else {
            let pixels = media.pixels(self.limits)?;
            textures.replace(self.texture.source(), width, height, pixels)?;
        }
        self.dimensions.set((width, height));
        media.last.set(media.element.current_time());
        Ok(())
    }

    pub async fn seek_and_refresh(
        &self,
        textures: &mut TextureLibrary,
        seconds: f64,
    ) -> Result<(), AssetError> {
        self.seek(seconds).await?;
        self.refresh(textures)
    }

    pub fn auto_update(&self) -> bool {
        self.media().is_ok_and(|media| media.auto_update.get())
    }

    pub fn set_auto_update(&self, value: bool) {
        if let Ok(media) = self.media() {
            media.auto_update.set(value);
        }
    }

    /// Maximum automatic updates per second. Zero follows every application tick.
    pub fn update_fps(&self) -> f64 {
        self.media().map_or(0., |media| media.fps.get())
    }

    pub fn set_update_fps(&self, value: f64) {
        if let Ok(media) = self.media() {
            media.fps.set(fps(value));
            media.elapsed.set(0.);
        }
    }

    fn advance(&self, textures: &mut TextureLibrary, delta_ms: f64) {
        let Ok(media) = self.media() else { return };
        let video = &media.element;
        if !media.auto_update.get()
            || !media.ready()
            || video.seeking()
            || video.paused() && !video.ended()
        {
            return;
        }
        let elapsed = media.elapsed.get() + delta_ms * video.playback_rate().abs();
        media.elapsed.set(elapsed);
        let fps = media.fps.get();
        if media.last.get() == video.current_time()
            || (fps > 0. && elapsed < 1000. / fps && !video.ended())
        {
            return;
        }
        if let Err(error) = self.refresh(textures) {
            log::warn!("failed to update video frame: {error}");
            media.auto_update.set(false);
        }
        media.elapsed.set(0.);
    }
}

impl Assets {
    pub(crate) fn set_direct_video(&self, direct: bool) {
        self.shared().direct_video.set(direct);
    }

    pub(crate) fn advance_videos(&self, textures: &mut TextureLibrary, delta_ms: f64) {
        self.shared().videos.borrow_mut().retain(|weak| {
            let Some(video) = weak.upgrade() else {
                return false;
            };
            if video.destroyed.get() {
                return false;
            }
            video.advance(textures, delta_ms);
            true
        });
    }
}

fn mime_type(url: &str) -> Option<&'static str> {
    [
        ("video/mp4", &[".mp4", ".m4v"][..]),
        ("video/webm", &[".webm"]),
        ("video/ogg", &[".ogg", ".ogv"]),
        ("video/quicktime", &[".mov"]),
        ("video/h264", &[".h264"]),
        ("video/x-msvideo", &[".avi"]),
    ]
    .into_iter()
    .find_map(|(mime, extensions)| {
        (is_data_url_of(url, &[mime]) || has_extension(url, extensions)).then_some(mime)
    })
}

pub(in crate::assets) struct LoadVideo;

impl LoaderParser for LoadVideo {
    fn id(&self) -> &str {
        "video"
    }
    fn name(&self) -> &str {
        "loadVideo"
    }
    fn priority(&self) -> i32 {
        2
    }
    fn test(&self, url: &str, _: &ResolvedAsset) -> bool {
        mime_type(url).is_some()
    }

    fn load(
        &self,
        url: &str,
        asset: &Rc<ResolvedAsset>,
        ctx: &LoadContext,
    ) -> LocalFuture<Result<Asset, AssetError>> {
        let bytes = ctx.fetch(url);
        let (ctx, url, data) = (ctx.clone(), Rc::<str>::from(url), asset.data.clone());
        Box::pin(async move {
            let mime = data
                .text("mime")
                .or_else(|| mime_type(&url))
                .ok_or_else(|| AssetError::Unsupported("unknown video format".to_owned()))?;
            let media = Media::from_bytes(&bytes.await?, mime, &data)?;
            media.load().await?;
            let limits = ctx.limits();
            let shared = ctx.shared.clone();
            ctx.commit(move |stores| {
                let (w, h) = media.dimensions(limits)?;
                let mut descriptor = TextureOptions::from_data(&data).descriptor(w, h, &url);
                descriptor.label = shorten(&url).into_owned();
                let source = VideoSource::from_media(
                    stores.textures,
                    descriptor,
                    media,
                    limits,
                    shared.direct_video.get(),
                )?;
                let video = Rc::new(source);
                shared
                    .origins
                    .borrow_mut()
                    .insert(video.texture.source(), url);
                shared.videos.borrow_mut().push(Rc::downgrade(&video));
                Ok(Asset::Video(video))
            })
            .await
        })
    }

    fn unload(
        &self,
        asset: Asset,
        _: &Rc<ResolvedAsset>,
        ctx: &LoadContext,
    ) -> LocalFuture<Result<(), AssetError>> {
        let shared = ctx.shared.clone();
        Box::pin(ctx.commit(move |stores| {
            if let Asset::Video(video) = asset {
                video.destroy(stores.textures);
                shared
                    .videos
                    .borrow_mut()
                    .retain(|weak| weak.upgrade().is_some_and(|source| !source.destroyed.get()));
            }
            Ok(())
        }))
    }
}

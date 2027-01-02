// Ported from PixiJS v8.24.0 src/gif/{GifAsset,GifSource}.ts (MIT, see THIRD_PARTY_NOTICES.md).

mod decode;

use std::cell::Cell;
use std::rc::Rc;

use rpixi_core::interface::{ContentId, Texture, TextureLibrary};
use rpixi_core::objects::animated_sprite::{AnimationFrames, FrameObject};

use super::url::{has_extension, is_data_url_of, shorten};
use super::{
    Asset, AssetData, AssetError, AssetLimits, FormatDetection, LoadContext, LoaderParser,
    LocalFuture, Platform, ResolvedAsset, TextureOptions,
};

/// A GIF decoded into timed textures. Several sprites can share one source.
/// Load a file with `assets.load::<Rc<GifSource>>("example.gif")`.
#[derive(Debug)]
pub struct GifSource {
    library: ContentId,
    frames: AnimationFrames,
    width: f32,
    height: f32,
    duration_ms: f64,
    destroyed: Cell<bool>,
}

impl GifSource {
    /// Decode an in-memory GIF. Call [`Self::destroy`] to release its textures.
    pub fn from_bytes(textures: &mut TextureLibrary, bytes: &[u8]) -> Result<Self, AssetError> {
        Self::with_options(
            textures,
            bytes,
            &AssetData::default(),
            AssetLimits::default(),
        )
    }

    /// Accepts [`TextureOptions`] and an `fps` fallback (default 30) for images
    /// before the first graphic control extension. Subsequent frames inherit
    /// the latest extension. The pixel limit covers all frames.
    pub fn with_options(
        textures: &mut TextureLibrary,
        bytes: &[u8],
        data: &AssetData,
        limits: AssetLimits,
    ) -> Result<Self, AssetError> {
        let decoded = decode::decode(bytes, data, limits)?;
        Self::create(textures, decoded, data, "")
    }

    fn create(
        textures: &mut TextureLibrary,
        decoded: decode::Decoded,
        data: &AssetData,
        url: &str,
    ) -> Result<Self, AssetError> {
        let decode::Decoded {
            width,
            height,
            frames,
        } = decoded;
        let mut descriptor = TextureOptions::from_data(data).descriptor(width, height, url);
        descriptor.label = shorten(url).into_owned();
        let mut added = Vec::with_capacity(frames.len());
        let mut duration_ms = 0.;
        let result = (|| {
            let mut sequence = Vec::with_capacity(frames.len());
            for (pixels, time_ms) in frames {
                let id = textures.create(descriptor.clone(), pixels)?;
                added.push(id);
                sequence.push(FrameObject {
                    texture: id.into(),
                    time_ms,
                });
                duration_ms += time_ms;
            }
            let frames = AnimationFrames::timed(sequence)
                .map_err(|error| AssetError::invalid("GIF", error))?;
            Ok(Self {
                library: textures.id(),
                frames,
                width: width as f32 / descriptor.resolution,
                height: height as f32 / descriptor.resolution,
                duration_ms,
                destroyed: Cell::new(false),
            })
        })();
        if result.is_err() {
            for id in added {
                textures.destroy(id);
            }
        }
        result
    }

    /// Logical width, in units of the first texture.
    pub fn width(&self) -> f32 {
        if self.destroyed.get() { 0. } else { self.width }
    }

    /// Logical height, in units of the first texture.
    pub fn height(&self) -> f32 {
        if self.destroyed.get() {
            0.
        } else {
            self.height
        }
    }

    pub fn total_frames(&self) -> usize {
        self.textures().len()
    }

    pub fn duration_ms(&self) -> f64 {
        if self.destroyed.get() {
            0.
        } else {
            self.duration_ms
        }
    }

    /// Display time of each frame, at normal speed.
    pub fn delays_ms(&self) -> &[f64] {
        if self.destroyed.get() {
            &[]
        } else {
            self.frames.durations_ms().unwrap_or_default()
        }
    }

    pub fn textures(&self) -> &[Texture] {
        if self.destroyed.get() {
            &[]
        } else {
            self.all_textures()
        }
    }

    // The cache must still recognize the lost IDs after a manual destroy.
    pub(super) fn all_textures(&self) -> &[Texture] {
        self.frames.textures()
    }

    /// The same frame sequence can be used with an animated sprite.
    pub fn frames(&self) -> Option<&AnimationFrames> {
        (!self.destroyed.get()).then_some(&self.frames)
    }

    pub(crate) fn belongs_to(&self, textures: &TextureLibrary) -> bool {
        self.library == textures.id()
    }

    /// Releases every frame from the library that loaded it, including
    /// when other sprites still hold a reference to the source.
    pub fn destroy(&self, textures: &mut TextureLibrary) {
        if self.belongs_to(textures) && !self.destroyed.replace(true) {
            for texture in self.all_textures() {
                textures.destroy(texture.source());
            }
        }
    }
}

pub(super) struct LoadGif;

impl FormatDetection for LoadGif {
    fn test(&self, _: &dyn Platform) -> LocalFuture<bool> {
        Box::pin(std::future::ready(true))
    }

    fn add(&self, mut formats: Vec<String>) -> Vec<String> {
        formats.push("gif".to_owned());
        formats
    }
}

impl LoaderParser for LoadGif {
    fn id(&self) -> &str {
        "gif"
    }

    fn name(&self) -> &str {
        "gifLoader"
    }

    fn priority(&self) -> i32 {
        2
    }

    fn test(&self, url: &str, _: &ResolvedAsset) -> bool {
        is_data_url_of(url, &["image/gif"]) || has_extension(url, &[".gif"])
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
            let decoded = decode::decode(&bytes.await?, &data, ctx.limits())?;
            let shared = ctx.shared.clone();
            ctx.commit(move |stores| {
                let source = GifSource::create(stores.textures, decoded, &data, &url)?;
                let mut origins = shared.origins.borrow_mut();
                for texture in source.textures() {
                    origins.insert(texture.source(), url.clone());
                }
                Ok(Asset::Gif(Rc::new(source)))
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
        Box::pin(ctx.commit(move |stores| {
            if let Asset::Gif(source) = asset {
                source.destroy(stores.textures);
            }
            Ok(())
        }))
    }
}

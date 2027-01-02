//! Loads textures, spritesheets, shapes, fonts and data, and keeps them under the names that the application gives
//! them.
//!
//! [`Assets`] works like `Assets` of PixiJS, with one difference: nothing here owns the texture library.
//! Files are read and decoded by tasks that borrow nothing, and
//! [`Assets::update`] adds what has arrived to the library. An application calls it once per frame, so it can
//! draw while assets are loading, and event handlers can load more of them.
//!
//! ```no_run
//! # use rpixi::assets::{AssetStores, Assets};
//! # use rpixi_core::interface::{Texture, TextureLibrary};
//! # let mut textures = TextureLibrary::default();
//! let assets = Assets::new();
//! assets.add(("bunny", "images/bunny.{webp,png}"));
//! let bunny = assets.load::<Texture>("bunny");
//!
//! // In every frame:
//! assets.update(AssetStores::new(&mut textures));
//! if let Some(Ok(texture)) = bunny.try_result() {
//!     // Show it.
//! }
//! ```
//!
//! Code that is `async` can wait instead, see [`Assets::complete`].

// Ported from PixiJS v8.24.0 src/assets/Assets.ts (MIT, see THIRD_PARTY_NOTICES.md).

use std::cell::RefCell;
use std::fmt;
use std::pin::{Pin, pin};
use std::rc::Rc;
use std::task::{Context, Poll};

use indexmap::IndexMap;
use rpixi_core::interface::TextureCompression;

mod asset;
mod background;
mod cache;
mod compressed;
mod detections;
mod error;
#[cfg(feature = "gif")]
mod gif;
mod image;
mod loader;
mod parsers;
pub mod path;
mod platform;
mod resolver;
mod state;
mod svg;
mod task;
mod types;
mod url;
#[cfg(feature = "video")]
mod video;
mod woff;

pub use asset::{Asset, Custom, FromAsset, Json, LoadedAssets};
pub use cache::{Cache, CacheParser};
pub use detections::FormatDetection;
pub use error::AssetError;
#[cfg(feature = "gif")]
pub use gif::GifSource;
pub use image::{ImageData, ImageFormat};
pub use loader::{LoadContext, LoadOptions, LoadStrategy, LoaderParser};
#[cfg(feature = "bitmap-text")]
pub use parsers::{BitmapFont, BitmapFontChar};
#[cfg(feature = "text")]
pub use parsers::{FontAsset, font_family_name};
pub use parsers::{
    Frame, FrameAnchor, FrameBorders, FrameRect, FrameSize, FrameTrim, Spritesheet,
    SpritesheetData, SpritesheetMeta, SpritesheetScale, TextureOptions,
};
#[cfg(not(target_arch = "wasm32"))]
pub use platform::NativePlatform;
#[cfg(target_arch = "wasm32")]
pub use platform::WebPlatform;
pub use platform::{AssetLimits, Bytes, DecodeOptions, Platform};
pub use resolver::{BundleIdentifier, PreferOrder, ResolveParser, Resolver};
pub use state::AssetStores;
pub use svg::SvgOptions;
pub use task::LocalFuture;
pub use types::{
    AssetData, AssetSrc, AssetsBundle, AssetsManifest, ResolvedAsset, ResolvedSrc, UnresolvedAsset,
};
pub use url::{
    copy_search_params, has_extension, is_data_url_of, resolution_of_url, string_variations,
};
#[cfg(feature = "video")]
pub use video::VideoSource;

use compressed::ContainerKind;
use detections::{DetectCompressed, DetectImage};
use state::{Detection, Shared};
use task::{Promise, all};

/// Where the bundles are listed.
#[derive(Clone, Debug)]
pub enum ManifestSource {
    /// A JSON file.
    Url(String),
    Manifest(AssetsManifest),
}

impl From<&str> for ManifestSource {
    fn from(url: &str) -> Self {
        Self::Url(url.to_owned())
    }
}

impl From<AssetsManifest> for ManifestSource {
    fn from(manifest: AssetsManifest) -> Self {
        Self::Manifest(manifest)
    }
}

/// Which files to choose if there are several for an image.
#[derive(Clone, Debug, Default)]
pub struct TexturePreference {
    /// Best first. 1 by default.
    pub resolution: Vec<f64>,
    /// Best first, such as `webp`. Those that the platform supports follow.
    pub format: Vec<String>,
}

/// Settings of the loaders.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AssetsPreferences {
    /// Reads SVG files as shapes, for a [`GraphicsContext`](rpixi_core::graphics::GraphicsContext), instead of
    /// drawing them into textures. `parseAsGraphicsContext` in the data of an asset comes before this.
    ///
    /// Shapes stay sharp in any size, but much of SVG is ignored, such as transforms and the view box. See
    /// [`SvgDocument::draw`](rpixi_core::graphics::SvgDocument::draw).
    pub parse_as_graphics_context: bool,
}

/// Options of [`Assets::init`].
#[derive(Clone, Default)]
pub struct AssetsOptions {
    /// What relative paths refer to.
    pub base_path: Option<String>,
    /// Added to all URLs, such as `version=2`.
    pub default_search_params: Option<String>,
    pub manifest: Option<ManifestSource>,
    pub texture_preference: TexturePreference,
    /// Takes all formats for supported.
    pub skip_detections: bool,
    pub bundle_identifier: Option<BundleIdentifier>,
    pub preferences: Option<AssetsPreferences>,
    /// Defaults for all calls.
    pub load_options: LoadOptions,
}

/// Something that is being loaded. It goes on even if this is dropped.
///
/// Can be asked in every frame or awaited. Nothing arrives without [`Assets::update`].
#[must_use = "errors are only reported here; use `.detach()` to ignore them"]
pub struct Loading<T>(Box<Check<T>>);

type Check<T> = dyn Fn(Option<&mut Context<'_>>) -> Option<Result<T, AssetError>>;

impl<T> Loading<T> {
    fn new<R: Clone + 'static>(
        promise: Promise<R>,
        convert: impl Fn(R) -> Result<T, AssetError> + 'static,
    ) -> Self {
        Self(Box::new(move |cx| {
            let result = match cx {
                Some(cx) => match Pin::new(&mut promise.clone()).poll(cx) {
                    Poll::Ready(result) => result,
                    Poll::Pending => return None,
                },
                None => promise.result()?,
            };
            Some(result.and_then(&convert))
        }))
    }

    /// The result, if there is one yet. Can be called again.
    pub fn try_result(&self) -> Option<Result<T, AssetError>> {
        self.0(None)
    }

    pub fn is_finished(&self) -> bool {
        self.try_result().is_some()
    }

    /// Ignores the result.
    pub fn detach(self) {}
}

impl<T> Future for Loading<T> {
    type Output = Result<T, AssetError>;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        self.0(Some(cx)).map_or(Poll::Pending, Poll::Ready)
    }
}

impl<T> fmt::Debug for Loading<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Loading")
            .field("is_finished", &self.is_finished())
            .finish()
    }
}

/// Loads assets and keeps them by name. Clones refer to the same assets.
///
/// When the last clone is dropped, whatever is still being loaded ends with
/// [`AssetError::Cancelled`]. Textures stay in the library.
#[derive(Clone)]
pub struct Assets(Rc<Handle>);

/// Tasks keep [`Shared`] alive, so something else has to notice that nobody uses it any more.
struct Handle {
    shared: Rc<Shared>,
}

impl Drop for Handle {
    fn drop(&mut self) {
        self.shared.cancel();
    }
}

impl Default for Assets {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Debug for Assets {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Assets").finish_non_exhaustive()
    }
}

impl Assets {
    /// Reads from disk on the desktop, and with `fetch` on the web.
    pub fn new() -> Self {
        #[cfg(not(target_arch = "wasm32"))]
        let platform = NativePlatform::new();
        #[cfg(target_arch = "wasm32")]
        let platform = WebPlatform::new();
        Self::with_platform(platform)
    }

    pub fn with_platform(platform: impl Platform + 'static) -> Self {
        let assets = Self(Rc::new(Handle {
            shared: Rc::new(Shared::new(Rc::new(platform))),
        }));
        assets.add_parser(parsers::LoadTexture);
        #[cfg(feature = "gif")]
        assets.add_parser(gif::LoadGif);
        #[cfg(all(feature = "video", target_arch = "wasm32"))]
        assets.add_parser(video::LoadVideo);
        for &kind in ContainerKind::ALL {
            assets.add_parser(parsers::LoadCompressed(kind));
        }
        #[cfg(feature = "bitmap-text")]
        assets.add_parser(parsers::LoadBitmapFont);
        assets.add_parser(parsers::LoadSpritesheet);
        assets.add_parser(parsers::LoadJson);
        assets.add_parser(parsers::LoadText);
        #[cfg(feature = "text")]
        assets.add_parser(parsers::LoadFont);
        assets.add_parser(parsers::LoadSvg);
        assets.add_cache_parser(cache::CacheTextures);
        assets.add_cache_parser(parsers::CacheSpritesheet);
        #[cfg(feature = "bitmap-text")]
        assets.add_cache_parser(parsers::CacheBitmapFont);
        let compressions = assets.shared().compressions.clone();
        #[cfg(feature = "basis")]
        assets.add_detection(detections::DetectBasis);
        assets.add_detection(DetectCompressed(compressions));
        for (format, names, priority) in [
            (ImageFormat::Avif, &["avif"][..], 1),
            (ImageFormat::Webp, &["webp"], 0),
            (ImageFormat::Png, &["png", "jpg", "jpeg"], -1),
        ] {
            assets.add_detection(DetectImage {
                format,
                names,
                priority,
            });
        }
        #[cfg(feature = "video")]
        for format in video::FORMATS {
            assets.add_detection(format);
        }
        #[cfg(feature = "gif")]
        assets.add_detection(gif::LoadGif);
        assets
    }

    fn shared(&self) -> &Rc<Shared> {
        &self.0.shared
    }

    fn spawn<R: Clone + 'static>(
        &self,
        future: impl Future<Output = Result<R, AssetError>> + 'static,
    ) -> Promise<R> {
        let promise = self.shared().tasks.spawn(future);
        #[cfg(target_arch = "wasm32")]
        self.shared().start_pump();
        promise
    }

    /// Sets the options. Has to come before anything is loaded, which would set the defaults. Whatever is
    /// loaded next waits until this is done, so there is no need to wait for it.
    pub fn init(&self, options: AssetsOptions) -> Loading<()> {
        let shared = self.shared().clone();
        Loading::new(
            self.spawn(async move {
                if shared.init.borrow().is_some() {
                    log::warn!(
                        "[Assets] they are initialized already, was something loaded before Assets::init?"
                    );
                }
                shared.start_init(options).await
            }),
            Ok,
        )
    }

    /// Adds an asset without loading it: a URL, an alias with a URL, or an [`UnresolvedAsset`].
    pub fn add(&self, asset: impl Into<UnresolvedAsset>) {
        self.shared().resolver.borrow_mut().add(asset);
    }

    /// Loads an asset by its name or URL, or one that was not added yet. Assets that are loaded already
    /// are returned at once, and those that are being loaded are not loaded twice.
    ///
    /// `T` can be a [`Texture`](rpixi_core::interface::Texture), `Rc<Spritesheet>`, `Rc<BitmapFont>`,
    /// `Rc<FontAsset>`, `Rc<serde_json::Value>`, [`Json`], `Rc<str>`, `String`, [`Custom`], or an [`Asset`],
    /// which can be any of these.
    pub fn load<T: FromAsset>(&self, asset: impl Into<UnresolvedAsset>) -> Loading<T> {
        self.load_with(asset, LoadOptions::default())
    }

    pub fn load_with<T: FromAsset>(
        &self,
        asset: impl Into<UnresolvedAsset>,
        options: LoadOptions,
    ) -> Loading<T> {
        let asset = asset.into();
        let name = Resolver::aliases(&asset).into_iter().next();
        let name = name.unwrap_or_default();
        let shared = self.shared().clone();
        let loaded = self.spawn(shared.load_unresolved(vec![asset], options));
        Loading::new(loaded, move |loaded| loaded.get(&name))
    }

    /// Loads several assets at the same time.
    pub fn load_all<A: Into<UnresolvedAsset>>(
        &self,
        assets: impl IntoIterator<Item = A>,
        options: LoadOptions,
    ) -> Loading<LoadedAssets> {
        let assets = assets.into_iter().map(Into::into).collect();
        let shared = self.shared().clone();
        Loading::new(self.spawn(shared.load_unresolved(assets, options)), Ok)
    }

    /// Adds assets that are loaded together. They can have names that other bundles use as well.
    pub fn add_bundle<A: Into<UnresolvedAsset>>(
        &self,
        name: impl Into<String>,
        assets: impl IntoIterator<Item = A>,
    ) {
        let bundle = AssetsBundle::new(name, assets);
        self.shared().resolver.borrow_mut().add_bundle(bundle);
    }

    pub fn add_manifest(&self, manifest: AssetsManifest) {
        self.shared().resolver.borrow_mut().add_manifest(manifest);
    }

    /// Loads the assets of a bundle, by their names in the bundle.
    pub fn load_bundle(&self, name: &str, options: LoadOptions) -> Loading<LoadedAssets> {
        let shared = self.shared().clone();
        let bundles = self.spawn(shared.load_bundles(vec![name.to_owned()], options));
        let name = name.to_owned();
        Loading::new(bundles, move |mut bundles| {
            let bundle = bundles.swap_remove(&name);
            bundle.ok_or_else(|| AssetError::Missing(format!("the bundle {name}")))
        })
    }

    /// Loads several bundles at the same time. Unknown ones are left out.
    pub fn load_bundles<N: Into<String>>(
        &self,
        names: impl IntoIterator<Item = N>,
        options: LoadOptions,
    ) -> Loading<IndexMap<String, LoadedAssets>> {
        let names = names.into_iter().map(Into::into).collect();
        let shared = self.shared().clone();
        Loading::new(self.spawn(shared.load_bundles(names, options)), Ok)
    }

    /// Loads assets one after the other while nothing else is being loaded, so that they are there when
    /// they are needed. They still have to be loaded with [`Assets::load`] then.
    pub fn background_load<N: Into<String>>(&self, names: impl IntoIterator<Item = N>) {
        let names: Vec<String> = names.into_iter().map(Into::into).collect();
        let shared = self.shared().clone();
        self.spawn(async move {
            shared.ensure_init().await;
            let assets = shared.resolve(&names);
            shared.load_later(assets.into_values());
            Ok(())
        });
    }

    /// Like [`Assets::background_load`] for the assets of bundles.
    pub fn background_load_bundles<N: Into<String>>(&self, names: impl IntoIterator<Item = N>) {
        let names: Vec<String> = names.into_iter().map(Into::into).collect();
        let shared = self.shared().clone();
        self.spawn(async move {
            shared.ensure_init().await;
            for name in names {
                let bundle = shared.resolver.borrow_mut().resolve_bundle(&name);
                shared.load_later(bundle.into_iter().flat_map(IndexMap::into_values));
            }
            Ok(())
        });
    }

    /// An asset that is loaded. `None` with a warning if there is none with this name and type.
    pub fn get<T: FromAsset>(&self, name: &str) -> Option<T> {
        let cache = self.shared().cache.borrow();
        let asset = cache.get(name);
        if asset.is_none() {
            log::warn!("[Assets] {} was not found in the cache", url::shorten(name));
        }
        match T::convert(name, Some(asset?)) {
            Ok(asset) => Some(asset),
            Err(error) => {
                log::warn!("[Assets] {}: {error}", url::shorten(name));
                None
            }
        }
    }

    /// Whether an asset is loaded.
    pub fn has(&self, name: &str) -> bool {
        self.shared().cache.borrow().has(name)
    }

    /// Stores something under a name for [`Assets::get`]. It is not unloaded by [`Assets::unload`].
    pub fn set(&self, name: impl Into<String>, asset: &Asset) {
        if matches!(asset, Asset::CustomWithTextures { .. }) {
            // The caller may have destroyed one of the textures before registering the asset.
            self.shared().seen_releases.set(None);
        }
        self.shared().cache.borrow_mut().set(&[name.into()], asset);
    }

    /// Forgets an asset and frees its textures or fonts, or empties its graphics context. If it is still being
    /// loaded, this waits until then.
    pub fn unload(&self, name: &str) -> Loading<()> {
        self.unload_all([name])
    }

    pub fn unload_all<N: Into<String>>(&self, names: impl IntoIterator<Item = N>) -> Loading<()> {
        let names: Vec<String> = names.into_iter().map(Into::into).collect();
        let shared = self.shared().clone();
        Loading::new(
            self.spawn(async move {
                shared.ensure_init().await;
                let assets = shared.resolve(&names);
                shared.unload_resolved(assets).await
            }),
            Ok,
        )
    }

    /// Unloads the assets of a bundle.
    pub fn unload_bundle(&self, name: &str) -> Loading<()> {
        let name = name.to_owned();
        let shared = self.shared().clone();
        Loading::new(
            self.spawn(async move {
                shared.ensure_init().await;
                let bundle = shared.resolver.borrow_mut().resolve_bundle(&name);
                shared.unload_resolved(bundle.unwrap_or_default()).await
            }),
            Ok,
        )
    }

    /// Unloads everything, cancels what is being loaded and forgets all options and names, but no parsers.
    pub fn reset(&self) {
        let shared = self.shared();
        shared.cancel();
        shared.resolver.borrow_mut().reset();
        shared.cache.borrow_mut().reset();
        shared.load_options.take();
        shared.init.take();
        shared.detection.take();
        shared.unload_everything();
        #[cfg(target_arch = "wasm32")]
        shared.start_pump();
    }

    /// Adds what has arrived to the texture library, and lets tasks go on. To be called once per frame.
    /// Costs almost nothing if nothing is being loaded.
    ///
    /// Notices textures that were destroyed in the library as well, so that they can be loaded again.
    pub fn update<'a>(&self, stores: impl Into<AssetStores<'a>>) {
        self.shared().update(&mut stores.into());
    }

    /// Waits for a future while calling [`Assets::update`] whenever there is something to do.
    ///
    /// ```no_run
    /// # use rpixi::assets::{AssetError, Assets, AssetStores};
    /// # use rpixi_core::interface::{Texture, TextureLibrary};
    /// # async fn example(assets: Assets, textures: &mut TextureLibrary) -> Result<(), AssetError> {
    /// let bunny: Texture = assets.complete(textures, assets.load("bunny.png")).await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn complete<'a, F: Future>(
        &self,
        stores: impl Into<AssetStores<'a>>,
        future: F,
    ) -> F::Output {
        let mut stores = stores.into();
        let mut future = pin!(future);
        let shared = self.shared();
        std::future::poll_fn(|cx| {
            let queue = &shared.tasks.queue;
            queue.set_driver(Some(cx.waker()));
            shared.update(&mut stores);
            let result = future.as_mut().poll(cx);
            if result.is_ready() {
                queue.set_driver(None);
            } else if shared.has_work() {
                cx.waker().wake_by_ref();
            }
            result
        })
        .await
    }

    /// Like [`Assets::complete`] for code that is not `async`.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn block_on<'a, F: Future>(
        &self,
        stores: impl Into<AssetStores<'a>>,
        future: F,
    ) -> F::Output {
        pollster::block_on(self.complete(stores, future))
    }

    /// The same as [`Assets::on_ready`] for the application, so that nobody can take its place.
    pub(crate) fn wake_app(&self, callback: impl Fn() + Send + Sync + 'static) {
        let queue = &self.shared().tasks.queue;
        queue.set_app(std::sync::Arc::new(callback));
    }

    /// Runs a function whenever [`Assets::update`] has something to do, for programs that call it themselves but do not
    /// draw all the time. It may run on any thread, and replaces the one before. An [`App`](crate::app::App) does not
    /// need it.
    pub fn on_ready(&self, callback: impl Fn() + Send + Sync + 'static) {
        self.shared()
            .tasks
            .queue
            .set_callback(std::sync::Arc::new(callback));
    }

    /// Lets assets use a file that is in memory already, such as one from `include_bytes!`. Everything that
    /// refers to its URL finds it, such as a spritesheet to its image.
    pub fn add_file(&self, url: &str, bytes: impl Into<Bytes>) {
        let url = self.absolute(url);
        self.shared().files.borrow_mut().insert(url, bytes.into());
    }

    /// Whatever was loaded from the file stays.
    pub fn remove_file(&self, url: &str) {
        let url = self.absolute(url);
        self.shared().files.borrow_mut().remove(&url);
    }

    fn absolute(&self, url: &str) -> String {
        let shared = self.shared();
        let page = shared.platform.base_url();
        let resolver = shared.resolver.borrow();
        path::to_absolute(url, resolver.base_path(), resolver.root_path(), &page)
    }

    pub fn set_preferences(&self, preferences: AssetsPreferences) {
        self.shared().preferences.set(preferences);
    }

    pub fn set_limits(&self, limits: AssetLimits) {
        self.shared().limits.set(limits);
    }

    /// Adds a kind of files, such as compressed textures or skeletons.
    pub fn add_parser(&self, parser: impl LoaderParser + 'static) {
        self.insert_parser(Rc::new(parser));
    }

    fn insert_parser(&self, parser: Rc<dyn LoaderParser>) {
        let mut parsers = self.shared().parsers.borrow_mut();
        let names = [parser.id(), parser.name()];
        let is_taken = |name: &str| !name.is_empty() && names.contains(&name);
        if parsers
            .iter()
            .any(|known| is_taken(known.id()) || is_taken(known.name()))
        {
            log::warn!("[Assets] parser id conflict \"{}\"", parser.id());
        }
        let priority = parser.priority();
        let at = parsers.partition_point(|known| known.priority() >= priority);
        parsers.insert(at, parser);
    }

    /// The parser must not use [`Assets`] itself, like all of those below.
    pub fn add_resolve_parser(&self, parser: impl ResolveParser + 'static) {
        let mut resolver = self.shared().resolver.borrow_mut();
        resolver.add_parser(Rc::new(parser));
    }

    pub fn add_cache_parser(&self, parser: impl CacheParser + 'static) {
        self.shared().cache.borrow_mut().add_parser(Rc::new(parser));
    }

    /// Has to come before [`Assets::init`].
    pub fn add_detection(&self, detection: impl FormatDetection + 'static) {
        let mut detections = self.shared().detections.borrow_mut();
        let priority = detection.priority();
        let at = detections.partition_point(|known| known.priority() >= priority);
        detections.insert(at, Rc::new(detection));
    }

    /// Tells which compressed textures the renderer can show. From then on, assets that have files with such textures use
    /// these before all others, and files with other ones fail to load. Nobody else needs to call this, because an
    /// [`App`](crate::app::App) does it, also when it gets a new device.
    ///
    /// Assets that are loaded already stay as they are.
    pub fn set_texture_compressions(&self, supported: &[TextureCompression]) {
        let shared = self.shared();
        if !shared.compressions.set(supported) {
            return;
        }
        // Whatever is loaded next waits for this.
        let previous = shared.init.borrow().clone();
        if let Some(previous) = previous {
            let (completer, promise) = Promise::new();
            shared.init.replace(Some(promise));
            let detecting = shared.clone();
            shared.tasks.spawn_into(completer, async move {
                let result = previous.await;
                detecting.detect().await;
                result
            });
            #[cfg(target_arch = "wasm32")]
            shared.start_pump();
        }
    }

    /// Adds preferences for files, see [`Resolver::prefer`].
    pub fn prefer(&self, order: PreferOrder) {
        self.shared().resolver.borrow_mut().prefer(order);
    }

    /// The file that is chosen for an asset.
    pub fn resolve(&self, name: &str) -> Rc<ResolvedAsset> {
        self.shared().resolver.borrow_mut().resolve(name)
    }

    /// Whether an asset with this name was added.
    pub fn is_added(&self, name: &str) -> bool {
        self.shared().resolver.borrow().has_key(name)
    }

    /// Access to files and decoders for code that needs neither names nor the cache.
    pub fn context(&self) -> LoadContext {
        LoadContext {
            shared: self.shared().clone(),
            parent: None,
            owner: None,
        }
    }
}

impl Shared {
    /// Waits until the options are set. What went wrong with them is for whoever called [`Assets::init`].
    async fn ensure_init(self: &Rc<Self>) {
        self.start_init(AssetsOptions::default()).await.ok();
    }

    /// Only the first call has an effect.
    fn start_init(self: &Rc<Self>, options: AssetsOptions) -> Promise<()> {
        if let Some(promise) = &*self.init.borrow() {
            return promise.clone();
        }
        let (completer, promise) = Promise::new();
        self.init.replace(Some(promise.clone()));
        let shared = self.clone();
        self.tasks
            .spawn_into(completer, async move { shared.init(options).await });
        promise
    }

    async fn init(self: &Rc<Self>, options: AssetsOptions) -> Result<(), AssetError> {
        let mut result = Ok(());
        {
            let mut resolver = self.resolver.borrow_mut();
            if let Some(params) = options.default_search_params {
                resolver.set_default_search_params(params);
            }
            if options.base_path.is_some() {
                resolver.set_base_path(options.base_path);
            }
            if let Some(identifier) = options.bundle_identifier {
                result = resolver.set_bundle_identifier(identifier);
            }
        }
        if let (Ok(()), Some(manifest)) = (&result, options.manifest) {
            result = self.load_manifest(manifest).await;
        }
        if let Err(error) = &result {
            log::warn!("[Assets] the manifest is missing: {error}");
        }
        let mut resolutions = options.texture_preference.resolution;
        if resolutions.is_empty() {
            resolutions.push(1.0);
        }
        self.detection.replace(Detection {
            formats: options.texture_preference.format,
            resolutions,
            skip_tests: options.skip_detections,
            preferences: None,
        });
        self.detect().await;
        if let Some(preferences) = options.preferences {
            self.preferences.set(preferences);
        }
        self.load_options
            .replace_with(|defaults| options.load_options.or(defaults));
        result
    }

    async fn load_manifest(self: &Rc<Self>, manifest: ManifestSource) -> Result<(), AssetError> {
        let manifest = match manifest {
            ManifestSource::Manifest(manifest) => manifest,
            ManifestSource::Url(url) => {
                let asset = url.as_str().into();
                let loading = self.load_initialized(vec![asset], LoadOptions::default());
                let json = loading.await?.get::<Rc<serde_json::Value>>(&url)?;
                AssetsManifest::from_json(Rc::unwrap_or_clone(json))?
            }
        };
        self.resolver.borrow_mut().add_manifest(manifest);
        Ok(())
    }

    /// Tells the resolver which files to prefer. Replaces what it was told before.
    async fn detect(&self) {
        let detection = self.detection.borrow().clone();
        let formats = self
            .detect_formats(detection.formats, detection.skip_tests)
            .await;
        let order = PreferOrder::default()
            .with("format", formats)
            .with("resolution", detection.resolutions);
        let mut resolver = self.resolver.borrow_mut();
        let at = resolver.prefer_at(detection.preferences, order);
        self.detection.borrow_mut().preferences = Some(at);
    }

    /// The formats to prefer, best first.
    async fn detect_formats(&self, mut formats: Vec<String>, skip_tests: bool) -> Vec<String> {
        let detections = self.detections.borrow().clone();
        for detection in detections {
            formats = if skip_tests || detection.test(&*self.platform).await {
                detection.add(formats)
            } else {
                detection.remove(formats)
            };
        }
        let mut unique = Vec::with_capacity(formats.len());
        for format in formats {
            if !unique.contains(&format) {
                unique.push(format);
            }
        }
        unique
    }

    fn resolve(&self, names: &[String]) -> IndexMap<String, Rc<ResolvedAsset>> {
        let mut resolver = self.resolver.borrow_mut();
        names
            .iter()
            .map(|name| (name.clone(), resolver.resolve(name)))
            .collect()
    }

    async fn load_unresolved(
        self: Rc<Self>,
        assets: Vec<UnresolvedAsset>,
        options: LoadOptions,
    ) -> Result<LoadedAssets, AssetError> {
        self.ensure_init().await;
        self.load_initialized(assets, options).await
    }

    async fn load_initialized(
        self: &Rc<Self>,
        assets: Vec<UnresolvedAsset>,
        options: LoadOptions,
    ) -> Result<LoadedAssets, AssetError> {
        let mut names = Vec::with_capacity(assets.len());
        for asset in assets {
            let mut aliases = Resolver::aliases(&asset);
            let mut resolver = self.resolver.borrow_mut();
            if aliases.is_empty() {
                return Err(AssetError::NoSource);
            }
            if aliases.iter().any(|alias| !resolver.has_key(alias)) {
                if asset.src.is_none() {
                    return Err(AssetError::NoSource);
                }
                resolver.add(asset);
            }
            names.push(aliases.swap_remove(0));
        }
        let assets = self.resolve(&names);
        self.load_resolved(assets, options).await
    }

    async fn load_resolved(
        self: &Rc<Self>,
        assets: IndexMap<String, Rc<ResolvedAsset>>,
        options: LoadOptions,
    ) -> Result<LoadedAssets, AssetError> {
        let mut unique: Vec<Rc<ResolvedAsset>> = Vec::with_capacity(assets.len());
        let mut seen = std::collections::HashSet::new();
        for asset in assets.into_values() {
            if seen.insert(Rc::as_ptr(&asset)) {
                unique.push(asset);
            }
        }
        self.set_background_active(false);
        let files = self.load_files(None, unique.clone(), options).await;
        self.set_background_active(true);
        let files = files?;
        let mut loaded = IndexMap::with_capacity(unique.len());
        let page = self.platform.base_url();
        for resolved in unique {
            let asset = files.get(&resolved.src).cloned().flatten();
            let mut keys = Vec::with_capacity(resolved.alias.len() + 1);
            keys.push(resolved.src.clone());
            for alias in &resolved.alias {
                if !keys.contains(alias) {
                    keys.push(alias.clone());
                }
            }
            if let Some(asset) = &asset
                && self.should_cache(&page, &resolved.src, asset)
            {
                self.cache.borrow_mut().set(&keys, asset);
            }
            for key in keys {
                loaded.insert(key, asset.clone());
            }
        }
        Ok(LoadedAssets(loaded))
    }

    async fn load_bundles(
        self: Rc<Self>,
        names: Vec<String>,
        options: LoadOptions,
    ) -> Result<IndexMap<String, LoadedAssets>, AssetError> {
        self.ensure_init().await;
        let mut bundles = Vec::with_capacity(names.len());
        for name in names {
            let assets = self.resolver.borrow_mut().resolve_bundle(&name);
            if let Some(assets) = assets {
                bundles.push((name, assets));
            }
        }
        let mut weights = Vec::with_capacity(bundles.len());
        for (_, assets) in &bundles {
            let mut seen = std::collections::HashSet::new();
            let unique = assets
                .values()
                .filter(|asset| seen.insert(Rc::as_ptr(asset)));
            weights.push(unique.map(|asset| asset.weight()).sum::<f64>());
        }
        let total: f64 = weights.iter().sum();
        let done = Rc::new(RefCell::new(vec![0.0; bundles.len()]));
        let on_progress = options
            .on_progress
            .clone()
            .or_else(|| self.load_options.borrow().on_progress.clone());
        let (names, loading): (Vec<_>, Vec<_>) = bundles
            .into_iter()
            .zip(weights)
            .enumerate()
            .map(|(index, ((name, assets), weight))| {
                let mut options = options.clone();
                if let Some(on_progress) = on_progress.clone() {
                    let done = done.clone();
                    options = options.with_progress(move |progress| {
                        let sum: f64 = {
                            let mut done = done.borrow_mut();
                            done[index] = progress * weight;
                            done.iter().sum()
                        };
                        on_progress((sum / total).min(1.0));
                    });
                }
                let shared = self.clone();
                let loading = self
                    .tasks
                    .spawn(async move { shared.load_resolved(assets, options).await });
                (name, loading)
            })
            .unzip();
        Ok(names.into_iter().zip(all(loading).await?).collect())
    }

    async fn unload_resolved(
        self: &Rc<Self>,
        assets: IndexMap<String, Rc<ResolvedAsset>>,
    ) -> Result<(), AssetError> {
        let assets = self.files_to_unload(assets.into_values());
        let mut unloading = Vec::with_capacity(assets.len());
        for asset in assets.values() {
            self.cache.borrow_mut().remove(&asset.src);
        }
        for asset in assets.into_values() {
            let file = self.clone().unload_file(asset, None);
            unloading.push(self.tasks.spawn(file));
        }
        all(unloading).await?;
        Ok(())
    }

    fn update(self: &Rc<Self>, stores: &mut AssetStores<'_>) {
        // A bound, in case that an application loads something new whenever something is loaded.
        for _ in 0..32 {
            if !self.has_work() {
                break;
            }
            self.tasks.queue.start_work();
            self.tasks.run_ready();
            self.run_commits(stores);
        }
        self.forget_destroyed(stores);
    }
}

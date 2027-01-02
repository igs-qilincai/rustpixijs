// Ported from PixiJS v8.24.0 src/assets/loader/Loader.ts (MIT, see THIRD_PARTY_NOTICES.md).

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};
use std::time::Duration;

use indexmap::IndexMap;
use rpixi_core::interface::{Texture, TextureDescriptor, TextureFormat};

use super::image::ImageData;
use super::state::Shared;
use super::task::{Completer, Promise, all, yield_now};
use super::url::{decode_data_url, has_extension, is_font, shorten};
use super::{
    Asset, AssetError, AssetLimits, AssetStores, Bytes, DecodeOptions, LocalFuture, ResolvedAsset,
    SvgOptions, path, woff,
};

/// Reads one kind of asset.
///
/// The futures cannot borrow anything. Whatever they need of the parser or the arguments has to be cloned
/// before. The texture library is only available in [`LoadContext::commit`].
pub trait LoaderParser {
    /// Name of the parser for [`UnresolvedAsset::parser`](super::UnresolvedAsset::parser).
    fn id(&self) -> &str;

    /// Another name, which old manifests use as `loadParser`.
    fn name(&self) -> &str {
        ""
    }

    /// Parsers with a higher priority are asked first. The parsers of rpixi use 0 for general formats, 1 for
    /// those that share an extension with others, and 2 for images.
    fn priority(&self) -> i32 {
        -1
    }

    /// Whether [`LoaderParser::load`] can load the URL.
    fn test(&self, _url: &str, _asset: &ResolvedAsset) -> bool {
        false
    }

    fn load(
        &self,
        url: &str,
        _asset: &Rc<ResolvedAsset>,
        _ctx: &LoadContext,
    ) -> LocalFuture<Result<Asset, AssetError>> {
        let message = format!("{} cannot load {}", self.id(), shorten(url));
        Box::pin(std::future::ready(Err(AssetError::Unsupported(message))))
    }

    /// Whether [`LoaderParser::parse`] can turn what another parser loaded into something better.
    fn test_parse(&self, _asset: &Asset, _resolved: &ResolvedAsset) -> bool {
        false
    }

    fn parse(
        &self,
        asset: Asset,
        _resolved: &Rc<ResolvedAsset>,
        _ctx: &LoadContext,
    ) -> LocalFuture<Result<Asset, AssetError>> {
        Box::pin(std::future::ready(Ok(asset)))
    }

    /// Frees what the asset holds, such as textures.
    fn unload(
        &self,
        _asset: Asset,
        _resolved: &Rc<ResolvedAsset>,
        _ctx: &LoadContext,
    ) -> LocalFuture<Result<(), AssetError>> {
        Box::pin(std::future::ready(Ok(())))
    }
}

/// What to do when an asset cannot be loaded.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LoadStrategy {
    /// The whole call fails.
    #[default]
    Throw,
    /// The asset is missing in the result.
    Skip,
    /// Tries again a few times before the whole call fails.
    Retry,
}

type OnError = Rc<dyn Fn(&AssetError, &ResolvedAsset)>;

/// Options of a call. What is `None` comes from [`AssetsOptions::load_options`](super::AssetsOptions).
///
/// Callbacks run between frames, never within the call that starts to load.
#[derive(Clone, Default)]
pub struct LoadOptions {
    /// Gets the share that is done, up to 1.
    pub on_progress: Option<Rc<dyn Fn(f64)>>,
    /// Runs for every failed attempt.
    pub on_error: Option<OnError>,
    pub strategy: Option<LoadStrategy>,
    /// How many more attempts [`LoadStrategy::Retry`] makes. 3 by default.
    pub retry_count: Option<u32>,
    /// Time between attempts. 250 ms by default.
    pub retry_delay: Option<Duration>,
}

impl LoadOptions {
    pub fn on_progress(callback: impl Fn(f64) + 'static) -> Self {
        Self::default().with_progress(callback)
    }

    pub fn with_progress(mut self, callback: impl Fn(f64) + 'static) -> Self {
        self.on_progress = Some(Rc::new(callback));
        self
    }

    pub fn with_error(mut self, callback: impl Fn(&AssetError, &ResolvedAsset) + 'static) -> Self {
        self.on_error = Some(Rc::new(callback));
        self
    }

    pub fn with_strategy(mut self, strategy: LoadStrategy) -> Self {
        self.strategy = Some(strategy);
        self
    }

    pub fn with_retries(mut self, count: u32, delay: Duration) -> Self {
        self.strategy = Some(LoadStrategy::Retry);
        self.retry_count = Some(count);
        self.retry_delay = Some(delay);
        self
    }

    /// Fills what is missing.
    pub(super) fn or(self, defaults: &Self) -> Self {
        Self {
            on_progress: self.on_progress.or_else(|| defaults.on_progress.clone()),
            on_error: self.on_error.or_else(|| defaults.on_error.clone()),
            strategy: self.strategy.or(defaults.strategy),
            retry_count: self.retry_count.or(defaults.retry_count),
            retry_delay: self.retry_delay.or(defaults.retry_delay),
        }
    }
}

/// A file that is being loaded or was loaded.
pub(super) struct Entry {
    pub promise: Promise<Option<Asset>>,
    /// Who unloads the asset.
    parser: RefCell<Option<Rc<dyn LoaderParser>>>,
    /// The resolver choices that requested this URL. Loading it directly is a separate request.
    choices: RefCell<Vec<Weak<ResolvedAsset>>>,
    /// Ordinary loads of a URL still share one explicit unload.
    independent: Cell<bool>,
    /// Clones of a parser context must stop acquiring dependencies before cleanup begins.
    parsing: Cell<bool>,
    /// Each parent that acquired this file, plus one reservation for each request in progress.
    users: Cell<usize>,
    dependencies: RefCell<Vec<Dependency>>,
}

/// A URL can be reloaded before the last user releases the previous version.
struct Dependency {
    url: Rc<str>,
    asset: Rc<ResolvedAsset>,
    entry: Weak<Entry>,
}

impl Entry {
    fn retain(&self, url: &Rc<str>, asset: &Rc<ResolvedAsset>, entry: &Rc<Entry>) {
        let mut dependencies = self.dependencies.borrow_mut();
        if dependencies
            .iter()
            .any(|dependency| dependency.entry.as_ptr() == Rc::as_ptr(entry))
        {
            return;
        }
        entry.users.set(entry.users.get() + 1);
        dependencies.push(Dependency {
            url: url.clone(),
            asset: asset.clone(),
            entry: Rc::downgrade(entry),
        });
    }

    fn requested_by(&self, asset: &Rc<ResolvedAsset>) -> bool {
        self.choices
            .borrow()
            .iter()
            .any(|choice| choice.as_ptr() == Rc::as_ptr(asset))
    }

    fn remember(&self, asset: &Rc<ResolvedAsset>) {
        if !self.requested_by(asset) {
            let mut choices = self.choices.borrow_mut();
            choices.retain(|choice| choice.strong_count() != 0);
            choices.push(Rc::downgrade(asset));
        }
    }
}

/// Files by URL, in any state. `undefined` in PixiJS is `None` here.
type Loaded = IndexMap<String, Option<Asset>>;

impl Shared {
    pub(super) fn absolute(&self, url: &str) -> String {
        path::to_absolute(url, None, None, &self.platform.base_url())
    }

    /// Starts to load the files at once, and those that are loaded already are ready at once.
    pub(super) fn load_files(
        self: &Rc<Self>,
        parent: Option<&Rc<str>>,
        assets: Vec<Rc<ResolvedAsset>>,
        options: LoadOptions,
    ) -> impl Future<Output = Result<Loaded, AssetError>> + 'static {
        let options = options.or(&self.load_options.borrow());
        let total: f64 = assets.iter().map(|asset| asset.weight()).sum();
        let done = Rc::new(Cell::new(0.0));
        let page = self.platform.base_url();
        let mut sources = Vec::with_capacity(assets.len());
        let mut promises = Vec::with_capacity(assets.len());
        for asset in assets {
            sources.push(asset.src.clone());
            let url: Rc<str> = path::to_absolute(&asset.src, None, None, &page).into();
            let weight = asset.weight();
            let done = done.clone();
            let on_progress = options.on_progress.clone();
            let file = self
                .clone()
                .load_file(parent.cloned(), None, url, asset, options.clone());
            promises.push(self.tasks.spawn(async move {
                let asset = file.await?;
                done.set(done.get() + weight);
                if let Some(on_progress) = on_progress {
                    on_progress((done.get() / total).min(1.0));
                }
                Ok(asset)
            }));
        }
        async move {
            let assets = all(promises).await?;
            Ok(sources.into_iter().zip(assets).collect())
        }
    }

    async fn load_file(
        self: Rc<Self>,
        parent: Option<Rc<str>>,
        owner: Option<Rc<Entry>>,
        url: Rc<str>,
        asset: Rc<ResolvedAsset>,
        options: LoadOptions,
    ) -> Result<Option<Asset>, AssetError> {
        let strategy = options.strategy.unwrap_or_default();
        let mut attempts_left = match strategy {
            LoadStrategy::Retry => options.retry_count.unwrap_or(3),
            _ => 0,
        };
        let delay = options.retry_delay.unwrap_or(Duration::from_millis(250));
        let mut has_waited = options.on_progress.is_none() && options.on_error.is_none();
        loop {
            let parent_active = || match (&owner, &parent) {
                (Some(owner), Some(parent)) => {
                    owner.parsing.get() && self.is_current(parent, owner)
                }
                _ => true,
            };
            if !parent_active() {
                return Err(AssetError::Cancelled);
            }
            let mut request = self.request(parent.as_ref(), &url, &asset, owner.is_some())?;
            let entry = &request.entry;
            let was_loaded = entry.promise.is_finished();
            if !std::mem::replace(&mut has_waited, true) {
                yield_now().await;
            }
            let loaded = entry.promise.clone().await;
            request.waiting.take();
            let entry = &request.entry;
            let error = match loaded {
                Ok(loaded) => {
                    if was_loaded
                        && loaded
                            .as_ref()
                            .is_some_and(|asset| asset.uses_texture(|_| true))
                    {
                        // Someone may have destroyed it since then.
                        let shared = self.clone();
                        self.commit(move |stores| {
                            shared.forget_destroyed(stores);
                            Ok(())
                        })
                        .await?;
                        if !self.is_current(&url, entry) {
                            continue;
                        }
                    }
                    if let Some(owner) = &owner {
                        if !parent_active() {
                            return Err(AssetError::Cancelled);
                        }
                        owner.retain(&url, &asset, entry);
                    }
                    return Ok(loaded);
                }
                Err(error) => error,
            };
            // This promise itself failed. A rejected wait never reaches here.
            self.forget(&url, entry);
            drop(request);
            if let Some(on_error) = &options.on_error {
                on_error(&error, &asset);
            }
            if attempts_left > 0 {
                attempts_left -= 1;
                self.platform.sleep(delay).await;
                continue;
            }
            if strategy == LoadStrategy::Skip {
                return Ok(None);
            }
            return Err(AssetError::Load {
                url: shorten(&url).into_owned(),
                source: error.into(),
            });
        }
    }

    fn begin_wait<'a>(
        &'a self,
        parent: Option<&'a Rc<str>>,
        url: &'a Rc<str>,
        entry: Option<&Entry>,
    ) -> Result<Option<Wait<'a>>, AssetError> {
        let Some(parent) = parent else {
            return Ok(None);
        };
        if entry.is_some_and(|entry| entry.promise.is_finished()) {
            return Ok(None);
        }
        if self.waits.borrow().leads_to(url, parent) {
            return Err(AssetError::Cycle(shorten(url).into_owned()));
        }
        self.waits.borrow_mut().add(parent, url);
        Ok(Some(Wait {
            shared: self,
            parent,
            url,
        }))
    }

    /// Reserve the request and register its wait before a parser can run synchronously and reenter the loader.
    fn request<'a>(
        self: &'a Rc<Self>,
        parent: Option<&'a Rc<str>>,
        url: &'a Rc<str>,
        asset: &'a Rc<ResolvedAsset>,
        temporary: bool,
    ) -> Result<Request<'a>, AssetError> {
        let existing = self.entries.borrow().get(&**url).cloned();
        let waiting = self.begin_wait(parent, url, existing.as_deref())?;
        let mut start = None;
        let entry = existing.unwrap_or_else(|| {
            let (completer, promise) = Promise::new();
            start = Some(completer);
            let entry = Rc::new(Entry {
                promise,
                parser: RefCell::new(None),
                choices: RefCell::default(),
                independent: Cell::new(false),
                parsing: Cell::new(true),
                users: Cell::new(0),
                dependencies: RefCell::default(),
            });
            self.entries
                .borrow_mut()
                .insert(url.to_string(), entry.clone());
            entry
        });
        if temporary {
            entry.users.set(entry.users.get() + 1);
        } else {
            entry.independent.set(true);
        }
        if self.resolver.borrow().choices(asset).is_some() {
            entry.remember(asset);
        }
        let request = Request {
            shared: self,
            url,
            asset,
            entry,
            waiting,
            temporary,
        };
        if let Some(completer) = start {
            self.start(completer, url.clone(), asset.clone(), request.entry.clone());
        }
        Ok(request)
    }

    fn start(
        self: &Rc<Self>,
        completer: Completer<Option<Asset>>,
        url: Rc<str>,
        asset: Rc<ResolvedAsset>,
        entry: Rc<Entry>,
    ) {
        let shared = self.clone();
        self.tasks.spawn_into(completer, async move {
            let ctx = LoadContext {
                shared,
                parent: Some(url.clone()),
                owner: Some(Rc::downgrade(&entry)),
            };
            let Some(parser) = ctx.shared.find_parser(&url, &asset) else {
                log::warn!(
                    "[Assets] {} could not be loaded as we don't know how to parse it, ensure the correct parser \
                     has been added",
                    shorten(&url)
                );
                return match missing_feature(&url) {
                    Some(feature) => Err(AssetError::Unsupported(format!(
                        "this build cannot load {}, it needs the feature `{feature}`",
                        shorten(&url)
                    ))),
                    None => Ok(None),
                };
            };
            let parsed = async {
                let mut result = parser.load(&url, &asset, &ctx).await?;
                *entry.parser.borrow_mut() = Some(parser);
                let parsers = ctx.shared.parsers.borrow().clone();
                for parser in parsers {
                    if parser.test_parse(&result, &asset) {
                        result = parser.parse(result, &asset, &ctx).await?;
                        *entry.parser.borrow_mut() = Some(parser);
                    }
                }
                if let Asset::CustomWithTextures { textures, .. } = &result && !textures.is_empty() {
                    let textures = textures.clone();
                    let valid = ctx.commit(move |stores| {
                        Ok(textures.iter().all(|id| stores.textures.contains(*id)))
                    }).await?;
                    if !valid {
                        return Err(AssetError::Missing(shorten(&url).into_owned()));
                    }
                }
                Ok(Some(result))
            }.await;
            entry.parsing.set(false);
            if parsed.is_err() {
                // Report the original parser error, even if releasing another file fails.
                let _ = all(ctx.shared.release_dependencies(&entry, Some(&url))).await;
            }
            parsed
        });
    }

    fn find_parser(&self, url: &str, asset: &ResolvedAsset) -> Option<Rc<dyn LoaderParser>> {
        let parsers = self.parsers.borrow().clone();
        if let Some(name) = asset.parser.as_deref().filter(|name| !name.is_empty()) {
            // With PixiJS, the last one replaces the others in a table.
            let mut latest = parsers.iter().rev();
            let named = latest.find(|parser| parser.id() == name || parser.name() == name);
            if named.is_some() {
                return named.cloned();
            }
            log::warn!(
                "[Assets] specified load parser \"{name}\" not found while loading {}",
                shorten(url)
            );
        }
        parsers.into_iter().find(|parser| parser.test(url, asset))
    }

    fn is_current(&self, url: &str, entry: &Rc<Entry>) -> bool {
        let entries = self.entries.borrow();
        entries
            .get(url)
            .is_some_and(|known| Rc::ptr_eq(known, entry))
    }

    /// The load may have finished after its explicit unload. A shared dependency can keep that version
    /// alive, but the old request must not put its aliases back into the cache.
    pub(super) fn should_cache(&self, page: &str, src: &str, loaded: &Asset) -> bool {
        let url = path::to_absolute(src, None, None, page);
        self.entries.borrow().get(&url).is_some_and(|entry| {
            entry.independent.get()
                && matches!(entry.promise.result(), Some(Ok(Some(known))) if known.same_as(loaded))
        })
    }

    /// Forgets a file, unless it was replaced by another attempt.
    fn forget(&self, url: &str, entry: &Rc<Entry>) {
        if self.is_current(url, entry) {
            self.entries.borrow_mut().remove(url);
        }
    }

    /// Runs a function with the texture library in the next update.
    fn commit<T: Clone + 'static>(
        &self,
        change: impl FnOnce(&mut AssetStores<'_>) -> Result<T, AssetError> + 'static,
    ) -> Promise<T> {
        let (completer, promise) = Promise::new();
        self.commits
            .borrow_mut()
            .push_back(Box::new(move |stores: &mut AssetStores<'_>| {
                completer.complete(change(stores));
            }));
        self.tasks.queue.notify();
        promise
    }

    /// Forgets all files and frees what they hold.
    pub(super) fn unload_everything(self: &Rc<Self>) {
        for (url, entry) in self.entries.take() {
            let parser = entry.parser.borrow().clone();
            let (Some(Ok(Some(loaded))), Some(parser)) = (entry.promise.result(), parser) else {
                continue;
            };
            let ctx = LoadContext {
                shared: self.clone(),
                parent: None,
                owner: None,
            };
            let asset = Rc::new(ResolvedAsset::new(url, super::AssetData::default()));
            self.tasks
                .spawn(async move { parser.unload(loaded, &asset, &ctx).await });
        }
        // Those whose loading was cancelled.
        let shared = self.clone();
        self.commit(move |stores| {
            for (id, _) in shared.origins.take() {
                stores.textures.destroy(id);
            }
            Ok(())
        });
    }

    /// Preferences can change while a file is loading or after it has been cached. Unload all
    /// versions requested through these aliases, without unloading an unrelated choice of URL.
    pub(super) fn files_to_unload(
        &self,
        assets: impl Iterator<Item = Rc<ResolvedAsset>>,
    ) -> IndexMap<String, Rc<ResolvedAsset>> {
        // A custom platform can call back into Assets.
        let page = self.platform.base_url();
        let resolver = self.resolver.borrow();
        let entries = self.entries.borrow();
        let mut files = IndexMap::new();
        for asset in assets {
            let Some(choices) = resolver.choices(&asset) else {
                files.insert(asset.src.clone(), asset);
                continue;
            };
            for choice in choices {
                let url = path::to_absolute(&choice.src, None, None, &page);
                let Some(entry) = entries.get(&url) else {
                    continue;
                };
                if entry.requested_by(choice) {
                    files.insert(choice.src.clone(), choice.clone());
                }
            }
        }
        files
    }

    /// Waits until the file is loaded, forgets it and frees what it holds. Unknown files are ignored.
    pub(super) async fn unload_file(
        self: Rc<Self>,
        asset: Rc<ResolvedAsset>,
        parent: Option<Rc<str>>,
    ) -> Result<(), AssetError> {
        let url = self.absolute(&asset.src);
        let Some(entry) = self.entries.borrow().get(&url).cloned() else {
            return Ok(());
        };
        self.unload_entry(url.into(), asset, entry, parent, true)
            .await
    }

    pub(super) fn release_dependencies(
        self: &Rc<Self>,
        owner: &Entry,
        waiting: Option<&Rc<str>>,
    ) -> Vec<Promise<()>> {
        owner
            .dependencies
            .take()
            .into_iter()
            .filter_map(|dependency| {
                let entry = dependency.entry.upgrade()?;
                self.release_user(&dependency.url, &dependency.asset, &entry, waiting)
            })
            .collect()
    }

    fn release_user(
        self: &Rc<Self>,
        url: &Rc<str>,
        asset: &Rc<ResolvedAsset>,
        entry: &Rc<Entry>,
        waiting: Option<&Rc<str>>,
    ) -> Option<Promise<()>> {
        entry.users.set(entry.users.get() - 1);
        if entry.users.get() > 0
            || entry.independent.get()
            || self.cancelling.get()
            || !self.is_current(url, entry)
        {
            return None;
        }
        let file = self.clone().unload_entry(
            url.clone(),
            asset.clone(),
            entry.clone(),
            waiting.cloned(),
            false,
        );
        Some(self.tasks.spawn(file))
    }

    async fn unload_entry(
        self: Rc<Self>,
        url: Rc<str>,
        asset: Rc<ResolvedAsset>,
        entry: Rc<Entry>,
        waiting: Option<Rc<str>>,
        explicit: bool,
    ) -> Result<(), AssetError> {
        let guard = self.begin_wait(waiting.as_ref(), &url, Some(&entry))?;
        if explicit {
            entry.independent.set(false);
        }
        let loaded = entry.promise.clone().await;
        drop(guard);
        if entry.independent.get() || entry.users.get() > 0 || !self.is_current(&url, &entry) {
            return loaded.map(drop);
        }
        self.forget(&url, &entry);
        let parser = entry.parser.borrow().clone();
        let result = if let (Some(loaded), Some(parser)) = (loaded?, parser) {
            // A failed parent waits for this cleanup. A load in unload() must not wait for that parent.
            let ctx = LoadContext {
                shared: self.clone(),
                parent: waiting.clone(),
                owner: None,
            };
            parser.unload(loaded, &asset, &ctx).await
        } else {
            Ok(())
        };
        result.and(
            all(self.release_dependencies(&entry, waiting.as_ref()))
                .await
                .map(drop),
        )
    }
}

/// A parser may abandon an in-flight dependency. Only a completed request becomes a durable parent reference.
struct Request<'a> {
    shared: &'a Rc<Shared>,
    url: &'a Rc<str>,
    asset: &'a Rc<ResolvedAsset>,
    entry: Rc<Entry>,
    waiting: Option<Wait<'a>>,
    temporary: bool,
}

struct Wait<'a> {
    shared: &'a Shared,
    parent: &'a Rc<str>,
    url: &'a Rc<str>,
}

impl Drop for Wait<'_> {
    fn drop(&mut self) {
        self.shared.waits.borrow_mut().remove(self.parent, self.url);
    }
}

impl Drop for Request<'_> {
    fn drop(&mut self) {
        self.waiting.take();
        if self.temporary {
            self.shared
                .release_user(self.url, self.asset, &self.entry, None);
        }
    }
}

/// The feature that has the parser for a file, if it is disabled.
fn missing_feature(url: &str) -> Option<&'static str> {
    if cfg!(not(feature = "basis")) && has_extension(url, &[".basis"]) {
        Some("basis")
    } else if cfg!(not(feature = "text")) && is_font(url) {
        Some("text")
    } else if cfg!(not(feature = "bitmap-text")) && has_extension(url, &[".fnt"]) {
        Some("bitmap-text")
    } else {
        None
    }
}

/// Which files wait for which other ones.
#[derive(Default)]
pub(super) struct Waits(Vec<(Rc<str>, Rc<str>)>);

impl Waits {
    fn add(&mut self, waiting: &Rc<str>, url: &Rc<str>) {
        self.0.push((waiting.clone(), url.clone()));
    }

    fn remove(&mut self, waiting: &Rc<str>, url: &Rc<str>) {
        // A reset can reuse both URLs before an old guard is dropped.
        let found = self
            .0
            .iter()
            .position(|(from, to)| Rc::ptr_eq(from, waiting) && Rc::ptr_eq(to, url));
        if let Some(index) = found {
            self.0.swap_remove(index);
        }
    }

    /// Whether `from` is `to` or waits for it, directly or not.
    fn leads_to(&self, from: &str, to: &str) -> bool {
        let mut open = vec![from];
        let mut known = vec![from];
        while let Some(url) = open.pop() {
            if url == to {
                return true;
            }
            for (_, next) in self.0.iter().filter(|(from, _)| **from == *url) {
                if !known.contains(&&**next) {
                    known.push(next);
                    open.push(next);
                }
            }
        }
        false
    }
}

/// What parsers can use. Clones refer to the same [`Assets`](super::Assets).
#[derive(Clone)]
pub struct LoadContext {
    pub(super) shared: Rc<Shared>,
    /// The file that is being loaded.
    pub(super) parent: Option<Rc<str>>,
    pub(super) owner: Option<Weak<Entry>>,
}

impl LoadContext {
    /// Reads a file: one that was added with [`Assets::add_file`](super::Assets::add_file), a data URL, or
    /// whatever the platform can reach.
    pub fn fetch(&self, url: &str) -> LocalFuture<Result<Bytes, AssetError>> {
        let limits = self.limits();
        if let Some(bytes) = self.shared.find_file(url) {
            return Box::pin(std::future::ready(Ok(bytes)));
        }
        if path::strip_prefix_ignoring_case(url, "data:").is_some() {
            let bytes = decode_data_url(url)
                .map(Bytes::from)
                .ok_or_else(|| AssetError::invalid("data URL", "it cannot be decoded"));
            return Box::pin(std::future::ready(bytes));
        }
        self.shared.platform.fetch(url, limits)
    }

    /// Reads a text file. Anything that is no UTF-8 is replaced, as in browsers.
    pub async fn fetch_text(&self, url: &str) -> Result<String, AssetError> {
        let bytes = self.fetch(url).await?;
        let text = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes);
        Ok(String::from_utf8_lossy(text).into_owned())
    }

    /// Decodes an image to sRGB with straight alpha, on another thread if possible.
    pub fn decode_image(
        &self,
        bytes: Bytes,
        is_premultiplied: bool,
    ) -> LocalFuture<Result<ImageData, AssetError>> {
        let options = DecodeOptions {
            is_premultiplied,
            limits: self.limits(),
        };
        self.shared.platform.decode_image(bytes, options)
    }

    /// Draws an SVG file into an image, on another thread if possible.
    pub fn draw_svg(
        &self,
        source: String,
        options: SvgOptions,
    ) -> LocalFuture<Result<ImageData, AssetError>> {
        self.shared.platform.draw_svg(source, options)
    }

    /// Decompresses WOFF and WOFF2 files, on another thread if possible. Other files stay as they are.
    pub fn decompress_font(&self, bytes: Bytes) -> LocalFuture<Result<Bytes, AssetError>> {
        if woff::format(&bytes).is_none() {
            return Box::pin(std::future::ready(Ok(bytes)));
        }
        self.shared.platform.decompress_font(bytes)
    }

    /// Waits without blocking anything.
    pub fn sleep(&self, duration: Duration) -> LocalFuture<()> {
        self.shared.platform.sleep(duration)
    }

    pub fn limits(&self) -> AssetLimits {
        self.shared.limits.get()
    }

    /// Whether the renderer can show textures in this format. `true` if it has not told what it can do.
    pub fn supports_format(&self, format: TextureFormat) -> bool {
        let compression = format.compression();
        compression.is_none_or(|compression| self.shared.compressions.allow(compression))
    }

    /// Runs a function with the texture library as soon as the application calls
    /// [`Assets::update`](super::Assets::update).
    pub fn commit<T: Clone + 'static>(
        &self,
        change: impl FnOnce(&mut AssetStores<'_>) -> Result<T, AssetError> + 'static,
    ) -> impl Future<Output = Result<T, AssetError>> + 'static {
        self.shared.commit(change)
    }

    /// Adds a texture to the library that is freed with [`LoadContext::unload_texture`]. `levels` are the
    /// mipmaps.
    pub async fn create_texture(
        &self,
        url: &str,
        mut descriptor: TextureDescriptor,
        levels: Vec<Vec<u8>>,
    ) -> Result<Texture, AssetError> {
        descriptor.label = shorten(url).into_owned();
        let shared = self.shared.clone();
        let url = Rc::from(url);
        self.commit(move |stores| {
            let id = stores.textures.create_with_mipmaps(descriptor, levels)?;
            shared.origins.borrow_mut().insert(id, url);
            Ok(Texture::from(id))
        })
        .await
    }

    /// Removes a texture from the library.
    pub async fn unload_texture(&self, texture: &Texture) -> Result<(), AssetError> {
        let id = texture.source();
        self.commit(move |stores| {
            stores.textures.destroy(id);
            Ok(())
        })
        .await
    }

    /// The URL from which a texture was loaded.
    pub fn origin(&self, texture: &Texture) -> Option<String> {
        self.shared
            .origins
            .borrow()
            .get(&texture.source())
            .map(ToString::to_string)
    }

    /// Loads another file that this one needs. `None` if no parser knows it.
    pub async fn load(&self, asset: ResolvedAsset) -> Result<Option<Asset>, AssetError> {
        let src = asset.src.clone();
        let mut loaded = self.load_all(vec![asset], LoadOptions::default()).await?;
        Ok(loaded.swap_remove(&src).flatten())
    }

    /// Loads a dependency shared by any number of parsers and ordinary requests. Only available while loading
    /// or parsing a parent. Multiple requests by one parent count once.
    ///
    /// Abandoning a pending request releases its reservation. Completed dependencies are released automatically
    /// on parent unload or failure. Do not call [`Self::unload`] for them. A separate [`super::Assets::load`]
    /// keeps the file until its own explicit unload.
    pub async fn load_shared(&self, asset: ResolvedAsset) -> Result<Option<Asset>, AssetError> {
        let owner = self
            .owner
            .as_ref()
            .and_then(Weak::upgrade)
            .ok_or(AssetError::Cancelled)?;
        let url = self.shared.absolute(&asset.src).into();
        let options = self.shared.load_options.borrow().clone();
        self.shared
            .clone()
            .load_file(
                self.parent.clone(),
                Some(owner),
                url,
                Rc::new(asset),
                options,
            )
            .await
    }

    /// Loads other files at the same time. The result is by `src`.
    pub fn load_all(
        &self,
        assets: Vec<ResolvedAsset>,
        options: LoadOptions,
    ) -> impl Future<Output = Result<IndexMap<String, Option<Asset>>, AssetError>> + 'static {
        let assets = assets.into_iter().map(Rc::new).collect();
        self.shared
            .load_files(self.parent.as_ref(), assets, options)
    }

    /// Unloads another file.
    pub fn unload(&self, url: &str) -> impl Future<Output = Result<(), AssetError>> + 'static {
        let asset = ResolvedAsset::new(url, super::AssetData::default());
        self.shared
            .clone()
            .unload_file(Rc::new(asset), self.parent.clone())
    }
}

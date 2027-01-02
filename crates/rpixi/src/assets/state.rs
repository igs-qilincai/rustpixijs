use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet, VecDeque};
use std::rc::Rc;

use rpixi_core::interface::{Revision, TextureId, TextureLibrary};
#[cfg(feature = "bitmap-text")]
use rpixi_text::bitmap_library::BitmapFontLibrary;
#[cfg(feature = "text")]
use rpixi_text::font::FontLibrary;

use super::background::Background;
use super::detections::{FormatDetection, SupportedCompressions};
use super::loader::{Entry, Waits};
use super::task::{Executor, Promise};
use super::url::shorten;
use super::{
    Asset, AssetLimits, AssetsPreferences, Bytes, Cache, LoadOptions, LoaderParser, Platform,
    Resolver,
};

/// Where loaded assets are stored: the texture library and, if the application draws text, its fonts.
pub struct AssetStores<'a> {
    pub textures: &'a mut TextureLibrary,
    #[cfg(feature = "text")]
    pub fonts: Option<&'a mut FontLibrary>,
    /// Where texts find bitmap fonts.
    #[cfg(feature = "bitmap-text")]
    pub bitmap_fonts: Option<&'a mut BitmapFontLibrary>,
}

impl<'a> AssetStores<'a> {
    /// Without fonts. Loading one is an error then, except for bitmap fonts, which texts do not find.
    pub fn new(textures: &'a mut TextureLibrary) -> Self {
        Self {
            textures,
            #[cfg(feature = "text")]
            fonts: None,
            #[cfg(feature = "bitmap-text")]
            bitmap_fonts: None,
        }
    }

    #[cfg(feature = "text")]
    pub fn with_fonts(mut self, fonts: &'a mut FontLibrary) -> Self {
        self.fonts = Some(fonts);
        self
    }

    #[cfg(feature = "bitmap-text")]
    pub fn with_bitmap_fonts(mut self, fonts: &'a mut BitmapFontLibrary) -> Self {
        self.bitmap_fonts = Some(fonts);
        self
    }
}

impl<'a> From<&'a mut TextureLibrary> for AssetStores<'a> {
    fn from(textures: &'a mut TextureLibrary) -> Self {
        Self::new(textures)
    }
}

pub(super) type Commit = Box<dyn FnOnce(&mut AssetStores<'_>)>;

/// What the preferred formats are made from.
#[derive(Clone, Default)]
pub(super) struct Detection {
    pub formats: Vec<String>,
    pub resolutions: Vec<f64>,
    pub skip_tests: bool,
    /// Where the resolver has the result.
    pub preferences: Option<usize>,
}

/// Everything behind [`Assets`](super::Assets). Tasks share it. Nothing here stays borrowed while code of
/// the application or another task runs.
pub(super) struct Shared {
    pub tasks: Executor,
    /// Dropping an unfinished dependency during reset must not spawn another cleanup task.
    pub cancelling: Cell<bool>,
    /// What waits for the texture library.
    pub commits: RefCell<VecDeque<Commit>>,
    pub platform: Rc<dyn Platform>,
    pub resolver: RefCell<Resolver>,
    pub cache: RefCell<Cache>,
    pub parsers: RefCell<Vec<Rc<dyn LoaderParser>>>,
    pub detections: RefCell<Vec<Rc<dyn FormatDetection>>>,
    pub detection: RefCell<Detection>,
    pub compressions: SupportedCompressions,
    pub load_options: RefCell<LoadOptions>,
    pub preferences: Cell<AssetsPreferences>,
    pub limits: Cell<AssetLimits>,
    /// Files that are loaded or being loaded, by absolute URL.
    pub entries: RefCell<HashMap<String, Rc<Entry>>>,
    pub waits: RefCell<Waits>,
    pub background: Background,
    /// Files in memory, by absolute URL.
    pub files: RefCell<HashMap<String, Bytes>>,
    /// The URLs of the textures in the library.
    pub origins: RefCell<HashMap<TextureId, Rc<str>>>,
    #[cfg(all(target_arch = "wasm32", feature = "video"))]
    pub direct_video: Cell<bool>,
    #[cfg(all(target_arch = "wasm32", feature = "video"))]
    pub videos: RefCell<Vec<std::rc::Weak<super::VideoSource>>>,
    /// Destroyed textures that a task may still hold, and bring back when it is done.
    pub lost: RefCell<HashSet<TextureId>>,
    /// What [`Assets::init`](super::Assets::init) does, once it was called or something was loaded.
    pub init: RefCell<Option<Promise<()>>>,
    /// State of the library when it was last checked for destroyed textures.
    pub seen_releases: Cell<Option<Revision>>,
    #[cfg(target_arch = "wasm32")]
    pub has_pump: Cell<bool>,
}

impl Shared {
    pub fn new(platform: Rc<dyn Platform>) -> Self {
        let page = platform.base_url();
        Self {
            tasks: Executor::default(),
            cancelling: Cell::new(false),
            commits: RefCell::default(),
            resolver: RefCell::new(Resolver::with_default_parsers(page)),
            platform,
            cache: RefCell::default(),
            parsers: RefCell::default(),
            detections: RefCell::default(),
            detection: RefCell::default(),
            compressions: SupportedCompressions::default(),
            load_options: RefCell::default(),
            preferences: Cell::default(),
            limits: Cell::default(),
            entries: RefCell::default(),
            waits: RefCell::default(),
            background: Background::default(),
            files: RefCell::default(),
            origins: RefCell::default(),
            #[cfg(all(target_arch = "wasm32", feature = "video"))]
            direct_video: Cell::new(false),
            #[cfg(all(target_arch = "wasm32", feature = "video"))]
            videos: RefCell::default(),
            lost: RefCell::default(),
            init: RefCell::default(),
            seen_releases: Cell::new(None),
            #[cfg(target_arch = "wasm32")]
            has_pump: Cell::new(false),
        }
    }

    pub fn find_file(&self, url: &str) -> Option<Bytes> {
        let files = self.files.borrow();
        if files.is_empty() {
            return None;
        }
        let plain = || files.get(url.split(['?', '#']).next()?);
        files.get(url).or_else(plain).cloned()
    }

    /// Drops everything that is still going on.
    pub fn cancel(&self) {
        let was_cancelling = self.cancelling.replace(true);
        let commits = self.commits.take();
        self.tasks.clear();
        drop(commits);
        self.background.reset();
        self.waits.take();
        self.cancelling.set(was_cancelling);
    }

    pub fn has_work(&self) -> bool {
        self.tasks.queue.has_work() || !self.commits.borrow().is_empty()
    }

    /// Runs one commit after the other until there are none.
    pub fn run_commits(&self, stores: &mut AssetStores<'_>) -> bool {
        let mut has_run = false;
        loop {
            let commit = self.commits.borrow_mut().pop_front();
            let Some(commit) = commit else {
                return has_run;
            };
            commit(stores);
            has_run = true;
        }
    }

    /// Forgets textures that are not in the library any more, so that they can be loaded again.
    pub fn forget_destroyed(self: &Rc<Self>, stores: &mut AssetStores<'_>) {
        let textures = &mut *stores.textures;
        let releases = textures.release_revision();
        let mut lost = self.lost.borrow_mut();
        let changed = self.seen_releases.replace(Some(releases)) != Some(releases);
        if changed {
            self.origins.borrow_mut().retain(|id, _| {
                let exists = textures.contains(*id);
                if !exists {
                    lost.insert(*id);
                }
                exists
            });
            // A custom parser can also refer to textures supplied by the application, without a loader URL.
            for entry in self.entries.borrow().values() {
                if let Some(Ok(Some(Asset::CustomWithTextures { textures: ids, .. }))) =
                    entry.promise.result()
                {
                    lost.extend(ids.iter().filter(|id| !textures.contains(**id)));
                }
            }
        }
        if !changed && lost.is_empty() {
            return;
        }
        let is_destroyed = |asset: &Asset| asset.uses_texture(|id| lost.contains(&id));
        let dead: Vec<_> = self
            .entries
            .borrow()
            .iter()
            .filter_map(|(url, entry)| {
                let asset = entry.promise.result()?.ok()??;
                is_destroyed(&asset).then(|| (url.clone(), entry.clone(), asset))
            })
            .collect();
        for (url, _, _) in &dead {
            self.entries.borrow_mut().remove(url);
        }
        // Assets::set and cache parsers may have added a custom asset with no loader entry.
        let removed = self.cache.borrow_mut().remove_if(|asset| {
            is_destroyed(asset)
                || (changed
                    && matches!(asset, Asset::CustomWithTextures { .. })
                    && asset.uses_texture(|id| !textures.contains(id)))
        });
        if self.tasks.is_empty() {
            lost.clear();
        }
        drop(lost);
        drop(removed);
        for (url, entry, asset) in dead {
            log::warn!(
                "[Assets] a texture of {} was destroyed, use Assets::unload instead",
                shorten(&url)
            );
            #[cfg(feature = "bitmap-text")]
            if let (Asset::BitmapFont(font), Some(library)) = (&asset, &mut stores.bitmap_fonts)
                && let Some(id) = font.id
            {
                library.remove(id, textures);
            }
            #[cfg(feature = "gif")]
            if let Asset::Gif(source) = &asset {
                source.destroy(textures);
            }
            #[cfg(feature = "video")]
            if let Asset::Video(source) = &asset {
                source.destroy(textures);
            }
            drop(asset);
            self.release_dependencies(&entry, None);
        }
    }
}

#[cfg(target_arch = "wasm32")]
impl Shared {
    /// Lets tasks go on between frames. A browser does not call the application when a file has arrived.
    pub fn start_pump(self: &Rc<Self>) {
        if self.tasks.is_empty() || self.has_pump.replace(true) {
            return;
        }
        let shared = Rc::downgrade(self);
        wasm_bindgen_futures::spawn_local(std::future::poll_fn(move |cx| {
            let Some(shared) = shared.upgrade() else {
                return std::task::Poll::Ready(());
            };
            let queue = &shared.tasks.queue;
            queue.set_pump(Some(cx.waker()));
            queue.start_work();
            shared.tasks.run_ready();
            if shared.tasks.is_empty() {
                queue.set_pump(None);
                shared.has_pump.set(false);
                std::task::Poll::Ready(())
            } else {
                std::task::Poll::Pending
            }
        }));
    }
}

#[cfg(test)]
mod tests {
    use rpixi_core::interface::TextureDescriptor;
    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test as test;

    use super::*;
    use crate::assets::Assets;

    #[test]
    fn destroyed_textures_are_remembered_as_long_as_a_task_may_hold_them() {
        let assets = Assets::new();
        let shared = &assets.0.shared;
        let mut textures = TextureLibrary::default();
        let descriptor = TextureDescriptor::new(1, 1);
        let id = textures.create(descriptor, vec![0; 4]).unwrap();
        shared.origins.borrow_mut().insert(id, "a.png".into());
        shared.forget_destroyed(&mut AssetStores::new(&mut textures));
        textures.destroy(id);
        let (_completer, never) = Promise::<()>::new();
        shared.tasks.spawn(never);
        shared.forget_destroyed(&mut AssetStores::new(&mut textures));
        assert!(shared.lost.borrow().contains(&id));
        shared.tasks.clear();
        shared.forget_destroyed(&mut AssetStores::new(&mut textures));
        assert!(shared.lost.borrow().is_empty());
    }
}

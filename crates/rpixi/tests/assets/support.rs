//! A made-up server with files in memory, and what else the tests share.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Once;
use std::task::{Poll, Waker};
use std::time::Duration;

use rpixi::assets::{
    AssetError, AssetLimits, AssetStores, Assets, AssetsOptions, Bytes, DecodeOptions, FromAsset,
    ImageData, ImageFormat, Loading, LocalFuture, Platform, SvgOptions, UnresolvedAsset,
};
use rpixi_core::interface::{Texture, TextureDescriptor, TextureLibrary};
#[cfg(feature = "bitmap-text")]
use rpixi_text::bitmap_library::BitmapFontLibrary;
#[cfg(feature = "text")]
use rpixi_text::font::FontLibrary;

#[cfg(not(target_arch = "wasm32"))]
type RealPlatform = rpixi::assets::NativePlatform;
#[cfg(target_arch = "wasm32")]
type RealPlatform = rpixi::assets::WebPlatform;

/// Where the server is.
pub const BASE: &str = "https://example.com/assets/";

/// 26 x 37 pixels.
pub const PICTURE: &[u8] = include_bytes!("../fixtures/picture.png");
const SWATCH: &[u8] = include_bytes!("../fixtures/swatch.png");
#[cfg(feature = "text")]
pub const FONT: &[u8] = include_bytes!("../../../rpixi-text/tests/fonts/RpixiTestSans.ttf");

#[derive(Default)]
struct State {
    files: RefCell<HashMap<String, Bytes>>,
    fetched: RefCell<Vec<String>>,
    naps: RefCell<Vec<Duration>>,
    decoded: RefCell<Vec<DecodeOptions>>,
    decompressed: Cell<usize>,
    is_paused: Cell<bool>,
    held: RefCell<HashSet<String>>,
    waiting: RefCell<Vec<Waker>>,
    on_base_url: Cell<Option<Box<dyn FnOnce()>>>,
}

/// The server. Clones are the same one.
#[derive(Clone, Default)]
pub struct Site(Rc<State>);

impl Site {
    pub fn add(&self, name: &str, content: impl Into<Bytes>) {
        let url = format!("{BASE}{name}");
        self.0.files.borrow_mut().insert(url, content.into());
    }

    pub fn on_next_base_url(&self, callback: impl FnOnce() + 'static) {
        self.0.on_base_url.set(Some(Box::new(callback)));
    }

    /// Everything that was asked for since the last call, without the address of the server.
    pub fn take_fetched(&self) -> Vec<String> {
        self.0.fetched.take()
    }

    /// The pauses between attempts, which take no time here.
    pub fn take_naps(&self) -> Vec<Duration> {
        self.0.naps.take()
    }

    /// How images were decoded since the last call.
    pub fn take_decoded(&self) -> Vec<DecodeOptions> {
        self.0.decoded.take()
    }

    /// The number of fonts that were decompressed since the last call.
    #[cfg(feature = "text")]
    pub fn take_decompressed(&self) -> usize {
        self.0.decompressed.take()
    }

    /// Lets the server answer no more until [`Site::resume`].
    pub fn pause(&self) {
        self.0.is_paused.set(true);
    }

    /// The same for a single file.
    pub fn hold(&self, name: &str) {
        self.0.held.borrow_mut().insert(name.to_owned());
    }

    pub fn resume(&self) {
        self.0.is_paused.set(false);
        self.0.held.take();
        for waker in self.0.waiting.take() {
            waker.wake();
        }
    }
}

struct SitePlatform {
    site: Site,
    real: RealPlatform,
}

impl Platform for SitePlatform {
    fn fetch(&self, url: &str, _: AssetLimits) -> LocalFuture<Result<Bytes, AssetError>> {
        let state = self.site.0.clone();
        let name = url.strip_prefix(BASE).unwrap_or(url).to_owned();
        state.fetched.borrow_mut().push(name.clone());
        Box::pin(async move {
            let mut has_waited = false;
            std::future::poll_fn(|cx| {
                if state.is_paused.get() || state.held.borrow().contains(&name) {
                    state.waiting.borrow_mut().push(cx.waker().clone());
                    return Poll::Pending;
                }
                if !std::mem::replace(&mut has_waited, true) {
                    cx.waker().wake_by_ref();
                    return Poll::Pending;
                }
                Poll::Ready(())
            })
            .await;
            let path = name.split(['?', '#']).next().unwrap_or_default();
            let url = format!("{BASE}{}", path.replace("%20", " "));
            let file = state.files.borrow().get(&url).cloned();
            file.ok_or(AssetError::Status {
                status: 404,
                text: "Not Found".to_owned(),
            })
        })
    }

    fn decode_image(
        &self,
        bytes: Bytes,
        options: DecodeOptions,
    ) -> LocalFuture<Result<ImageData, AssetError>> {
        self.site.0.decoded.borrow_mut().push(options);
        self.real.decode_image(bytes, options)
    }

    fn draw_svg(
        &self,
        source: String,
        options: SvgOptions,
    ) -> LocalFuture<Result<ImageData, AssetError>> {
        self.real.draw_svg(source, options)
    }

    fn decompress_font(&self, bytes: Bytes) -> LocalFuture<Result<Bytes, AssetError>> {
        let count = &self.site.0.decompressed;
        count.set(count.get() + 1);
        self.real.decompress_font(bytes)
    }

    fn supports(&self, _: ImageFormat) -> LocalFuture<bool> {
        Box::pin(std::future::ready(true))
    }

    #[cfg(feature = "video")]
    fn supports_video(&self, mime: &str) -> bool {
        matches!(mime, "video/mp4" | "video/webm" | "video/ogg")
    }

    fn sleep(&self, duration: Duration) -> LocalFuture<()> {
        self.site.0.naps.borrow_mut().push(duration);
        Box::pin(std::future::ready(()))
    }

    fn base_url(&self) -> String {
        if let Some(callback) = self.site.0.on_base_url.take() {
            callback();
        }
        "https://example.com/index.html".to_owned()
    }
}

/// An application without anything to draw.
pub struct World {
    pub assets: Assets,
    pub site: Site,
    pub textures: TextureLibrary,
    #[cfg(feature = "text")]
    pub fonts: FontLibrary,
    #[cfg(feature = "bitmap-text")]
    pub bitmap_fonts: BitmapFontLibrary,
}

impl World {
    /// With all files of the server, but not initialized.
    pub fn new() -> Self {
        take_warnings();
        let site = Site::default();
        for name in [
            "bunny.png",
            "bunny.webp",
            "bunny-2.png",
            "bunny.1.webp",
            "bunny.2.webp",
            "bunny.3.webp",
            "bunny.4.png",
            "bunny.other",
            "texture.webp",
            "profile-abel@0.5x.jpg",
            "profile-abel@0.5x.webp",
            "profile-abel@2x.jpg",
            "profile-abel@2x.webp",
        ] {
            site.add(&format!("textures/{name}"), PICTURE);
        }
        site.add(
            "json/test.json",
            br#"{"testNumber": 23, "testString": "Test String 23"}"#,
        );
        site.add("text/note.txt", "\u{feff}Käse\n".as_bytes().to_vec());
        site.add("spritesheet/spritesheet.json", SHEET.as_bytes());
        site.add("spritesheet/spritesheet.png", SWATCH);
        #[cfg(feature = "text")]
        for name in ["test-sans.ttf", "url with space.ttf"] {
            site.add(&format!("fonts/{name}"), FONT);
        }
        let platform = SitePlatform {
            site: site.clone(),
            real: RealPlatform::new(),
        };
        Self {
            assets: Assets::with_platform(platform),
            site,
            textures: TextureLibrary::default(),
            #[cfg(feature = "text")]
            fonts: FontLibrary::new(),
            #[cfg(feature = "bitmap-text")]
            bitmap_fonts: BitmapFontLibrary::new(),
        }
    }

    /// Initialized with the address of the server.
    pub async fn ready() -> Self {
        Self::with(AssetsOptions::default()).await
    }

    pub async fn with(options: AssetsOptions) -> Self {
        let mut world = Self::new();
        world.init(options).await.unwrap();
        world
    }

    pub async fn init(&mut self, options: AssetsOptions) -> Result<(), AssetError> {
        let options = AssetsOptions {
            base_path: Some(BASE.to_owned()),
            ..options
        };
        let loading = self.assets.init(options);
        self.wait(loading).await
    }

    pub async fn wait<T>(&mut self, loading: Loading<T>) -> Result<T, AssetError> {
        let stores = AssetStores::new(&mut self.textures);
        #[cfg(feature = "text")]
        let stores = stores.with_fonts(&mut self.fonts);
        #[cfg(feature = "bitmap-text")]
        let stores = stores.with_bitmap_fonts(&mut self.bitmap_fonts);
        self.assets.complete(stores, loading).await
    }

    pub async fn load<T: FromAsset>(&mut self, asset: impl Into<UnresolvedAsset>) -> T {
        self.try_load(asset).await.unwrap()
    }

    pub async fn try_load<T: FromAsset>(
        &mut self,
        asset: impl Into<UnresolvedAsset>,
    ) -> Result<T, AssetError> {
        let loading = self.assets.load(asset);
        self.wait(loading).await
    }

    pub async fn unload(&mut self, name: &str) {
        let loading = self.assets.unload(name);
        self.wait(loading).await.unwrap();
    }

    /// One frame.
    pub fn update(&mut self) {
        let stores = AssetStores::new(&mut self.textures);
        #[cfg(feature = "text")]
        let stores = stores.with_fonts(&mut self.fonts);
        #[cfg(feature = "bitmap-text")]
        let stores = stores.with_bitmap_fonts(&mut self.bitmap_fonts);
        self.assets.update(stores);
    }

    /// Frames until something has happened in the background.
    pub async fn until(&mut self, mut has_happened: impl FnMut(&Self) -> bool) {
        let clock = RealPlatform::new();
        for _ in 0..5000 {
            self.update();
            if has_happened(self) {
                return;
            }
            clock.sleep(Duration::from_millis(1)).await;
        }
        panic!("nothing happens");
    }

    pub fn describe(&self, texture: &Texture) -> &TextureDescriptor {
        self.textures.get(texture.source()).unwrap().descriptor()
    }

    /// The file from which a texture came.
    pub fn origin(&self, texture: &Texture) -> String {
        self.describe(texture).label.clone()
    }

    pub fn size(&self, texture: &Texture) -> (f32, f32) {
        let layout = self.textures.layout(texture).unwrap();
        (layout.orig.width, layout.orig.height)
    }

    pub fn is_alive(&self, texture: &Texture) -> bool {
        self.textures.contains(texture.source())
    }
}

/// Two images, on the left and the right.
pub const SHEET: &str = r#"{
    "frames": {
        "left.png": {"frame": {"x": 0, "y": 0, "w": 4, "h": 8}},
        "right.png": {"frame": {"x": 4, "y": 0, "w": 4, "h": 8}}
    },
    "animations": {"blink": ["left.png", "right.png", "left.png"]},
    "meta": {"image": "spritesheet.png", "scale": "1"}
}"#;

thread_local! {
    static WARNINGS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

struct Recorder;

impl log::Log for Recorder {
    fn enabled(&self, metadata: &log::Metadata<'_>) -> bool {
        metadata.target().starts_with("rpixi")
    }

    fn log(&self, record: &log::Record<'_>) {
        if self.enabled(record.metadata()) && record.level() <= log::Level::Warn {
            WARNINGS.with_borrow_mut(|warnings| warnings.push(record.args().to_string()));
        }
    }

    fn flush(&self) {}
}

/// All warnings since the last call.
pub fn take_warnings() -> Vec<String> {
    static INSTALL: Once = Once::new();
    INSTALL.call_once(|| {
        log::set_logger(&Recorder).unwrap();
        log::set_max_level(log::LevelFilter::Warn);
    });
    WARNINGS.take()
}

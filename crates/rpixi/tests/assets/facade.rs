// Ported from PixiJS v8.24.0 src/assets/__tests__/Assets.test.ts, BackgroundLoader.test.ts, detections.test.ts,
// loadSource.test.ts and unresolved.test.ts (MIT, see THIRD_PARTY_NOTICES.md).

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

#[cfg(not(target_arch = "wasm32"))]
use pollster::test as async_test;
use rpixi::assets::{
    Asset, AssetData, AssetError, Assets, AssetsOptions, FormatDetection, Json, LoadContext,
    LoadOptions, LoaderParser, LocalFuture, Platform, ResolvedAsset, TextureOptions,
    TexturePreference, UnresolvedAsset,
};
use rpixi_core::interface::{AlphaMode, ScaleMode, Texture, WrapMode};
use serde::Deserialize;
use serde_json::{Value, json};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as async_test;

use crate::support::{BASE, PICTURE, World, take_warnings};

fn asset(value: Value) -> UnresolvedAsset {
    UnresolvedAsset::from_json(value).unwrap()
}

#[async_test]
async fn should_load_assets() {
    let mut world = World::ready().await;
    let bunny: Texture = world.load("textures/bunny.png").await;
    let bunny2: Texture = world
        .load(asset(json!({"src": "textures/bunny.png"})))
        .await;
    assert!(bunny.same_as(&bunny2));
}

#[async_test]
async fn should_set_default_load_options() {
    let steps = Rc::new(RefCell::new(0));
    let counted = steps.clone();
    let mut world = World::with(AssetsOptions {
        load_options: LoadOptions::default()
            .with_retries(5, Duration::from_millis(100))
            .with_progress(move |_| *counted.borrow_mut() += 1),
        ..Default::default()
    })
    .await;
    world.load::<Texture>("textures/bunny.png").await;
    assert_eq!(*steps.borrow(), 1);
    assert!(world.try_load::<Texture>("missing.png").await.is_err());
    assert_eq!(world.site.take_naps(), [Duration::from_millis(100); 5]);
}

#[async_test]
async fn should_load_assets_with_the_correct_progress() {
    let mut world = World::ready().await;
    let several =
        json!({"src": "textures/texture.{webp,png}", "alias": ["bunny-array", "bunny-array2"]});
    // The first one by its size, or if there are several files by that of the one that is chosen.
    let sized = json!({
        "src": [
            {"src": "textures/texture.webp", "progressSize": 900},
            {"src": "textures/texture.png", "progressSize": 1500},
        ],
        "alias": ["sized", "sized2"],
    });
    for (first, second, names, shares) in [
        (
            several,
            json!({"src": "textures/bunny.png"}),
            ["bunny-array", "bunny-array2"],
            [0.5, 0.5],
        ),
        (
            sized,
            json!({"src": "textures/bunny-2.png", "progressSize": 100}),
            ["sized", "sized2"],
            [0.1, 0.9],
        ),
    ] {
        let url = second["src"].as_str().unwrap().to_owned();
        let steps = Rc::new(RefCell::new(Vec::new()));
        let recorded = steps.clone();
        let options = LoadOptions::on_progress(move |step| recorded.borrow_mut().push(step));
        let loading = world
            .assets
            .load_all([asset(first), asset(second)], options);
        let loaded = world.wait(loading).await.unwrap();
        let steps = steps.borrow();
        assert_eq!(steps.len(), 2);
        assert!(shares.contains(&steps[0]), "{steps:?}");
        assert_eq!(steps[1], 1.0);
        for name in [names[0], names[1], url.as_str()] {
            assert!(loaded.get::<Texture>(name).is_ok(), "{name}");
        }
    }
}

#[async_test]
async fn should_load_assets_with_resolver() {
    let mut world = World::ready().await;
    let url = "textures/texture.{webp,png}";
    let bunny: Texture = world.load(url).await;
    let several = json!({"src": url, "alias": ["bunny-array", "bunny-array2"]});
    let bunny2: Texture = world.load(asset(several)).await;
    for name in ["bunny-array", "bunny-array2", url] {
        let texture: Texture = world.assets.get(name).unwrap();
        assert!(texture.same_as(&bunny2) && texture.same_as(&bunny));
    }
    assert!(world.origin(&bunny).ends_with(".webp"));
}

#[async_test]
async fn should_get_assets_once_loaded() {
    let mut world = World::ready().await;
    world.assets.add(("test", "textures/bunny.png"));
    world.assets.add(("test1", "textures/bunny.png"));
    assert!(world.assets.get::<Texture>("test").is_none());
    assert_eq!(
        take_warnings(),
        ["[Assets] test was not found in the cache"]
    );

    let bunny: Texture = world.load("test").await;
    let bunny1: Texture = world.load("test1").await;
    assert!(world.assets.get::<Texture>("test").unwrap().same_as(&bunny));
    assert!(
        world
            .assets
            .get::<Texture>("test1")
            .unwrap()
            .same_as(&bunny1)
    );
    assert!(bunny.same_as(&bunny1));
    // Of another kind.
    assert!(world.assets.get::<String>("test").is_none());
}

const ABEL: [&str; 4] = [
    "textures/profile-abel@0.5x.jpg",
    "textures/profile-abel@2x.jpg",
    "textures/profile-abel@0.5x.webp",
    "textures/profile-abel@2x.webp",
];

#[async_test]
async fn should_load_a_texture_based_on_preference() {
    for (format, expected) in [
        (vec![], "textures/profile-abel@2x.webp"),
        (vec!["jpg".to_owned()], "textures/profile-abel@2x.jpg"),
    ] {
        let mut world = World::with(AssetsOptions {
            texture_preference: TexturePreference {
                resolution: vec![2.0],
                format,
            },
            ..Default::default()
        })
        .await;
        world.assets.add(("test", ABEL));
        let texture: Texture = world.load("test").await;
        assert_eq!(world.origin(&texture), format!("{BASE}{expected}"));
        assert_eq!(world.describe(&texture).resolution, 2.0);
        assert_eq!(world.size(&texture), (13.0, 18.5));
    }
}

#[async_test]
async fn should_map_all_names() {
    let mut world = World::ready().await;
    for names in [["fish", "chicken"], ["fish2", "chicken2"]] {
        let bunny = json!({"alias": names, "src": "textures/bunny.png"});
        world.assets.add(asset(bunny));
        let bunny: Texture = world.load(names[0]).await;
        let same: Texture = world.assets.get(names[1]).unwrap();
        assert!(same.same_as(&bunny));
    }
}

#[async_test]
async fn should_split_url_versions_correctly() {
    let mut world = World::ready().await;
    for (index, src) in [
        json!("textures/bunny.{png,webp}"),
        json!(["textures/bunny.{png,webp}"]),
        json!([{"src": "textures/bunny.png"}, {"src": "textures/bunny.webp"}]),
    ]
    .into_iter()
    .enumerate()
    {
        let name = format!("fish{index}");
        world.assets.add(asset(json!({"alias": name, "src": src})));
        let bunny: Texture = world.load(name).await;
        assert_eq!(world.origin(&bunny), format!("{BASE}textures/bunny.webp"));
    }
}

#[async_test]
async fn should_load_unresolved_assets() {
    let mut world = World::ready().await;
    for (src, expected) in [
        (json!("textures/bunny.{png,webp}"), "bunny.webp"),
        (json!("textures/bunny.1.{png,webp}"), "bunny.1.webp"),
        (json!(["textures/bunny.2.{png,webp}"]), "bunny.2.webp"),
        (
            json!([{"src": "textures/bunny.3.png"}, {"src": "textures/bunny.3.webp"}]),
            "bunny.3.webp",
        ),
        (json!({"src": "textures/bunny.4.png"}), "bunny.4.png"),
    ] {
        let bunny: Texture = world.load(asset(json!({"src": src}))).await;
        assert_eq!(world.origin(&bunny), format!("{BASE}textures/{expected}"));
    }
}

/// Keeps the data that it gets.
struct Recorder(Rc<RefCell<Vec<Rc<ResolvedAsset>>>>);

impl LoaderParser for Recorder {
    fn id(&self) -> &str {
        "test"
    }

    fn load(
        &self,
        _: &str,
        asset: &Rc<ResolvedAsset>,
        _: &LoadContext,
    ) -> LocalFuture<Result<Asset, AssetError>> {
        self.0.borrow_mut().push(asset.clone());
        Box::pin(std::future::ready(Ok(Asset::Text("loaded".into()))))
    }
}

#[async_test]
async fn should_pass_data_into_the_load_parser() {
    let mut world = World::ready().await;
    let seen = Rc::new(RefCell::new(Vec::new()));
    world.assets.add_parser(Recorder(seen.clone()));
    let with_data = json!({"src": "test", "data": {"hello": "world"}, "loadParser": "test"});
    assert_eq!(world.load::<String>(asset(with_data)).await, "loaded");
    assert_eq!(seen.borrow()[0].data.text("hello"), Some("world"));
}

#[async_test]
async fn a_new_asset_needs_a_source() {
    let mut world = World::ready().await;
    let unregistered = asset(json!({"alias": "unregistered"}));
    let error = world.try_load::<Asset>(unregistered).await.unwrap_err();
    assert!(matches!(error, AssetError::NoSource));
    assert!(error.to_string().contains("must use registered aliases"));

    world.assets.add(("registered", "text/note.txt"));
    let registered = asset(json!({"alias": "registered"}));
    assert!(world.try_load::<String>(registered).await.is_ok());
}

#[async_test]
async fn should_background_load_correctly() {
    let mut world = World::ready().await;
    world.assets.background_load(["textures/bunny.png"]);
    world.until(|world| world.textures.len() == 1).await;
    assert_eq!(world.site.take_fetched(), ["textures/bunny.png"]);
    world.load::<Texture>("textures/bunny.png").await;
    assert!(world.site.take_fetched().is_empty());
}

#[async_test]
async fn background_loading_should_continue_after_a_failed_asset() {
    let mut world = World::ready().await;
    let assets = world.assets.clone();
    // The last one comes first.
    assets.background_load(["textures/bunny.png", "bad.png"]);
    world.until(|world| world.textures.len() == 1).await;
    assert_eq!(world.site.take_fetched(), ["bad.png", "textures/bunny.png"]);
    assert_eq!(take_warnings().len(), 1);
    assets.background_load(["textures/bunny-2.png"]);
    world.until(|world| world.textures.len() == 2).await;
    assert_eq!(world.site.take_fetched(), ["textures/bunny-2.png"]);
}

#[async_test]
async fn background_loading_waits_for_everything_else() {
    let mut world = World::ready().await;
    world.site.pause();
    let loading = world.assets.load::<Texture>("textures/bunny.png");
    world.assets.background_load(["textures/bunny-2.png"]);
    world.update();
    assert_eq!(world.site.take_fetched(), ["textures/bunny.png"]);
    world.site.resume();
    world.wait(loading).await.unwrap();
    world.until(|world| world.textures.len() == 2).await;
    assert_eq!(world.site.take_fetched(), ["textures/bunny-2.png"]);
}

/// With PixiJS, one failed call ends background loading.
#[async_test]
async fn background_loading_continues_after_a_call_that_failed() {
    let mut world = World::ready().await;
    world.site.pause();
    let loading = world.assets.load::<Texture>("bad.png");
    world.assets.background_load(["textures/bunny.png"]);
    world.update();
    assert_eq!(world.site.take_fetched(), ["bad.png"]);
    world.site.resume();
    assert!(world.wait(loading).await.is_err());
    world.until(|world| world.textures.len() == 1).await;
    assert_eq!(world.site.take_fetched(), ["textures/bunny.png"]);
}

#[async_test]
async fn resetting_forgets_what_to_load_in_the_background() {
    let mut world = World::ready().await;
    world.site.pause();
    world
        .assets
        .background_load(["textures/bunny.png", "textures/bunny-2.png"]);
    world.update();
    assert_eq!(world.site.take_fetched(), ["textures/bunny-2.png"]);
    world.assets.reset();
    world.site.resume();
    world.init(Default::default()).await.unwrap();
    world.load::<String>("text/note.txt").await;
    world.update();
    assert_eq!(world.site.take_fetched(), ["text/note.txt"]);
    assert!(world.textures.is_empty());
}

#[async_test]
async fn should_reload_a_texture_that_was_destroyed() {
    let mut world = World::ready().await;
    let url = "textures/bunny.png";
    let mut previous = None;
    for _ in 0..3 {
        // Also if nobody had the time to notice.
        let texture: Texture = world.load(url).await;
        assert!(world.is_alive(&texture));
        assert!(world.assets.has(url));
        assert_ne!(Some(texture.source()), previous);
        previous = Some(texture.source());
        world.textures.destroy(texture.source());
    }
    world.update();
    assert!(!world.assets.has(url));
    assert!(!take_warnings().is_empty());
}

#[async_test]
async fn should_reload_a_spritesheet_whose_image_was_destroyed() {
    let mut world = World::ready().await;
    let url = "spritesheet/spritesheet.json";
    world.load::<Asset>(url).await;
    let left: Texture = world.assets.get("left.png").unwrap();
    world.textures.destroy(left.source());
    world.update();
    assert!(!world.assets.has("left.png"));
    world.load::<Asset>(url).await;
    let left: Texture = world.assets.get("left.png").unwrap();
    assert!(world.is_alive(&left));
}

#[async_test]
async fn should_load_texture_array_correctly() {
    let mut world = World::ready().await;
    let urls = ["textures/bunny.png", "textures/profile-abel@2x.jpg"];
    let loading = world.assets.load_all(urls, LoadOptions::default());
    let loaded = world.wait(loading).await.unwrap();
    for url in urls {
        assert!(loaded.get::<Texture>(url).is_ok());
    }
}

#[async_test]
async fn should_unload_and_remove_from_the_cache_correctly() {
    let mut world = World::ready().await;
    let sheet = json!({"alias": ["chickenSheet", "alias"], "src": "spritesheet/spritesheet.json"});
    world.assets.add(asset(sheet));
    world.load::<Asset>("chickenSheet").await;
    assert!(world.assets.get::<Texture>("left.png").is_some());
    world.unload("chickenSheet").await;
    for name in ["left.png", "right.png", "chickenSheet", "alias"] {
        assert!(!world.assets.has(name), "{name}");
    }
    assert!(world.textures.is_empty());
}

#[async_test]
async fn the_platform_can_add_an_alias_while_unloading_a_choice() {
    let mut world = World::ready().await;
    world.assets.add(("bunny", "textures/bunny.{webp,png}"));
    world.load::<Texture>("bunny").await;
    let assets = world.assets.clone();
    world
        .site
        .on_next_base_url(move || assets.add(("note", "text/note.txt")));
    world.unload("bunny").await;
    assert!(world.assets.is_added("note"));
    assert!(!world.assets.has("bunny"));
    assert!(world.textures.is_empty());
}

#[async_test]
async fn the_platform_can_add_an_alias_while_registering_a_file() {
    let mut world = World::ready().await;
    let assets = world.assets.clone();
    world
        .site
        .on_next_base_url(move || assets.add(("note", "local.txt")));
    world.assets.add_file("local.txt", b"local".as_slice());
    assert_eq!(world.load::<String>("note").await, "local");
}

#[async_test]
async fn unloading_removes_all_names() {
    let mut world = World::ready().await;
    // Unlike textures, nothing else notices that these are gone.
    for (name, url) in [("note", "text/note.txt"), ("data", "json/test.json")] {
        world.assets.add((name, url));
        world.load::<Asset>(name).await;
        let names = [name.to_owned(), format!("{BASE}{url}")];
        assert!(names.iter().all(|name| world.assets.has(name)));
        world.unload(name).await;
        assert!(!names.iter().any(|name| world.assets.has(name)));
        world.site.take_fetched();
        world.load::<Asset>(name).await;
        assert_eq!(world.site.take_fetched(), [url]);
    }
}

#[async_test]
async fn should_load_text_and_json_from_data_urls() {
    let mut world = World::ready().await;
    let urls = |mime: &str, content: &str| {
        let escaped = content.bytes().map(|byte| format!("%{byte:02X}"));
        [
            format!("data:{mime},{}", escaped.collect::<String>()),
            format!("data:{mime};base64,{}", base64(content.as_bytes())),
        ]
    };
    let text = "Hello, world!";
    for url in urls("text/plain", text) {
        assert_eq!(world.load::<String>(url).await, text);
    }
    let expected = json!({"text": text, "value": 123});
    for url in urls("application/json", &expected.to_string()) {
        assert_eq!(*world.load::<Rc<Value>>(url).await, expected);
    }
    assert!(world.site.take_fetched().is_empty());
}

pub fn base64(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut text = String::new();
    for chunk in bytes.chunks(3) {
        let group = chunk
            .iter()
            .fold(0, |group, byte| group << 8 | u32::from(*byte))
            << (8 * (3 - chunk.len()));
        for index in 0..4 {
            text.push(if index <= chunk.len() {
                DIGITS[(group >> (18 - 6 * index) & 63) as usize].into()
            } else {
                '='
            });
        }
    }
    text
}

/// The rules of `atob` and `fetch`.
#[async_test]
async fn base64_can_lack_padding_but_not_have_a_wrong_one() {
    let mut world = World::ready().await;
    for (data, expected) in [
        ("SGk=", Some("Hi")),
        ("SGk", Some("Hi")),
        ("S G%0Ak =", Some("Hi")),
        ("SGkh", Some("Hi!")),
        ("SGkhIQ==", Some("Hi!!")),
        ("", Some("")),
        ("SGk==", None),
        ("SGkh=", None),
        ("SGkhIQ=", None),
        ("SGkhI", None),
        ("SG=k", None),
        ("SG_k", None),
    ] {
        let url = format!("data:text/plain;base64,{data}");
        let text = world.try_load::<String>(url).await.ok();
        assert_eq!(text.as_deref(), expected, "{data}");
    }
}

#[async_test]
async fn should_load_images_from_data_urls() {
    let mut world = World::ready().await;
    // Whatever the URL says about the format.
    for mime in ["png", "jpeg", "webp"] {
        let url = format!("data:image/{mime};base64,{}", base64(PICTURE));
        let texture: Texture = world.load(url).await;
        assert_eq!(world.size(&texture), (26.0, 37.0));
        assert!(world.origin(&texture).chars().count() <= 201);
    }
}

#[async_test]
async fn should_not_show_a_warning_if_the_same_asset_is_loaded_twice() {
    let mut world = World::ready().await;
    let mut loading = Vec::new();
    for src in [
        json!("textures/bunny.png"),
        json!("textures/bunny.1.{png,webp}"),
        json!(["textures/bunny.2.{png,webp}"]),
        json!([{"src": "textures/bunny.3.png"}, {"src": "textures/bunny.3.webp"}]),
        json!({"src": "textures/bunny.4.png"}),
    ] {
        for _ in 0..2 {
            let asset = asset(json!({"src": src}));
            loading.push(world.assets.load::<Texture>(asset));
        }
    }
    for loading in loading {
        world.wait(loading).await.unwrap();
    }
    assert_eq!(take_warnings(), [""; 0]);
    assert_eq!(world.site.take_fetched().len(), 5);
}

#[async_test]
async fn should_append_default_url_params() {
    let mut world = World::with(AssetsOptions {
        default_search_params: Some("foo=bar&chicken=nuggets".to_owned()),
        ..Default::default()
    })
    .await;
    world.assets.add(("bunny", "textures/bunny.png"));
    let bunny: Texture = world.load("bunny").await;
    let expected = "textures/bunny.png?foo=bar&chicken=nuggets";
    assert_eq!(world.origin(&bunny), format!("{BASE}{expected}"));
    assert_eq!(world.site.take_fetched(), [expected]);
}

/// A format that is there or not.
struct Detection(&'static str, bool);

impl FormatDetection for Detection {
    fn test(&self, _: &dyn Platform) -> LocalFuture<bool> {
        Box::pin(std::future::ready(self.1))
    }

    fn add(&self, mut formats: Vec<String>) -> Vec<String> {
        formats.push(self.0.to_owned());
        formats
    }

    fn remove(&self, mut formats: Vec<String>) -> Vec<String> {
        formats.retain(|format| format != self.0);
        formats
    }
}

/// All formats, best first, as the assets choose between them.
fn order_of_formats(assets: &Assets, formats: &[&str]) -> Vec<String> {
    let mut left = formats.to_vec();
    let mut order = Vec::new();
    while !left.is_empty() {
        let files: Vec<_> = left.iter().map(|format| format!("a.{format}")).collect();
        assets.add(("formats", files));
        let best = assets.resolve("formats").format.clone().unwrap();
        left.retain(|format| *format != best);
        order.push(best);
    }
    order
}

#[async_test]
async fn should_find_the_preferred_formats() {
    let shuffled = ["jpeg", "bar", "baz", "png", "foo", "webp", "jpg", "avif"];
    for (format, expected) in [
        (
            vec![],
            ["avif", "webp", "png", "jpg", "jpeg", "foo", "baz", "bar"],
        ),
        (
            vec!["foo", "bar", "baz", "png"],
            ["foo", "baz", "png", "avif", "webp", "jpg", "jpeg", "bar"],
        ),
    ] {
        let mut world = World::new();
        for detection in [
            Detection("foo", true),
            Detection("bar", false),
            Detection("baz", true),
        ] {
            world.assets.add_detection(detection);
        }
        let options = AssetsOptions {
            texture_preference: TexturePreference {
                format: format.into_iter().map(str::to_owned).collect(),
                ..Default::default()
            },
            ..Default::default()
        };
        world.init(options).await.unwrap();
        assert_eq!(order_of_formats(&world.assets, &shuffled), expected);
    }
}

#[cfg(feature = "video")]
#[async_test]
async fn video_formats_follow_images_and_user_preferences_come_first() {
    let shuffled = [
        "jpeg", "bar", "ogv", "baz", "png", "m4v", "webm", "mp4", "foo", "webp", "jpg", "avif",
    ];
    for (preferred, expected) in [
        (
            vec![],
            [
                "avif", "webp", "png", "jpg", "jpeg", "mp4", "m4v", "webm", "ogv", "foo", "baz",
                "bar",
            ],
        ),
        (
            vec!["foo", "bar", "baz", "ogv"],
            [
                "foo", "baz", "ogv", "avif", "webp", "png", "jpg", "jpeg", "mp4", "m4v", "webm",
                "bar",
            ],
        ),
    ] {
        let mut world = World::new();
        for detection in [
            Detection("foo", true),
            Detection("bar", false),
            Detection("baz", true),
        ] {
            world.assets.add_detection(detection);
        }
        let options = AssetsOptions {
            texture_preference: TexturePreference {
                format: preferred.into_iter().map(str::to_owned).collect(),
                ..Default::default()
            },
            ..Default::default()
        };
        world.init(options).await.unwrap();
        assert_eq!(order_of_formats(&world.assets, &shuffled), expected);
    }
}

#[async_test]
async fn initializing_twice_is_a_warning() {
    let mut world = World::ready().await;
    world.init(Default::default()).await.unwrap();
    assert_eq!(take_warnings().len(), 1);
}

fn with_manifest(url: &str) -> AssetsOptions {
    AssetsOptions {
        base_path: Some(BASE.to_owned()),
        manifest: Some(url.into()),
        texture_preference: TexturePreference {
            format: vec!["png".to_owned()],
            ..Default::default()
        },
        ..Default::default()
    }
}

/// PixiJS forgets to wait if nobody awaits `Assets.init`.
#[async_test]
async fn everything_waits_for_the_initialization() {
    let mut world = World::new();
    let file = |alias, src| json!({"alias": alias, "src": src});
    let manifest = json!({"bundles": [{"name": "all", "assets": [
        file("bunny", "textures/bunny.{webp,png}"),
        file("late", "textures/bunny-2.png"),
    ]}]});
    world
        .site
        .add("manifest.json", manifest.to_string().into_bytes());
    world.site.pause();
    let first = world.assets.init(with_manifest("manifest.json"));
    let second = world.assets.init(Default::default());
    assert_eq!(take_warnings().len(), 1);
    let loading = world.assets.load::<Texture>("bunny");
    let bundle = world.assets.load_bundle("all", LoadOptions::default());
    world.assets.background_load(["late"]);
    let unloading = world.assets.unload("text/note.txt");
    world.update();
    assert_eq!(world.site.take_fetched(), ["manifest.json"]);
    assert!(!first.is_finished() && !second.is_finished() && !unloading.is_finished());

    world.site.resume();
    let bunny = world.wait(loading).await.unwrap();
    assert_eq!(world.origin(&bunny), format!("{BASE}textures/bunny.png"));
    let bundle = world.wait(bundle).await.unwrap();
    assert!(bundle.contains("bunny") && bundle.contains("late"));
    world.wait(unloading).await.unwrap();
    assert!(first.is_finished() && second.is_finished());
    // There was nothing to unload.
    assert_eq!(take_warnings().len(), 1);
}

#[async_test]
async fn a_missing_manifest_changes_nothing_else() {
    let mut world = World::new();
    let result = world.init(with_manifest("missing.json")).await;
    let error = result.unwrap_err();
    assert!(
        matches!(error.cause(), AssetError::Status { status: 404, .. }),
        "{error}"
    );
    assert_eq!(take_warnings().len(), 1);
    let bunny: Texture = world.load("textures/bunny.{webp,png}").await;
    assert!(world.origin(&bunny).ends_with("bunny.png"));
    assert!(take_warnings().is_empty());
}

#[async_test]
async fn texture_options_reach_the_library() {
    let mut world = World::ready().await;
    let options = TextureOptions::default()
        .with_resolution(2.0)
        .with_alpha_mode(AlphaMode::Straight)
        .with_scale_mode(ScaleMode::Nearest)
        .with_address_mode(WrapMode::Repeat)
        .with_mipmaps();
    let data = AssetData::from(options.clone());
    assert_eq!(TextureOptions::from_data(&data), options);
    let texture: Texture = world
        .load(UnresolvedAsset::new("textures/bunny.png").with_data(options))
        .await;
    let descriptor = world.describe(&texture);
    assert_eq!(descriptor.resolution, 2.0);
    assert_eq!(descriptor.alpha_mode, AlphaMode::Straight);
    assert_eq!(descriptor.style.wrap, [WrapMode::Repeat; 3]);
    assert_eq!(descriptor.style.mag_filter, ScaleMode::Nearest);
    assert_eq!(descriptor.style.min_filter, ScaleMode::Nearest);
    assert!(descriptor.generate_mipmaps);
    // 37, 18, 9, 4, 2, 1
    assert_eq!(descriptor.mip_level_count, 6);

    world.site.take_decoded();
    for (index, is_premultiplied) in [false, true].into_iter().enumerate() {
        let mut options = TextureOptions::default();
        if is_premultiplied {
            options = options.with_alpha_mode(AlphaMode::Premultiplied);
        }
        let asset = UnresolvedAsset::new(format!("textures/bunny.png?{index}"));
        let texture: Texture = world.load(asset.with_data(options)).await;
        let is_kept = world.describe(&texture).alpha_mode == AlphaMode::Premultiplied;
        assert_eq!(is_kept, is_premultiplied);
        let decoded = world.site.take_decoded();
        assert_eq!(decoded[0].is_premultiplied, is_premultiplied);
    }

    // As in a manifest, with some nonsense.
    let nonsense = json!({"src": "textures/bunny-2.png", "data": {
        "resolution": -1, "scaleMode": "chicken", "addressModeV": "mirror-repeat",
        "maxAnisotropy": 1e9, "autoGenerateMipmaps": "yes",
    }});
    let texture: Texture = world.load(asset(nonsense)).await;
    let descriptor = world.describe(&texture);
    assert_eq!(descriptor.resolution, 1.0);
    assert_eq!(
        descriptor.style.wrap,
        [
            WrapMode::ClampToEdge,
            WrapMode::MirrorRepeat,
            WrapMode::ClampToEdge
        ]
    );
    assert_eq!(descriptor.style.max_anisotropy, 16);
    assert_eq!(descriptor.mip_level_count, 1);
}

#[async_test]
async fn files_in_memory_come_first() {
    let mut world = World::ready().await;
    world.assets.add_file("memory/note.txt", b"from memory");
    assert_eq!(world.load::<String>("memory/note.txt").await, "from memory");
    let url = format!("{BASE}memory/note.txt?v=2");
    assert_eq!(world.load::<String>(url).await, "from memory");
    assert!(world.site.take_fetched().is_empty());

    world.unload("memory/note.txt").await;
    world.assets.remove_file("memory/note.txt");
    assert!(world.try_load::<String>("memory/note.txt").await.is_err());
}

#[async_test]
async fn json_can_become_a_type_of_the_application() {
    #[derive(Debug, PartialEq, Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Test {
        test_number: u32,
        test_string: String,
    }
    let mut world = World::ready().await;
    let Json(test) = world.load::<Json<Test>>("json/test.json").await;
    assert_eq!(test.test_number, 23);
    let wrong = world.try_load::<Json<Vec<u32>>>("json/test.json").await;
    assert!(matches!(wrong, Err(AssetError::WrongType { .. })));
}

#[async_test]
async fn an_update_wakes_the_application_when_there_is_something_to_do() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU32, Ordering};

    let mut world = World::ready().await;
    let calls = Arc::new(AtomicU32::new(0));
    let counted = calls.clone();
    world.assets.on_ready(move || {
        counted.fetch_add(1, Ordering::Relaxed);
    });
    world.site.pause();
    let loading = world.assets.load::<Texture>("textures/bunny.png");
    world.update();
    let before = calls.load(Ordering::Relaxed);
    world.site.resume();
    assert_eq!(calls.load(Ordering::Relaxed), before + 1);
    world.wait(loading).await.unwrap();
}

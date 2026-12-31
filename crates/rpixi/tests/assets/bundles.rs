// Ported from PixiJS v8.24.0 src/assets/__tests__/bundle.test.ts (MIT, see THIRD_PARTY_NOTICES.md).

use std::cell::RefCell;
use std::rc::Rc;

#[cfg(not(target_arch = "wasm32"))]
use pollster::test as async_test;
use rpixi::assets::{
    AssetError, AssetsManifest, AssetsOptions, BundleIdentifier, LoadOptions, LoadStrategy,
    LoadedAssets, Spritesheet, UnresolvedAsset,
};
use rpixi_core::interface::Texture;
use serde_json::{Value, json};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as async_test;

use crate::support::World;

/// An asset with a size for the progress.
fn sized(alias: &str, src: &str, size: f64) -> UnresolvedAsset {
    UnresolvedAsset::new(src)
        .with_alias(alias)
        .with_progress_size(size)
}

async fn load_bundle(world: &mut World, name: &str) -> LoadedAssets {
    let loading = world.assets.load_bundle(name, LoadOptions::default());
    world.wait(loading).await.unwrap()
}

const PAIR: [(&str, &str); 2] = [
    ("bunny", "textures/bunny.{png,webp}"),
    ("spritesheet", "spritesheet/spritesheet.json"),
];

/// Keeps what is reported.
fn recorder() -> (Rc<RefCell<Vec<f64>>>, LoadOptions) {
    let steps = Rc::new(RefCell::new(Vec::new()));
    let options = LoadOptions::on_progress({
        let steps = steps.clone();
        move |step| steps.borrow_mut().push(step)
    });
    (steps, options)
}

#[async_test]
async fn should_add_and_load_bundle() {
    let mut world = World::ready().await;
    world.assets.add_bundle("testBundle", PAIR);
    let assets = load_bundle(&mut world, "testBundle").await;
    let bunny: Texture = assets.get("bunny").unwrap();
    assert!(world.origin(&bunny).ends_with("bunny.webp"));
    assert!(assets.get::<Rc<Spritesheet>>("spritesheet").is_ok());
}

#[async_test]
async fn should_give_a_correct_progress_update() {
    let mut world = World::ready().await;
    world.assets.add_bundle("testBundle", PAIR);
    let (steps, options) = recorder();
    let loading = world.assets.load_bundle("testBundle", options);
    let assets = world.wait(loading).await.unwrap();
    assert_eq!(*steps.borrow(), [0.5, 1.0]);
    assert!(assets.contains("bunny") && assets.contains("spritesheet"));
}

#[async_test]
async fn should_give_a_correct_progress_update_with_progress_size() {
    let mut world = World::ready().await;
    let assets = [
        sized("bunny", PAIR[0].1, 100.0),
        sized("spritesheet", PAIR[1].1, 900.0),
    ];
    world.assets.add_bundle("testBundle", assets);
    let (steps, options) = recorder();
    let loading = world.assets.load_bundle("testBundle", options);
    world.wait(loading).await.unwrap();
    let steps = steps.borrow();
    assert_eq!(steps.len(), 2);
    assert!(steps[0] == 0.1 || steps[0] == 0.9);
    assert_eq!(steps[1], 1.0);
}

#[async_test]
async fn should_give_a_correct_progress_update_with_multiple_bundles_and_progress_size() {
    let mut world = World::ready().await;
    let bunny = UnresolvedAsset::from_json(json!({
        "alias": ["bunny", "b"],
        "src": [
            {"src": "textures/bunny.png", "progressSize": 400},
            {"src": "textures/bunny.webp", "progressSize": 100},
        ],
    }));
    let sheet = |name, size| sized(name, PAIR[1].1, size);
    let assets = &world.assets;
    assets.add_bundle("testBundle", [bunny.unwrap(), sheet("spritesheet", 900.0)]);
    assets.add_bundle(
        "testBundle2",
        [
            sized("bunny2", PAIR[0].1, 200.0),
            sheet("spritesheet2", 800.0),
        ],
    );
    let (steps, options) = recorder();
    let loading = assets.load_bundles(["testBundle", "testBundle2"], options);
    let bundles = world.wait(loading).await.unwrap();

    let steps = steps.borrow();
    assert_eq!(steps.last(), Some(&1.0));
    let mut previous = 0.0;
    let mut sizes: Vec<_> = steps
        .iter()
        .map(|step| ((step - std::mem::replace(&mut previous, *step)) * 100.0).round())
        .collect();
    sizes.sort_by(f64::total_cmp);
    assert_eq!(sizes, [5.0, 10.0, 40.0, 45.0]);
    assert!(bundles["testBundle"].contains("bunny"));
    assert!(bundles["testBundle"].contains("spritesheet"));
    assert!(bundles["testBundle2"].contains("bunny2"));
    assert!(bundles["testBundle2"].contains("spritesheet2"));
}

/// The two ways to write one.
fn manifests() -> [Value; 2] {
    let abel = "textures/profile-abel@{0.5,2}x.{jpg,webp}";
    [
        json!({"bundles": [
            {
                "name": "default",
                "assets": [
                    {"alias": "bunny", "src": "textures/bunny.png"},
                    {"alias": "profile-abel", "src": abel},
                    {"alias": "spritesheet", "src": PAIR[1].1},
                ],
            },
            {"name": "data", "assets": [{"alias": ["test.json"], "src": "json/test.json"}]},
        ]}),
        json!({"bundles": [
            {
                "name": "default",
                "assets": {
                    "bunny": "textures/bunny.png",
                    "profile-abel": abel,
                    "spritesheet": PAIR[1].1,
                },
            },
            {"name": "data", "assets": {"test.json": "json/test.json"}},
        ]}),
    ]
}

/// Loads the manifest from the server.
async fn with_manifest(manifest: &Value) -> World {
    let mut world = World::new();
    world
        .site
        .add("json/manifest.json", manifest.to_string().into_bytes());
    let options = AssetsOptions {
        manifest: Some("json/manifest.json".into()),
        ..Default::default()
    };
    world.init(options).await.unwrap();
    world
}

#[async_test]
async fn should_load_a_bundle_found_in_the_manifest() {
    for manifest in manifests() {
        let mut world = with_manifest(&manifest).await;
        let assets = load_bundle(&mut world, "default").await;
        assert!(assets.get::<Texture>("bunny").is_ok());
        assert!(assets.get::<Texture>("profile-abel").is_ok());
        assert!(assets.get::<Rc<Spritesheet>>("spritesheet").is_ok());
    }
}

#[async_test]
async fn should_load_multiple_bundles() {
    let mut world = with_manifest(&manifests()[0]).await;
    let (steps, options) = recorder();
    let loading = world.assets.load_bundles(["default", "data"], options);
    let bundles = world.wait(loading).await.unwrap();
    assert_eq!(*steps.borrow(), [0.25, 0.5, 0.75, 1.0]);
    assert_eq!(bundles["default"].iter().count(), 9);
    let json: Rc<Value> = bundles["data"].get("test.json").unwrap();
    assert_eq!(json["testNumber"], 23);
}

#[async_test]
async fn should_background_load_bundles() {
    let mut world = with_manifest(&manifests()[0]).await;
    world.assets.background_load_bundles(["default"]);
    world.until(|world| world.textures.len() == 3).await;
    let mut fetched = world.site.take_fetched();
    fetched.sort();
    assert_eq!(
        fetched,
        [
            "json/manifest.json",
            "spritesheet/spritesheet.json",
            "spritesheet/spritesheet.png",
            "textures/bunny.png",
            "textures/profile-abel@0.5x.webp",
        ]
    );
    // They are not there yet for the application, but loading them needs the server no more.
    assert!(!world.assets.has("bunny"));
    load_bundle(&mut world, "default").await;
    assert!(world.site.take_fetched().is_empty());
}

#[async_test]
async fn should_unload_bundles_correctly() {
    let mut world = World::ready().await;
    world.assets.add_bundle("testBundle", PAIR);
    let assets = load_bundle(&mut world, "testBundle").await;
    let bunny: Texture = assets.get("bunny").unwrap();
    let unloading = world.assets.unload_bundle("testBundle");
    world.wait(unloading).await.unwrap();
    assert!(!world.is_alive(&bunny));
    assert!(world.textures.is_empty());
    assert!(!world.assets.has("bunny"));
}

fn clashing() -> AssetsManifest {
    let bundle = |name: &str, src: &str| json!({"name": name, "assets": [{"alias": ["character", "character2"], "src": src}]});
    AssetsManifest::from_json(json!({"bundles": [
        bundle("bunny1", "textures/bunny.png"),
        bundle("bunny2", "textures/bunny-2.png"),
    ]}))
    .unwrap()
}

#[async_test]
async fn should_load_bundles_with_clashing_names_correctly() {
    let connector = BundleIdentifier {
        connector: Some(":".to_owned()),
        ..Default::default()
    };
    let functions = BundleIdentifier {
        create_bundle_asset_id: Some(Rc::new(|bundle, asset| format!("{asset}>-<{bundle}"))),
        extract_asset_id: Some(Rc::new(|bundle, id| {
            id.replace(&format!(">-<{bundle}"), "")
        })),
        ..Default::default()
    };
    for (identifier, id) in [
        (None, "bunny2-character"),
        (Some(connector), "bunny2:character"),
        (Some(functions), "character>-<bunny2"),
    ] {
        let mut world = World::with(AssetsOptions {
            manifest: Some(clashing().into()),
            bundle_identifier: identifier,
            ..Default::default()
        })
        .await;
        let first = load_bundle(&mut world, "bunny1").await;
        let second = load_bundle(&mut world, "bunny2").await;
        let first: Texture = first.get("character").unwrap();
        let second: Texture = second.get("character").unwrap();
        assert_ne!(first.source(), second.source());
        assert!(world.load::<Texture>(id).await.same_as(&second));
    }
}

#[async_test]
async fn should_fail_if_bundle_identifier_does_not_pair_up_correctly() {
    let mut world = World::new();
    let options = AssetsOptions {
        manifest: Some(clashing().into()),
        bundle_identifier: Some(BundleIdentifier {
            create_bundle_asset_id: Some(Rc::new(|bundle, asset| format!("{asset}>-<{bundle}"))),
            extract_asset_id: Some(Rc::new(|_, _| "no-idea".to_owned())),
            ..Default::default()
        }),
        ..Default::default()
    };
    let result = world.init(options).await;
    assert!(matches!(result, Err(AssetError::BundleIdentifier)));
}

#[async_test]
async fn should_pass_optional_data_correctly_in_a_bundle() {
    let manifest = json!({"bundles": [{
        "name": "bunny1",
        "assets": [{"alias": "character", "src": "textures/bunny.png", "data": {"otherData": "thing"}}],
    }]});
    let world = World::with(AssetsOptions {
        manifest: Some(AssetsManifest::from_json(manifest).unwrap().into()),
        ..Default::default()
    })
    .await;
    let resolved = world.assets.resolve("bunny1-character");
    assert_eq!(resolved.data.text("otherData"), Some("thing"));
}

async fn load_with_a_missing_file(
    options: LoadOptions,
) -> (usize, Result<LoadedAssets, AssetError>) {
    let errors = Rc::new(RefCell::new(0));
    let counted = errors.clone();
    let mut world = World::with(AssetsOptions {
        load_options: options.with_error(move |_, _| *counted.borrow_mut() += 1),
        ..Default::default()
    })
    .await;
    let assets = [
        ("bunny", "textures/bunny_no_img.png"),
        ("bunny2", "textures/bunny.png"),
    ];
    world.assets.add_bundle("testBundle", assets);
    let loading = world
        .assets
        .load_bundle("testBundle", LoadOptions::default());
    let result = world.wait(loading).await;
    let errors = *errors.borrow();
    (errors, result)
}

#[async_test]
async fn should_use_the_loading_strategies() {
    let (errors, result) = load_with_a_missing_file(LoadOptions::default()).await;
    assert!(result.is_err());
    assert_eq!(errors, 1);

    let retry = LoadOptions::default().with_strategy(LoadStrategy::Retry);
    let (errors, result) = load_with_a_missing_file(retry).await;
    assert!(result.is_err());
    assert_eq!(errors, 4);

    let skip = LoadOptions::default().with_strategy(LoadStrategy::Skip);
    let (errors, result) = load_with_a_missing_file(skip).await;
    let assets = result.unwrap();
    assert!(!assets.contains("bunny") && assets.contains("bunny2"));
    assert_eq!(errors, 1);
}

#[async_test]
async fn unknown_bundles_and_damaged_manifests_are_errors() {
    let mut world = World::ready().await;
    let loading = world.assets.load_bundle("none", LoadOptions::default());
    assert!(matches!(
        world.wait(loading).await,
        Err(AssetError::Missing(_))
    ));
    for manifest in [
        json!([]),
        json!({}),
        json!({"bundles": {}}),
        json!({"bundles": [1]}),
        json!({"bundles": [{"name": 1, "assets": []}]}),
        json!({"bundles": [{"name": "a", "assets": [1]}]}),
        json!({"bundles": [{"name": "a", "assets": [{"alias": "b", "src": 1}]}]}),
        json!({"bundles": [{"name": "a", "assets": [{"alias": "b", "src": "c", "data": 1}]}]}),
    ] {
        assert!(
            AssetsManifest::from_json(manifest.clone()).is_err(),
            "{manifest}"
        );
    }
}

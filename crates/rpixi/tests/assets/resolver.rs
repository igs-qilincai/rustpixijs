// Ported from PixiJS v8.24.0 src/assets/resolver/__tests__/Resolver.test.ts, sampleManifest.ts and
// src/assets/utils/__tests__/createStringVariations.test.ts (MIT, see THIRD_PARTY_NOTICES.md).

use std::rc::Rc;

use rpixi::assets::{
    Assets, AssetsManifest, FormatDetection, LocalFuture, Platform, PreferOrder, ResolveParser,
    ResolvedSrc, Resolver, UnresolvedAsset, string_variations,
};
use serde_json::json;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

use crate::support::World;

fn asset(value: serde_json::Value) -> UnresolvedAsset {
    UnresolvedAsset::from_json(value).unwrap()
}

/// One after the other by resolution and format.
fn by_resolution(formats: &[&str], resolutions: &[f64]) -> PreferOrder {
    PreferOrder::new(formats, resolutions).with_priority(&["resolution", "format"])
}

/// With the parsers that `Assets` have, which are not public by themselves.
fn assets(order: PreferOrder) -> Assets {
    let assets = World::new().assets;
    assets.prefer(order);
    assets
}

struct Detection;

impl FormatDetection for Detection {
    fn priority(&self) -> i32 {
        2
    }

    fn test(&self, _: &dyn Platform) -> LocalFuture<bool> {
        Box::pin(std::future::ready(true))
    }

    fn add(&self, formats: Vec<String>) -> Vec<String> {
        ["best", "ok", "worst"]
            .into_iter()
            .map(str::to_owned)
            .chain(formats)
            .collect()
    }
}

#[test]
fn should_load_correct_preferred_asset() {
    let assets = World::new().assets;
    assets.add_detection(Detection);
    let init = assets.init(Default::default());
    assert!(matches!(init.try_result(), Some(Ok(()))));
    assets.add(("test", ["src.worst", "src.ok", "src.best"]));
    assert_eq!(assets.resolve("test").src, "src.best");
}

#[test]
fn should_parse_using_the_spritesheet_parser() {
    let assets = World::new().assets;
    assets.init(Default::default()).detach();
    assets.add(("test", ["src@2x.webp.json", "src@2x.png.json"]));
    let resolved = assets.resolve("test");
    assert_eq!(resolved.src, "src@2x.webp.json");
    assert_eq!(resolved.format.as_deref(), Some("webp"));
    assert_eq!(resolved.resolution, Some(2.0));
}

#[test]
fn should_resolve_asset() {
    let mut resolver = Resolver::default();
    resolver.prefer(by_resolution(&["png", "webp"], &[2.0, 1.0]));
    for name in ["test-src", "test-obj"] {
        resolver.add(asset(json!({
            "alias": name,
            "src": [
                {"resolution": 1, "format": "png", "src": "my-image.png"},
                {"resolution": 2, "format": "png", "src": "my-image@2x.png"},
                {"resolution": 1, "format": "webp", "src": "my-image.webp"},
            ],
        })));
        assert_eq!(resolver.resolve_url(name), "my-image@2x.png");
    }
}

#[test]
fn should_resolve_the_correct_texture() {
    let assets = assets(by_resolution(&["jpg"], &[2.0]));
    let files = [
        "profile-abel@0.5x.jpg",
        "profile-abel@2x.jpg",
        "profile-abel@0.5x.webp",
        "profile-abel@2x.webp",
    ];
    assets.add(("test", files));
    assets.add(("test-glob", "profile-abel@{0.5,2}x.{jpg,webp}"));
    for name in ["test", "test-glob"] {
        let url = &assets.resolve(name).src;
        assert_eq!(url, "profile-abel@2x.jpg");
    }
}

#[test]
fn should_resolve_asset_without_priority() {
    let formats = || ["webp", "png"];
    for (order, expected) in [
        (
            PreferOrder::default()
                .with("resolution", [2])
                .with("format", formats()),
            "my-image@2x.png",
        ),
        (
            PreferOrder::default()
                .with("format", formats())
                .with("resolution", [2]),
            "my-image.webp",
        ),
    ] {
        let mut resolver = Resolver::default();
        resolver.add(asset(json!({
            "alias": "test",
            "src": [
                {"resolution": 1, "format": "png", "src": "my-image.png"},
                {"resolution": 2, "format": "png", "src": "my-image@2x.png"},
                {"resolution": 1, "format": "webp", "src": "my-image.webp"},
            ],
        })));
        resolver.prefer(order);
        assert_eq!(resolver.resolve_url("test"), expected);
    }
}

#[test]
fn should_be_able_to_resolve_to_a_different_string() {
    let mut resolver = Resolver::default();
    resolver.add(("test", "hello"));
    assert_eq!(resolver.resolve_url("test"), "hello");
}

fn with_aliases(aliases: &[&str]) -> Resolver {
    let mut resolver = Resolver::default();
    resolver.add(asset(json!({
        "alias": aliases,
        "src": [{"resolution": 1, "format": "png", "src": "my-image.png"}],
    })));
    for alias in aliases {
        assert_eq!(resolver.resolve_url(alias), "my-image.png");
    }
    resolver
}

#[test]
fn should_be_able_to_have_multiple_aliases() {
    let mut resolver = with_aliases(&["test", "test-2", "test-3"]);
    resolver.prefer(by_resolution(&["webp", "png"], &[2.0, 1.0]));
    for alias in ["test", "test-2", "test-3"] {
        assert_eq!(resolver.resolve_url(alias), "my-image.png");
    }
}

#[test]
fn should_be_able_to_remove_an_alias() {
    let mut resolver = with_aliases(&["test", "test-2", "test-3"]);
    resolver.remove_alias("test-2", None);
    assert!(!resolver.has_key("test-2"));
    assert_ne!(resolver.resolve_url("test-2"), "my-image.png");
}

#[test]
fn should_resolve_the_new_src_when_an_alias_is_added_again() {
    let mut resolver = Resolver::default();
    for url in ["my-image.png?t=1", "my-image.png?t=2"] {
        resolver.add(("test", url));
        assert_eq!(resolver.resolve_url("test"), url);
    }
}

#[test]
fn should_not_remove_an_alias_if_the_asset_is_not_matching() {
    let mut resolver = with_aliases(&["test", "test-2"]);
    let old = resolver.resolve("test-2");
    resolver.remove_alias("test", Some(&old));
    assert!(resolver.has_key("test-2"));
    assert_eq!(resolver.resolve_url("test-2"), "my-image.png");

    // Now for a name that stands for something else than the asset.
    resolver.add(("test", "other.png"));
    assert_eq!(resolver.resolve_url("test"), "other.png");
    resolver.remove_alias("test", Some(&old));
    assert!(resolver.has_key("test"));
}

#[test]
fn should_remove_an_alias_if_the_asset_is_provided_and_matching() {
    let mut resolver = with_aliases(&["test", "test-2"]);
    let old = resolver.resolve("test-2");
    resolver.remove_alias("test-2", Some(&old));
    assert!(!resolver.has_key("test-2"));
    assert_ne!(resolver.resolve_url("test-2"), "my-image.png");
}

#[test]
fn should_set_base_path_correctly_on_urls() {
    let mut resolver = Resolver::default();
    resolver.set_base_path(Some("http://localhost:8080/".to_owned()));
    resolver.add(("test", "bunny.png"));
    assert_eq!(
        resolver.resolve_url("test"),
        "http://localhost:8080/bunny.png"
    );
}

#[test]
fn should_be_able_to_have_multiple_preferences() {
    let mut resolver = Resolver::default();
    resolver.prefer(PreferOrder::default().with("format", ["ogg", "mp3"]));
    resolver.prefer(PreferOrder::new(&["webp", "png"], &[2.0, 1.0]));
    resolver.add(asset(json!({
        "alias": "test",
        "src": [{"resolution": 2, "format": "png", "src": "my-image.png", "progressSize": 1000}],
    })));
    resolver.add(("explode-sound", ["explode.mp3", "explode.ogg"]));
    assert_eq!(resolver.resolve_url("test"), "my-image.png");
    assert_eq!(resolver.resolve("test").progress_size, Some(1000.0));
    assert_eq!(resolver.resolve_url("explode-sound"), "explode.ogg");
}

#[test]
fn should_be_able_to_parse_strings() {
    let mut resolver = Resolver::default();
    resolver.prefer(PreferOrder::default().with("format", ["png", "webp"]));
    resolver.add(("test", ["my-image.webp", "my-image.png"]));
    assert_eq!(resolver.resolve_url("test"), "my-image.png");
}

#[test]
fn should_be_able_to_parse_strings_in_a_custom_way() {
    let assets = assets(by_resolution(&["webp", "png"], &[2.0, 1.0]));
    assets.add((
        "test",
        [
            "my-image@4x.webp",
            "my-image@2x.webp",
            "my-image@2x.png",
            "my-image.png",
        ],
    ));
    let url = &assets.resolve("test").src;
    assert_eq!(url, "my-image@2x.webp");
}

#[test]
fn should_resolve_multiple_assets() {
    let mut resolver = Resolver::default();
    for (name, url) in [
        ("test", "out1.png"),
        ("test2", "out2.png"),
        ("test3", "out4.png"),
    ] {
        resolver.add((name, url));
        let resolved = resolver.resolve(name);
        assert_eq!(resolved.alias, [name]);
        assert_eq!(resolved.src, url);
        assert_eq!(resolved.format.as_deref(), Some("png"));
        assert_eq!(resolved.parser, None);
        assert_eq!(resolved.resolution, None);
        assert!(resolved.data.is_empty());
    }
}

#[test]
fn should_find_the_preferred_order_if_partial_preference_is_set() {
    let mut resolver = Resolver::default();
    resolver.prefer(PreferOrder::new(&["webm"], &[1.0, 0.75]));
    resolver.add(("test3", ["out3.m4v", "out3.webm", "out3.mp4"]));
    let resolved = resolver.resolve("test3");
    assert_eq!(resolved.src, "out3.webm");
    assert_eq!(resolved.format.as_deref(), Some("webm"));
}

#[test]
fn should_resolve_a_bundle_id_correctly() {
    let mut resolver = Resolver::default();
    resolver.prefer(
        PreferOrder::default()
            .with("resolution", [2, 1])
            .with("format", ["webp", "png"]),
    );
    resolver.add(asset(json!({
        "alias": "test",
        "src": [
            {"resolution": 2, "format": "webp", "src": "my-spritesheet@2x.webp.json"},
            {"resolution": 0.5, "format": "webp", "src": "my-spritesheet@0.5x.webp.json"},
            {"resolution": 2, "format": "png", "src": "my-spritesheet@2x.png.json"},
            {"resolution": 0.5, "format": "png", "src": "my-spritesheet@0.5x.png.json"},
        ],
    })));
    assert_eq!(resolver.resolve_url("test"), "my-spritesheet@2x.webp.json");
}

fn with_manifest() -> Resolver {
    let png =
        |resolution: u32, src: &str| json!({"resolution": resolution, "format": "png", "src": src});
    let manifest = json!({"bundles": [
        {
            "name": "default",
            "assets": [
                {"alias": "image1", "src": [png(1, "my-sprite@2x.png"), png(2, "my-image@2x.png")]},
                {
                    "alias": "spriteSheet1",
                    "src": [png(1, "my-sprite-sheet.json"), png(2, "my-sprite-sheet@2x.json")],
                },
                {"alias": "spriteSheet2", "src": [png(1, "my-sprite-sheet-2.json")]},
                {"alias": "levelData", "src": "levelData.json"},
            ],
        },
        {
            "name": "level",
            "assets": [
                {"alias": "image3", "src": [png(1, "chicken.png"), png(2, "chicken@2x.png")]},
            ],
        },
    ]});
    let mut resolver = Resolver::default();
    resolver.add_manifest(AssetsManifest::from_json(manifest).unwrap());
    resolver
}

#[test]
fn should_get_multiple_bundle_ids_correctly() {
    let mut resolver = with_manifest();
    for (bundle, expected) in [
        ("level", &[("image3", "chicken.png", "png", Some(1.0))][..]),
        (
            "default",
            &[
                ("image1", "my-sprite@2x.png", "png", Some(1.0)),
                ("spriteSheet1", "my-sprite-sheet.json", "png", Some(1.0)),
                ("spriteSheet2", "my-sprite-sheet-2.json", "png", Some(1.0)),
                ("levelData", "levelData.json", "json", None),
            ],
        ),
    ] {
        let assets = resolver.resolve_bundle(bundle).unwrap();
        assert_eq!(assets.len(), expected.len());
        for (asset, (name, src, format, resolution)) in assets.iter().zip(expected) {
            assert_eq!(asset.0, name);
            assert_eq!(
                asset.1.alias,
                [(*name).to_owned(), format!("{bundle}-{name}")]
            );
            assert_eq!(asset.1.src, *src);
            assert_eq!(asset.1.format.as_deref(), Some(*format));
            assert_eq!(asset.1.resolution, *resolution);
            assert!(asset.1.data.is_empty());
        }
    }
    assert!(resolver.resolve_bundle("no such bundle").is_none());
}

#[test]
fn should_resolve_a_bundle_correctly() {
    let mut resolver = with_manifest();
    for (name, url) in [
        ("image1", "my-sprite@2x.png"),
        ("levelData", "levelData.json"),
        ("spriteSheet1", "my-sprite-sheet.json"),
        ("spriteSheet2", "my-sprite-sheet-2.json"),
    ] {
        assert_eq!(resolver.resolve_url(name), url);
    }
}

#[test]
fn should_parse_resolution_and_format_from_json_urls_for_both_string_and_object_sources() {
    let assets = assets(PreferOrder::new(&["webp"], &[0.5]));
    let urls = [
        ("webp", 2.0, "my-spritesheet@2x.webp.json"),
        ("webp", 0.5, "my-spritesheet@0.5x.webp.json"),
        ("png", 2.0, "my-spritesheet@2x.png.json"),
        ("png", 0.5, "my-spritesheet@0.5x.png.json"),
    ];
    let strings: Vec<_> = urls.iter().map(|(.., url)| json!(url)).collect();
    let objects: Vec<_> = urls
        .iter()
        .map(|(format, resolution, url)| json!({"format": format, "resolution": resolution, "src": url}))
        .collect();
    let parsed: Vec<_> = urls
        .iter()
        .map(|(.., url)| json!({"progressSize": 0, "src": url}))
        .collect();
    for sources in [strings, objects, parsed] {
        assets.add(asset(json!({"alias": "sheet", "src": sources})));
        let url = &assets.resolve("sheet").src;
        assert_eq!(url, "my-spritesheet@0.5x.webp.json");
    }
}

#[test]
fn should_be_able_to_resolve_a_single_string_with_options_in_braces() {
    let mut resolver = Resolver::default();
    resolver.add(("test", "my-image.{png, webp}"));
    assert_eq!(resolver.resolve_url("test"), "my-image.png");

    resolver.reset();
    resolver.add(("test", "my-image.{png,webp}"));
    resolver.prefer(PreferOrder::default().with("format", ["webp", "png"]));
    assert_eq!(resolver.resolve_url("test"), "my-image.webp");
}

#[test]
fn should_be_able_to_append_default_url_params_correctly() {
    let mut resolver = Resolver::default();
    resolver.set_default_search_pairs([("hello", "world"), ("lucky", "23")]);
    resolver.add(("test", "my-image.png"));
    let expected = "my-image.png?hello=world&lucky=23";
    assert_eq!(resolver.resolve_url("test"), expected);

    let mut resolver = Resolver::default();
    resolver.set_default_search_params("hello=world&lucky=23");
    resolver.add(("test", "my-image.png"));
    resolver.add(("test2", "my-image.png?chicken=egg"));
    assert_eq!(resolver.resolve_url("test"), expected);
    // Even if the url already has some, or has no key.
    assert_eq!(
        resolver.resolve_url("test2"),
        "my-image.png?chicken=egg&hello=world&lucky=23"
    );
    assert_eq!(resolver.resolve_url("my-image.png"), expected);
}

#[test]
fn should_not_append_default_url_params_to_data_or_blob_urls() {
    let mut resolver = Resolver::default();
    resolver.set_default_search_params("hello=world&lucky=23");
    for url in [
        "data:image/png;base64,iVBORw==",
        "blob:http://localhost/12345678-1234-1234-1234-123456789012",
        "data:image/svg+xml,%3Csvg/%3E",
    ] {
        assert_eq!(resolver.resolve_url(url), url);
    }
}

struct Custom;

impl ResolveParser for Custom {
    fn test(&self, url: &str) -> bool {
        url.contains("custom://")
    }

    fn parse(&self, url: &str) -> ResolvedSrc {
        ResolvedSrc::new(url.replace("custom://", "https://cdn.example.com/"))
    }
}

#[test]
fn should_allow_custom_parsers_to_override_src() {
    let mut resolver = Resolver::default();
    resolver.add_parser(Rc::new(Custom));
    resolver.add(("test", "custom://my-image.png"));
    assert_eq!(
        resolver.resolve_url("test"),
        "https://cdn.example.com/my-image.png"
    );
}

#[test]
fn should_parse_url_extensions_correctly() {
    let mut resolver = Resolver::default();
    for url in [
        "http://example.com/bunny.webp",
        "http://example.com/bunny.webp?abc=123&efg=456",
        "http://example.com/bunny.webp?abc#hash",
    ] {
        assert_eq!(resolver.resolve(url).format.as_deref(), Some("webp"));
    }
}

#[test]
fn should_be_able_to_resolve_format_with_query_parameters() {
    let mut resolver = Resolver::default();
    resolver.prefer(PreferOrder::default().with("format", ["webp", "png"]));
    resolver.add(("bunny", "http://example.com/bunny.{png,webp}"));
    resolver.add(("bunny2", "http://example.com/bunny.{png,webp}?abc"));
    assert_eq!(
        resolver.resolve_url("bunny"),
        "http://example.com/bunny.webp"
    );
    assert_eq!(
        resolver.resolve_url("bunny2"),
        "http://example.com/bunny.webp?abc"
    );
}

#[test]
fn string_variations_should_parse_correctly() {
    assert_eq!(
        string_variations("hell@{2,1,0.5}x.{png,webp,avif}"),
        [
            "hell@2x.png",
            "hell@2x.webp",
            "hell@2x.avif",
            "hell@1x.png",
            "hell@1x.webp",
            "hell@1x.avif",
            "hell@0.5x.png",
            "hell@0.5x.webp",
            "hell@0.5x.avif",
        ]
    );
    assert_eq!(
        string_variations("name is {chicken,wolf,sheep}"),
        ["name is chicken", "name is wolf", "name is sheep"]
    );
    assert_eq!(string_variations("hell@2x.png"), ["hell@2x.png"]);
}

#[test]
fn string_variations_are_bounded() {
    let url = "{0,1}".repeat(60);
    assert_eq!(string_variations(&url), [url]);
}

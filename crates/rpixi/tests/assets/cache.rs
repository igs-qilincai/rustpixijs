// Ported from PixiJS v8.24.0 src/assets/cache/__tests__/Cache.test.ts (MIT, see THIRD_PARTY_NOTICES.md).

use std::rc::Rc;

use indexmap::IndexMap;
use rpixi::assets::{Asset, Cache, CacheParser, FromAsset};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

struct TestParser;

impl CacheParser for TestParser {
    fn test(&self, asset: &Asset) -> bool {
        matches!(asset, Asset::Text(_))
    }

    fn cacheable_assets(&self, keys: &[String], asset: &Asset) -> IndexMap<String, Asset> {
        let text = String::from_asset(asset).unwrap();
        keys.iter()
            .map(|key| (key.clone(), hello(&format!("{text}-{key}"))))
            .collect()
    }
}

fn hello(text: &str) -> Asset {
    Asset::Text(text.into())
}

fn cache_with(keys: &[&str]) -> Cache {
    let mut cache = Cache::default();
    cache.add_parser(Rc::new(TestParser));
    let keys: Vec<_> = keys.iter().map(|key| (*key).to_owned()).collect();
    cache.set(&keys, &hello("hello"));
    cache
}

fn text(cache: &Cache, key: &str) -> Option<String> {
    cache.get(key).and_then(String::from_asset)
}

#[test]
fn should_process_a_custom_parser_correctly() {
    let cache = cache_with(&["test"]);
    assert_eq!(text(&cache, "test").as_deref(), Some("hello-test"));
}

#[test]
fn should_process_multiple_keys_with_a_custom_parser_correctly() {
    let cache = cache_with(&["test", "chicken"]);
    assert_eq!(text(&cache, "test").as_deref(), Some("hello-test"));
    assert_eq!(text(&cache, "chicken").as_deref(), Some("hello-chicken"));
}

#[test]
fn should_remove_keys_with_a_custom_parser_correctly() {
    let mut cache = cache_with(&["test"]);
    cache.remove("test");
    assert!(!cache.has("test"));
}

#[test]
fn should_remove_multiple_keys_with_a_custom_parser_correctly() {
    let mut cache = cache_with(&["test", "chicken"]);
    cache.remove("test");
    assert!(!cache.has("test"));
    assert!(!cache.has("chicken"));
    assert!(cache.is_empty());
}

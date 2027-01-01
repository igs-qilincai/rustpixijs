//! A custom parser shares images with other files and with standalone requests.

use std::rc::Rc;

#[cfg(not(target_arch = "wasm32"))]
use pollster::test as async_test;
use rpixi::assets::{
    Asset, AssetError, Custom, FromAsset, LoadContext, LoaderParser, LocalFuture, ResolvedAsset,
};
use rpixi_core::interface::{Texture, TextureDescriptor};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as async_test;

use crate::support::{BASE, World};

mod reentry;

const PAGE: &str = "textures/bunny.png";
const OTHER: &str = "textures/bunny-2.png";

type Pages = Custom<Vec<Texture>>;

struct Bundle(Option<Texture>);

impl LoaderParser for Bundle {
    fn id(&self) -> &str {
        "testPages"
    }

    fn test(&self, url: &str, _: &ResolvedAsset) -> bool {
        url.ends_with(".pages")
    }

    fn load(
        &self,
        url: &str,
        _: &Rc<ResolvedAsset>,
        ctx: &LoadContext,
    ) -> LocalFuture<Result<Asset, AssetError>> {
        let (ctx, url, supplied) = (ctx.clone(), url.to_owned(), self.0.clone());
        Box::pin(async move {
            let mut pages = Vec::new();
            for name in ctx.fetch_text(&url).await?.split_whitespace() {
                if name == "wait" {
                    ctx.fetch(&format!("{BASE}resume")).await?;
                    continue;
                }
                if name == "supplied" {
                    pages.push(supplied.clone().expect("a supplied texture"));
                    continue;
                }
                let request = ResolvedAsset::new(format!("{BASE}{name}"), Default::default());
                let asset = ctx.load_shared(request).await?;
                pages.push(Texture::convert(name, asset.as_ref())?);
            }
            let ids = pages.iter().map(Texture::source).collect::<Vec<_>>();
            Ok(Asset::custom_with_textures(pages, ids))
        })
    }

    fn unload(
        &self,
        _: Asset,
        asset: &Rc<ResolvedAsset>,
        ctx: &LoadContext,
    ) -> LocalFuture<Result<(), AssetError>> {
        let wait = asset.src.ends_with("delayed.pages");
        let fail = asset.src.ends_with("error.pages");
        let ctx = ctx.clone();
        Box::pin(async move {
            if wait {
                ctx.fetch(&format!("{BASE}resume")).await?;
            }
            if fail {
                return Err(AssetError::Unsupported("cannot release bundle".to_owned()));
            }
            Ok(())
        })
    }
}

async fn ready() -> World {
    let world = World::ready().await;
    world.assets.add_parser(Bundle(None));
    world
        .site
        .add("left.pages", format!("{PAGE} {PAGE}").into_bytes());
    world.site.add("right.pages", PAGE.as_bytes());
    world
}

#[async_test]
async fn standalone_requests_and_two_parents_release_in_any_order() {
    for order in [
        [PAGE, "left.pages", "right.pages"],
        ["right.pages", PAGE, "left.pages"],
        ["left.pages", "right.pages", PAGE],
    ] {
        let mut world = ready().await;
        let left = world.assets.load::<Pages>("left.pages");
        let standalone = world.assets.load::<Texture>(PAGE);
        let right = world.assets.load::<Pages>("right.pages");
        let page = world.wait(standalone).await.unwrap();
        let left = world.wait(left).await.unwrap();
        let right = world.wait(right).await.unwrap();
        assert_eq!(left.0.len(), 2);
        assert!(
            left.0
                .iter()
                .chain(right.0.iter())
                .all(|item| item.same_as(&page))
        );
        assert_eq!(world.textures.len(), 1);
        for (index, name) in order.into_iter().enumerate() {
            world.unload(name).await;
            assert_eq!(world.is_alive(&page), index < 2, "{order:?}");
            assert!(!world.assets.has(name));
        }
    }
}

#[async_test]
async fn failed_parsing_drops_only_its_own_reservations() {
    let mut world = ready().await;
    world.site.add(
        "bad.pages",
        format!("{PAGE} {OTHER} missing.png").into_bytes(),
    );
    let first: Pages = world.load("left.pages").await;
    assert!(world.try_load::<Pages>("bad.pages").await.is_err());
    assert_eq!(world.textures.len(), 1);
    assert!(world.is_alive(&first.0[0]));
    world.unload("left.pages").await;
    assert!(world.textures.is_empty());
    world.site.add("bad.pages", OTHER.as_bytes());
    let good: Pages = world.load("bad.pages").await;
    assert!(world.is_alive(&good.0[0]));
    world.unload("bad.pages").await;
    assert!(world.textures.is_empty());
}

#[async_test]
async fn an_unfinished_parent_protects_its_pages_during_ordinary_unload_and_reload() {
    let mut world = ready().await;
    let page: Texture = world.load(PAGE).await;
    world
        .site
        .add("held.pages", format!("{PAGE} wait").into_bytes());
    world.site.add("resume", b"");
    world.site.hold("resume");
    let loading = world.assets.load::<Pages>("held.pages");
    world
        .until(|world| {
            world
                .site
                .take_fetched()
                .iter()
                .any(|name| name == "resume")
        })
        .await;
    world.unload(PAGE).await;
    assert!(world.is_alive(&page));
    let again: Texture = world.load(PAGE).await;
    assert!(again.same_as(&page));
    world.site.resume();
    assert!(world.wait(loading).await.unwrap().0[0].same_as(&page));
    world.unload("held.pages").await;
    assert!(world.is_alive(&page));
    world.unload(PAGE).await;
    assert!(world.textures.is_empty());
}

#[async_test]
async fn a_destroyed_page_invalidates_all_parents_without_unloading_its_replacement() {
    let mut world = ready().await;
    world
        .site
        .add("pair.pages", format!("{PAGE} {OTHER}").into_bytes());
    let pair: Pages = world.load("pair.pages").await;
    let old: Asset = world.load("left.pages").await;
    assert!(old.same_as(&old.clone()));
    assert!(world.textures.destroy(pair.0[0].source()));
    let new: Pages = world.load("left.pages").await;
    assert!(!world.assets.has("pair.pages"));
    assert!(!new.0[0].same_as(&pair.0[0]));
    assert!(world.is_alive(&new.0[0]));
    world.until(|world| !world.is_alive(&pair.0[1])).await;
    assert_eq!(world.textures.len(), 1);
    world.unload("left.pages").await;
    assert!(world.textures.is_empty());
}

#[async_test]
async fn texture_liveness_is_distinct_from_ownership() {
    let mut world = World::ready().await;
    let supplied: Texture = world
        .textures
        .create(TextureDescriptor::new(1, 1), vec![255; 4])
        .unwrap()
        .into();
    world.assets.add_parser(Bundle(Some(supplied.clone())));
    world.site.add("mine.pages", b"supplied");
    let pages: Pages = world.load("mine.pages").await;
    assert!(pages.0[0].same_as(&supplied));
    world.unload("mine.pages").await;
    assert!(world.is_alive(&supplied));
    world.load::<Pages>("mine.pages").await;
    assert!(world.textures.destroy(supplied.source()));
    world.update();
    assert!(!world.assets.has("mine.pages"));
    assert!(world.try_load::<Pages>("mine.pages").await.is_err());
}

#[async_test]
async fn manually_cached_textures_are_checked_and_released_outside_the_cache_borrow() {
    struct Observe(rpixi::assets::Assets);
    impl Drop for Observe {
        fn drop(&mut self) {
            assert!(!self.0.has("custom"));
        }
    }
    let mut world = World::ready().await;
    let id = world
        .textures
        .create(TextureDescriptor::new(1, 1), vec![255; 4])
        .unwrap();
    let register = |world: &World| {
        let value = Observe(world.assets.clone());
        world
            .assets
            .set("custom", &Asset::custom_with_textures(value, vec![id]));
    };
    register(&world);
    world.update();
    assert!(world.assets.has("custom"));
    assert!(world.textures.destroy(id));
    world.update();
    assert!(!world.assets.has("custom"));
    register(&world);
    world.update();
    assert!(!world.assets.has("custom"));
}

#[async_test]
async fn cycles_fail_without_holding_the_parent() {
    let mut world = ready().await;
    world
        .site
        .add("cycle.pages", format!("{PAGE} cycle.pages").into_bytes());
    assert!(world.try_load::<Pages>("cycle.pages").await.is_err());
    assert!(world.textures.is_empty());
    world.site.add("a.pages", b"b.pages");
    world.site.add("b.pages", b"a.pages");
    assert!(world.try_load::<Pages>("a.pages").await.is_err());
    assert!(world.textures.is_empty());
}

#[async_test]
async fn reloading_the_same_url_during_unload_cannot_release_its_new_pages() {
    let mut world = ready().await;
    world.site.add("delayed.pages", PAGE.as_bytes());
    world.site.add("resume", b"");
    let old: Pages = world.load("delayed.pages").await;
    world.site.hold("resume");
    let unloading = world.assets.unload("delayed.pages");
    world
        .until(|world| {
            world
                .site
                .take_fetched()
                .iter()
                .any(|name| name == "resume")
        })
        .await;
    assert!(world.textures.destroy(old.0[0].source()));
    let newer: Pages = world.load("delayed.pages").await;
    assert!(!newer.0[0].same_as(&old.0[0]));
    world.site.resume();
    world.wait(unloading).await.unwrap();
    assert!(world.is_alive(&newer.0[0]));
    assert!(world.assets.has("delayed.pages"));
    world.unload("delayed.pages").await;
    assert!(world.textures.is_empty());
}

#[async_test]
async fn a_failing_parent_unload_still_releases_its_dependencies() {
    let mut world = ready().await;
    world.site.add("error.pages", PAGE.as_bytes());
    world.load::<Pages>("error.pages").await;
    let unloading = world.assets.unload("error.pages");
    assert!(world.wait(unloading).await.is_err());
    assert!(world.textures.is_empty());
}

#[async_test]
async fn standalone_unload_is_safe_while_the_shared_page_is_still_loading() {
    let mut world = ready().await;
    world.site.hold(PAGE);
    let left = world.assets.load::<Pages>("left.pages");
    world
        .until(|world| world.site.take_fetched().iter().any(|name| name == PAGE))
        .await;
    let page = world.assets.load::<Texture>(PAGE);
    let unloading = world.assets.unload(PAGE);
    world.update();
    assert!(!unloading.is_finished());
    world.site.resume();
    let left = world.wait(left).await.unwrap();
    world.wait(unloading).await.unwrap();
    let page = world.wait(page).await.unwrap();
    assert!(world.is_alive(&page));
    assert!(!world.assets.has(PAGE));
    assert!(page.same_as(&left.0[0]));
    world.unload("left.pages").await;
    assert!(world.textures.is_empty());
}

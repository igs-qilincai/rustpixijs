// Ported from PixiJS v8.24.0 src/assets/loader/__tests__/Loader.test.ts (MIT, see THIRD_PARTY_NOTICES.md), with
// more cases for loading at the same time. Fonts and SVG files are in fonts.rs and shapes.rs.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

#[cfg(not(target_arch = "wasm32"))]
use pollster::test as async_test;
use rpixi::assets::{
    Asset, AssetData, AssetError, AssetsOptions, LoadContext, LoadOptions, LoadStrategy,
    LoaderParser, LocalFuture, ResolvedAsset, UnresolvedAsset,
};
use rpixi_core::interface::{Texture, TextureDescriptor};
use serde_json::{Value, json};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as async_test;

use crate::support::{World, take_warnings};

#[async_test]
async fn should_load_a_single_image() {
    let mut world = World::ready().await;
    let texture: Texture = world.load("textures/bunny.png").await;
    assert_eq!(world.size(&texture), (26.0, 37.0));
}

#[async_test]
async fn should_load_a_single_image_once_after_multiple_loads() {
    let mut world = World::ready().await;
    let loading: Vec<_> = (0..10)
        .map(|_| world.assets.load::<Texture>("textures/bunny.png"))
        .collect();
    let mut textures = Vec::new();
    for loading in loading {
        textures.push(world.wait(loading).await.unwrap());
    }
    assert!(textures.iter().all(|texture| texture.same_as(&textures[0])));
    assert_eq!(world.site.take_fetched(), ["textures/bunny.png"]);
    assert_eq!(world.textures.len(), 1);
}

#[async_test]
async fn should_load_multiple_images() {
    let mut world = World::ready().await;
    let urls = ["textures/bunny.png", "textures/bunny-2.png"];
    let loading = world.assets.load_all(urls, LoadOptions::default());
    let textures = world.wait(loading).await.unwrap();
    let [first, second] = urls.map(|url| textures.get::<Texture>(url).unwrap());
    assert_ne!(first.source(), second.source());
}

#[async_test]
async fn should_load_json_file() {
    let mut world = World::ready().await;
    let json: Rc<Value> = world.load("json/test.json").await;
    let expected = json!({"testNumber": 23, "testString": "Test String 23"});
    assert_eq!(*json, expected);
}

#[async_test]
async fn should_load_text_without_byte_order_mark() {
    let mut world = World::ready().await;
    assert_eq!(world.load::<String>("text/note.txt").await, "Käse\n");
}

/// Always gives the same text.
struct Fixed(&'static str);

impl LoaderParser for Fixed {
    fn id(&self) -> &str {
        "fixed"
    }

    fn name(&self) -> &str {
        "loadFixed"
    }

    fn load(
        &self,
        _: &str,
        _: &Rc<ResolvedAsset>,
        _: &LoadContext,
    ) -> LocalFuture<Result<Asset, AssetError>> {
        Box::pin(std::future::ready(Ok(Asset::Text(self.0.into()))))
    }
}

struct Whatever;

impl LoaderParser for Whatever {
    fn id(&self) -> &str {
        "test"
    }

    fn priority(&self) -> i32 {
        3
    }

    fn test(&self, _: &str, _: &ResolvedAsset) -> bool {
        true
    }

    fn load(
        &self,
        url: &str,
        asset: &Rc<ResolvedAsset>,
        _: &LoadContext,
    ) -> LocalFuture<Result<Asset, AssetError>> {
        let text = format!("{url}{}", asset.data.number("whatever").unwrap());
        Box::pin(std::future::ready(Ok(Asset::Text(text.into()))))
    }
}

#[async_test]
async fn should_load_with_meta_data() {
    let mut world = World::ready().await;
    world.assets.add_parser(Whatever);
    let data = AssetData::new().with("whatever", 23);
    let asset = UnresolvedAsset::new("textures/bunny.png").with_data(data);
    let text: String = world.load(asset).await;
    assert_eq!(text, "https://example.com/assets/textures/bunny.png23");
}

#[async_test]
async fn should_unload_a_texture() {
    let mut world = World::ready().await;
    let texture: Texture = world.load("textures/bunny.png").await;
    assert!(world.is_alive(&texture));
    world.unload("textures/bunny.png").await;
    assert!(!world.is_alive(&texture));
    assert!(world.textures.is_empty());
}

#[async_test]
async fn should_warn_if_a_specified_parser_does_not_exist() {
    let mut world = World::ready().await;
    let asset = UnresolvedAsset::new("textures/bunny.png").with_parser("chicken");
    world.load::<Texture>(asset).await;
    assert_eq!(
        take_warnings(),
        [
            "[Assets] specified load parser \"chicken\" not found while loading \
          https://example.com/assets/textures/bunny.png"
        ]
    );
}

#[async_test]
async fn should_warn_if_a_parser_is_added_with_the_same_name() {
    let world = World::ready().await;
    world.assets.add_parser(Whatever);
    assert!(take_warnings().is_empty());
    world.assets.add_parser(Whatever);
    assert_eq!(take_warnings(), ["[Assets] parser id conflict \"test\""]);
}

#[async_test]
async fn the_last_parser_with_a_name_is_used() {
    let mut world = World::ready().await;
    world.assets.add_parser(Fixed("first"));
    world.assets.add_parser(Fixed("second"));
    assert_eq!(take_warnings().len(), 1);
    for name in ["fixed", "loadFixed"] {
        let asset = UnresolvedAsset::new(format!("{name}.xyz")).with_parser(name);
        assert_eq!(world.load::<String>(asset).await, "second");
    }
}

#[async_test]
async fn should_load_and_parse_with_specified_loader() {
    let mut world = World::ready().await;
    for name in ["loadTextures", "texture"] {
        let asset = UnresolvedAsset::new("textures/bunny.other").with_parser(name);
        let texture: Texture = world.load(asset).await;
        assert_eq!(world.size(&texture), (26.0, 37.0));
    }
}

#[async_test]
async fn should_error_out_if_loader_fails() {
    let mut world = World::ready().await;
    let error = world
        .try_load::<Texture>("textures/bunny_no_img.png")
        .await
        .unwrap_err();
    assert!(matches!(
        error.cause(),
        AssetError::Status { status: 404, .. }
    ));
    assert_eq!(
        error.to_string(),
        "failed to load https://example.com/assets/textures/bunny_no_img.png: \
         the server answered with 404 Not Found"
    );
}

/// Counts calls.
fn counter() -> (Rc<Cell<u32>>, impl Fn() + 'static) {
    let count = Rc::new(Cell::new(0));
    let counted = count.clone();
    (count, move || counted.set(counted.get() + 1))
}

async fn load_missing(options: LoadOptions) -> (u32, Result<Option<Texture>, AssetError>, World) {
    let (count, add) = counter();
    let mut world = World::with(AssetsOptions {
        load_options: options.with_error(move |error, asset| {
            assert!(matches!(error, AssetError::Status { status: 404, .. }));
            assert!(asset.src.ends_with("bunny_no_img.png"));
            add();
        }),
        ..Default::default()
    })
    .await;
    let result = world.try_load("textures/bunny_no_img.png").await;
    (count.get(), result, world)
}

#[async_test]
async fn should_use_the_throw_loading_strategy_by_default() {
    let (errors, result, _) = load_missing(LoadOptions::default()).await;
    assert!(result.is_err());
    assert_eq!(errors, 1);
}

#[async_test]
async fn should_use_the_retry_loading_strategy_when_set() {
    let options = LoadOptions::default().with_strategy(LoadStrategy::Retry);
    let (errors, result, world) = load_missing(options).await;
    assert!(result.is_err());
    assert_eq!(errors, 4);
    assert_eq!(world.site.take_fetched().len(), 4);
    assert_eq!(world.site.take_naps(), [Duration::from_millis(250); 3]);

    let options = LoadOptions::default().with_retries(1, Duration::from_secs(1));
    let (errors, _, world) = load_missing(options).await;
    assert_eq!(errors, 2);
    assert_eq!(world.site.take_naps(), [Duration::from_secs(1)]);
}

#[async_test]
async fn should_use_the_skip_loading_strategy_when_set() {
    let options = LoadOptions::default().with_strategy(LoadStrategy::Skip);
    let (errors, result, mut world) = load_missing(options).await;
    assert!(result.unwrap().is_none());
    assert_eq!(errors, 1);

    // Without `Option`, a type has no value for what is missing.
    let result = world.try_load::<Texture>("textures/bunny_no_img.png").await;
    assert!(matches!(result, Err(AssetError::Missing(_))));
}

#[async_test]
async fn should_use_custom_load_options_when_provided() {
    let mut world = World::ready().await;
    let (errors, add_error) = counter();
    let (steps, add_step) = counter();
    let options = LoadOptions::default()
        .with_strategy(LoadStrategy::Skip)
        .with_error(move |_, _| add_error())
        .with_progress(move |_| add_step());
    let missing = "textures/bunny_no_img.png";
    let loading = world.assets.load_with::<Option<Texture>>(missing, options);
    assert!(world.wait(loading).await.unwrap().is_none());
    assert_eq!((errors.get(), steps.get()), (1, 1));
    // They were only for that call.
    assert!(world.try_load::<Option<Texture>>(missing).await.is_err());
}

#[async_test]
async fn a_retry_can_succeed() {
    let mut world = World::ready().await;
    let site = world.site.clone();
    let options = LoadOptions::default()
        .with_retries(2, Duration::from_millis(1))
        .with_error(move |_, _| site.add("late.txt", b"here"));
    let loading = world.assets.load_with::<String>("late.txt", options);
    assert_eq!(world.wait(loading).await.unwrap(), "here");
    assert_eq!(world.site.take_fetched(), ["late.txt", "late.txt"]);
}

#[async_test]
async fn a_failure_does_not_stop_the_next_attempt_of_someone_else() {
    let mut world = World::ready().await;
    let site = world.site.clone();
    let options = LoadOptions::default()
        .with_retries(1, Duration::from_millis(1))
        .with_error(move |_, _| site.add("late.txt", b"here"));
    let first = world.assets.load_with::<String>("late.txt", options);
    let second = world.assets.load::<String>("late.txt");
    assert!(world.wait(second).await.is_err());
    let third = world.assets.load::<String>("late.txt");
    assert_eq!(world.wait(third).await.unwrap(), "here");
    assert_eq!(world.wait(first).await.unwrap(), "here");
    assert_eq!(world.site.take_fetched(), ["late.txt", "late.txt"]);
}

#[async_test]
async fn a_failed_file_can_be_loaded_later() {
    let mut world = World::ready().await;
    assert!(world.try_load::<String>("late.txt").await.is_err());
    world.site.add("late.txt", b"here");
    assert_eq!(world.load::<String>("late.txt").await, "here");
}

#[async_test]
async fn files_without_a_parser_are_missing() {
    let mut world = World::ready().await;
    world.site.add("strange.xyz", b"?");
    let result = world.try_load::<Asset>("strange.xyz").await;
    assert!(matches!(result, Err(AssetError::Missing(_))));
    assert_eq!(take_warnings().len(), 1);
    assert!(world.site.take_fetched().is_empty());
}

/// For a build with `--no-default-features --features png,jpeg,webp`.
#[cfg(not(any(feature = "text", feature = "bitmap-text")))]
#[async_test]
async fn files_of_disabled_features_name_the_feature() {
    let mut world = World::ready().await;
    for (url, feature) in [
        ("a.ttf", "text"),
        ("a.woff2?v=1", "text"),
        ("data:font/otf,abc", "text"),
        ("a.fnt", "bitmap-text"),
    ] {
        let error = world.try_load::<Option<Asset>>(url).await.unwrap_err();
        assert!(matches!(error.cause(), AssetError::Unsupported(_)));
        assert!(
            error.to_string().contains(&format!("`{feature}`")),
            "{error}"
        );
    }
}

#[async_test]
async fn the_wrong_type_is_an_error_that_changes_nothing() {
    let mut world = World::ready().await;
    let result = world.try_load::<Texture>("json/test.json").await;
    assert!(matches!(result, Err(AssetError::WrongType { .. })));
    assert!(world.try_load::<Rc<Value>>("json/test.json").await.is_ok());
    assert_eq!(world.site.take_fetched().len(), 1);
}

#[async_test]
async fn unloading_while_loading_waits_and_leaves_nothing() {
    let mut world = World::ready().await;
    world.site.pause();
    let loading = world.assets.load::<Texture>("textures/bunny.png");
    let unloading = world.assets.unload("textures/bunny.png");
    world.update();
    assert!(!loading.is_finished() && !unloading.is_finished());
    world.site.resume();
    world.wait(unloading).await.unwrap();
    let texture = world.wait(loading).await.unwrap();
    assert!(!world.is_alive(&texture));
    assert!(world.textures.is_empty());

    let again: Texture = world.load("textures/bunny.png").await;
    assert!(world.is_alive(&again));
}

#[async_test]
async fn loading_right_after_unloading_gives_a_new_texture() {
    let mut world = World::ready().await;
    let old: Texture = world.load("textures/bunny.png").await;
    let unloading = world.assets.unload("textures/bunny.png");
    let loading = world.assets.load::<Texture>("textures/bunny.png");
    world.wait(unloading).await.unwrap();
    let new = world.wait(loading).await.unwrap();
    assert!(world.is_alive(&new) && !world.is_alive(&old));
    assert_eq!(world.textures.len(), 1);
}

#[async_test]
async fn repeated_loading_does_not_leak() {
    let mut world = World::ready().await;
    for _ in 0..50 {
        world.load::<Texture>("textures/bunny.png").await;
        world.load::<Asset>("spritesheet/spritesheet.json").await;
        assert_eq!(world.textures.len(), 2);
        world.unload("spritesheet/spritesheet.json").await;
        world.unload("textures/bunny.png").await;
        assert!(world.textures.is_empty());
    }
    assert!(take_warnings().is_empty());
}

#[async_test]
async fn loading_goes_on_without_anyone_waiting() {
    let mut world = World::ready().await;
    world.assets.load::<Texture>("textures/bunny.png").detach();
    world
        .until(|world| world.assets.has("textures/bunny.png"))
        .await;
    assert_eq!(world.textures.len(), 1);
}

#[async_test]
async fn dropping_the_assets_cancels_loading() {
    let world = World::ready().await;
    let clone = world.assets.clone();
    let loading = world.assets.load::<Texture>("textures/bunny.png");
    drop(world);
    assert!(!loading.is_finished());
    drop(clone);
    assert!(matches!(
        loading.try_result(),
        Some(Err(AssetError::Cancelled))
    ));
}

#[async_test]
async fn resetting_cancels_loading_and_frees_everything() {
    let mut world = World::ready().await;
    let texture: Texture = world.load("textures/bunny.png").await;
    let loading = world.assets.load::<Texture>("textures/bunny-2.png");
    world.assets.reset();
    assert!(matches!(
        loading.try_result(),
        Some(Err(AssetError::Cancelled))
    ));
    assert!(!world.assets.has("textures/bunny.png"));
    world.update();
    assert!(!world.is_alive(&texture));
    assert!(world.textures.is_empty());

    world.init(Default::default()).await.unwrap();
    let texture: Texture = world.load("textures/bunny.png").await;
    assert!(world.is_alive(&texture));
}

#[async_test]
async fn resetting_drops_changes_that_wait_for_the_library() {
    let mut world = World::ready().await;
    let (count, add) = counter();
    let change = world.assets.context().commit(move |_| {
        add();
        Ok(())
    });
    world.assets.reset();
    world.update();
    assert!(matches!(change.await, Err(AssetError::Cancelled)));
    assert_eq!(count.get(), 0);
}

/// Makes a texture before it waits for a file.
struct Slow;

impl LoaderParser for Slow {
    fn id(&self) -> &str {
        "slow"
    }

    fn load(
        &self,
        url: &str,
        _: &Rc<ResolvedAsset>,
        ctx: &LoadContext,
    ) -> LocalFuture<Result<Asset, AssetError>> {
        let (ctx, url) = (ctx.clone(), url.to_owned());
        Box::pin(async move {
            let descriptor = TextureDescriptor::new(1, 1);
            let texture = ctx.create_texture(&url, descriptor, vec![vec![0; 4]]);
            let texture = texture.await?;
            ctx.fetch(&url).await?;
            Ok(Asset::Texture(texture))
        })
    }
}

#[async_test]
async fn resetting_frees_textures_of_assets_that_are_not_done() {
    let mut world = World::ready().await;
    world.assets.add_parser(Slow);
    world.site.pause();
    let asset = UnresolvedAsset::new("slow.xyz").with_parser("slow");
    let loading = world.assets.load::<Texture>(asset);
    world.update();
    assert_eq!(world.textures.len(), 1);
    assert!(!loading.is_finished());
    world.assets.reset();
    world.update();
    assert!(world.textures.is_empty());
}

/// Loads another file of the same kind, whose name is the content of the file.
struct Chain;

impl LoaderParser for Chain {
    fn id(&self) -> &str {
        "chain"
    }

    fn test(&self, url: &str, _: &ResolvedAsset) -> bool {
        url.ends_with(".chain")
    }

    fn load(
        &self,
        url: &str,
        _: &Rc<ResolvedAsset>,
        ctx: &LoadContext,
    ) -> LocalFuture<Result<Asset, AssetError>> {
        let (ctx, url) = (ctx.clone(), url.to_owned());
        Box::pin(async move {
            let next = ctx.fetch_text(&url).await?;
            if next.is_empty() {
                return Ok(Asset::Text(url.into()));
            }
            let next = format!("https://example.com/assets/{next}");
            let end = ctx.load(ResolvedAsset::new(next, AssetData::new())).await?;
            end.ok_or(AssetError::Other("nothing there".to_owned()))
        })
    }
}

#[async_test]
async fn files_that_need_each_other_do_not_wait_for_ever() {
    let mut world = World::ready().await;
    world.assets.add_parser(Chain);
    for (name, next) in [
        ("a", "b.chain"),
        ("b", "c.chain"),
        ("c", ""),
        ("x", "y.chain"),
    ] {
        world
            .site
            .add(&format!("{name}.chain"), next.as_bytes().to_vec());
    }
    world.site.add("y.chain", b"x.chain");
    world.site.add("self.chain", b"self.chain");

    let end: String = world.load("a.chain").await;
    assert_eq!(end, "https://example.com/assets/c.chain");
    for name in ["x.chain", "self.chain"] {
        let error = world.try_load::<String>(name).await.unwrap_err();
        assert!(matches!(error.cause(), AssetError::Cycle(_)), "{error}");
    }
    let (x, y) = (
        world.assets.load::<String>("x.chain"),
        world.assets.load::<String>("y.chain"),
    );
    assert!(world.wait(x).await.is_err());
    assert!(world.wait(y).await.is_err());
}

#[async_test]
async fn files_can_need_each_other_at_different_times() {
    let mut world = World::ready().await;
    world.assets.add_parser(Chain);
    let point = |world: &World, from: &str, to: &str| {
        world.site.add(from, to.as_bytes().to_vec());
        world.site.add(to, b"");
    };
    let url = |name| format!("https://example.com/assets/{name}");
    // One after the other
    point(&world, "a.chain", "b.chain");
    assert_eq!(world.load::<String>("a.chain").await, url("b.chain"));
    world.unload("a.chain").await;
    world.unload("b.chain").await;
    point(&world, "b.chain", "a.chain");
    assert_eq!(world.load::<String>("b.chain").await, url("a.chain"));

    // After a reset
    point(&world, "x.chain", "y.chain");
    world.site.hold("y.chain");
    world.site.take_fetched();
    let loading = world.assets.load::<String>("x.chain");
    world.update();
    assert_eq!(world.site.take_fetched(), ["x.chain", "y.chain"]);
    world.assets.reset();
    assert!(loading.is_finished());
    world.site.resume();
    world.init(Default::default()).await.unwrap();
    point(&world, "y.chain", "x.chain");
    assert_eq!(world.load::<String>("y.chain").await, url("x.chain"));
}

#[async_test]
async fn callbacks_can_use_the_assets() {
    let mut world = World::ready().await;
    let assets = world.assets.clone();
    let options = LoadOptions::on_progress(move |_| {
        assets.load::<Texture>("textures/bunny-2.png").detach();
        assets.add(("late", "textures/bunny.webp"));
        assets.unload("json/test.json").detach();
        assert!(!assets.has("late"));
    });
    let loading = world
        .assets
        .load_with::<Texture>("textures/bunny.png", options);
    world.wait(loading).await.unwrap();
    world.load::<Texture>("textures/bunny-2.png").await;
    assert_eq!(world.textures.len(), 2);
}

#[async_test]
async fn a_callback_can_reset_the_assets() {
    let mut world = World::ready().await;
    let assets = world.assets.clone();
    let options = LoadOptions::on_progress(move |_| {
        assets.reset();
        assets
            .load::<Texture>("assets/textures/bunny-2.png")
            .detach();
    });
    let loading = world
        .assets
        .load_with::<Texture>("textures/bunny.png", options);
    assert!(matches!(
        world.wait(loading).await,
        Err(AssetError::Cancelled)
    ));
    let is_loaded = |world: &World| world.assets.has("assets/textures/bunny-2.png");
    world.until(is_loaded).await;
    assert_eq!(world.textures.len(), 1);
}

//! Loads atlases and skeletons with `Assets`, and lets an application play them.
#![cfg(not(target_arch = "wasm32"))]

mod common;

use std::collections::HashMap;
use std::rc::Rc;

use common::{ATLAS, SKELETON};
use rpixi::app::App;
use rpixi::app::testing::TestRenderer;
use rpixi::assets::{
    Asset, AssetData, AssetError, AssetStores, Assets, AssetsManifest, FromAsset, LoadOptions,
    LoadedAssets, TextureOptions, UnresolvedAsset,
};
use rpixi_core::interface::{
    AlphaMode, ScaleMode, Texture, TextureDescriptor, TextureLibrary, WrapMode,
};
use rpixi_render::registry::ManualClock;
use rpixi_spine::{
    Spine, SpineAtlas, SpineAtlasOptions, SpineData, SpineError, SpineImage, SpineSkeleton,
    add_parsers, auto_update, install,
};

/// 26 x 37 pixels.
const PICTURE: &[u8] = include_bytes!("../../rpixi/tests/fixtures/picture.png");
/// Of another size.
const SWATCH: &[u8] = include_bytes!("../../rpixi/tests/fixtures/swatch.png");

struct World {
    assets: Assets,
    textures: TextureLibrary,
}

impl World {
    /// With an atlas and a skeleton in a directory.
    fn new() -> Self {
        let assets = Assets::new();
        add_parsers(&assets);
        assets.add_file("export/hero.atlas", ATLAS.as_bytes());
        assets.add_file("export/page.png", PICTURE);
        assets.add_file("export/other.png", PICTURE);
        assets.add_file("export/hero.json", SKELETON.as_bytes());
        Self {
            assets,
            textures: TextureLibrary::default(),
        }
    }

    fn load<T: FromAsset>(&mut self, asset: impl Into<UnresolvedAsset>) -> Result<T, AssetError> {
        let loading = self.assets.load(asset);
        self.assets.block_on(&mut self.textures, loading)
    }

    fn width(&self, atlas: &SpineAtlas, page: usize) -> Option<u32> {
        let texture = self.textures.get(atlas.textures()[page])?;
        Some(texture.descriptor().width)
    }
}

#[test]
fn atlases_bring_their_images() {
    let mut world = World::new();
    let atlas: SpineAtlas = world.load("export/hero.atlas?v=2").expect("an atlas");
    let [first, second] = [0, 1].map(|page| {
        let texture = world.textures.get(atlas.textures()[page]);
        texture.expect("a texture").descriptor().clone()
    });
    assert_eq!((first.width, first.height), (26, 37));
    assert_eq!(first.alpha_mode, AlphaMode::PremultiplyOnUpload);
    assert_eq!(first.style.min_filter, ScaleMode::Linear);
    assert_eq!(first.mip_level_count, 1);
    assert_eq!(second.alpha_mode, AlphaMode::Premultiplied);
    assert_eq!(second.style.mag_filter, ScaleMode::Nearest);
    assert_eq!(second.style.wrap[0], WrapMode::Repeat);
    assert_eq!(second.style.wrap[1], WrapMode::ClampToEdge);
    // The query is the same for all files.
    let page = Texture::from(atlas.textures()[0]);
    let origin = world.assets.context().origin(&page).expect("a URL");
    assert!(origin.ends_with("export/page.png?v=2"), "{origin}");
}

#[test]
fn mipmaps_follow_the_atlas() {
    let mut world = World::new();
    let text = ATLAS.replacen("Linear, Linear", "MipMapLinearNearest, Linear", 1);
    world
        .assets
        .add_file("export/hero.atlas", text.into_bytes());
    let atlas: SpineAtlas = world.load("export/hero.atlas").expect("an atlas");
    let texture = world.textures.get(atlas.textures()[0]).expect("a texture");
    let descriptor = texture.descriptor();
    assert!(descriptor.generate_mipmaps);
    assert_eq!(descriptor.mip_level_count, 6);
    assert_eq!(descriptor.style.mipmap_filter, ScaleMode::Nearest);
}

#[test]
fn skeletons_and_atlases_come_together_by_name() {
    let mut world = World::new();
    world.assets.add(("hero", "export/hero.json"));
    world.assets.add(("hero atlas", "export/hero.atlas"));
    let missing = |name: &str, kind| SpineError::NotLoaded {
        kind,
        name: name.to_owned(),
    };
    let data = |world: &World| SpineData::from_assets(&world.assets, "hero", "hero atlas");
    assert_eq!(data(&world).err(), Some(missing("hero", "Spine skeleton")));
    world.load::<()>("hero").expect("a skeleton");
    assert_eq!(
        data(&world).err(),
        Some(missing("hero atlas", "Spine atlas"))
    );
    world.load::<()>("hero atlas").expect("an atlas");
    let data = data(&world).expect("a skeleton with images");
    assert_eq!(data.bones().count(), 3);
    assert_eq!(data.bones().next(), Some("root"));
    // Not one of them in the place of the other.
    let swapped = SpineData::from_assets(&world.assets, "hero atlas", "hero");
    assert_eq!(swapped.err(), Some(missing("hero atlas", "Spine skeleton")));
}

#[test]
fn the_hash_of_a_binary_skeleton_can_look_like_json() {
    let mut world = World::new();
    let skeleton = spine2d::SkeletonData::from_json_str(SKELETON).expect("a skeleton");
    let mut bytes = skeleton.to_skel_bytes().expect("a binary export");
    bytes[..8].copy_from_slice(b"{\0\x01\x02\x03\x04\x05\x06");
    world.assets.add_file("hero.skel", bytes.clone());
    world
        .load::<SpineSkeleton>("hero.skel?v=1")
        .expect("a binary skeleton");

    bytes[..8].copy_from_slice(b" \t{\0\x03\x04\x05\x06");
    world.assets.add_file("hero.bin", bytes);
    let file = UnresolvedAsset::new("hero.bin").with_parser("spineSkeletonLoader");
    world
        .load::<SpineSkeleton>(file)
        .expect("a binary skeleton");
}

#[test]
fn skeletons_have_a_scale() {
    let mut world = World::new();
    world.load::<()>("export/hero.atlas").expect("an atlas");
    for (scale, expected) in [(None, 10.0), (Some(0.5), 5.0)] {
        let name = format!("hero {scale:?}");
        let mut asset = UnresolvedAsset::new("export/hero.json").with_alias(&name);
        if let Some(scale) = scale {
            asset = asset.with_data(AssetData::new().with("scale", scale));
        }
        world.load::<SpineSkeleton>(asset).expect("a skeleton");
        let data = SpineData::from_assets(&world.assets, &name, "export/hero.atlas");
        let spine = Spine::new(&data.expect("a skeleton with images"));
        let arm = spine.bone_transform(1).expect("a bone");
        assert!((arm.tx - expected).abs() < 1e-4, "{arm:?}");
        // The same file stays loaded with its first options.
        let unloading = world.assets.unload(&name);
        let unloaded = world.assets.block_on(&mut world.textures, unloading);
        unloaded.expect("nothing to go wrong");
    }
}

#[test]
fn other_json_files_stay_what_they_are() {
    let mut world = World::new();
    for (name, text) in [
        ("dog.json", r#"{ "bones": 3 }"#),
        (
            "dinosaur.json",
            r#"{ "bones": [1, 2], "skeleton": "complete" }"#,
        ),
    ] {
        world.assets.add_file(name, text.as_bytes());
        let asset = world.load::<Asset>(name).expect("a file");
        assert!(matches!(asset, Asset::Json(_)), "{asset:?}");
    }
}

#[test]
fn other_versions_fail_while_they_load() {
    let mut world = World::new();
    let text = SKELETON.replace("4.3.00", "4.2.11");
    world.assets.add_file("export/old.json", text.into_bytes());
    let error = world.load::<SpineSkeleton>("export/old.json");
    let error = error.expect_err("the wrong version").to_string();
    for part in ["export/old.json", "Spine 4.2.11", "Spine 4.3 is needed"] {
        assert!(error.contains(part), "{error}");
    }
    // From before 4.0: the hash, the version, and something else.
    world
        .assets
        .add_file("old.skel", &b"\x05hash\x073.8.99\x00\x00"[..]);
    let error = world.load::<SpineSkeleton>("old.skel");
    let error = error.expect_err("the wrong version").to_string();
    assert!(error.contains("Spine 3.8.99"), "{error}");
}

#[test]
fn damaged_files_and_missing_images_are_errors() {
    let mut world = World::new();
    world
        .assets
        .add_file("bad.atlas", &b"page.png\n\tsize: none\n"[..]);
    world.assets.add_file("bad.skel", &b"\x00\x01\x02"[..]);
    world.load::<SpineAtlas>("bad.atlas").expect_err("damaged");
    world
        .load::<SpineSkeleton>("bad.skel")
        .expect_err("damaged");
    world
        .assets
        .add_file("elsewhere/hero.atlas", ATLAS.as_bytes());
    // Only one is missing, since pages load at the same time and the first error counts.
    world.assets.add_file("elsewhere/other.png", PICTURE);
    let error = world.load::<SpineAtlas>("elsewhere/hero.atlas");
    let error = error.expect_err("an image is missing").to_string();
    assert!(error.contains("elsewhere/page.png"), "{error}");
}

#[test]
fn files_with_other_extensions_name_their_parser() {
    let mut world = World::new();
    world.assets.add_file("export/hero.txt", ATLAS.as_bytes());
    world
        .assets
        .add_file("export/hero.bin", SKELETON.as_bytes());
    let atlas = UnresolvedAsset::new("export/hero.txt").with_parser("spineTextureAtlasLoader");
    let atlas: SpineAtlas = world.load(atlas).expect("an atlas");
    assert_eq!(atlas.textures().len(), 2);
    let skeleton = UnresolvedAsset::new("export/hero.bin").with_parser("spineSkeletonLoader");
    world.load::<SpineSkeleton>(skeleton).expect("a skeleton");
}

#[test]
fn unloading_an_atlas_frees_its_own_images() {
    let mut world = World::new();
    let descriptor = TextureDescriptor::new(1, 1);
    let own = world.textures.create(descriptor, vec![0; 4]);
    let own = own.expect("a texture");
    let options = SpineAtlasOptions {
        images: HashMap::from([("other.png".to_owned(), SpineImage::Texture(own.into()))]),
        ..SpineAtlasOptions::default()
    };
    let asset = UnresolvedAsset::new("export/hero.atlas").with_alias("hero");
    let atlas: SpineAtlas = world.load(asset.with_data(options)).expect("an atlas");
    let [loaded, given] = [0, 1].map(|page| atlas.textures()[page]);
    assert_eq!(given, own);
    assert!(world.textures.contains(loaded));
    let unloading = world.assets.unload("hero");
    let unloaded = world.assets.block_on(&mut world.textures, unloading);
    unloaded.expect("nothing to go wrong");
    assert!(!world.textures.contains(loaded));
    assert!(world.textures.contains(given));
    assert!(world.assets.get::<SpineAtlas>("hero").is_none());
}

#[test]
fn images_can_come_from_elsewhere() {
    let mut world = World::new();
    world.assets.add_file("images/swatch.png", SWATCH);
    let swatch: Texture = world.load("images/swatch.png").expect("an image");
    let descriptor = |world: &World, id| {
        world
            .textures
            .get(id)
            .expect("a texture")
            .descriptor()
            .clone()
    };
    let swatch = descriptor(&world, swatch.source()).width;
    assert_ne!(swatch, 26);
    let options = SpineAtlasOptions {
        images: HashMap::from([(
            "other.png".to_owned(),
            SpineImage::Url("images/swatch.png?other".to_owned()),
        )]),
        image_options: TextureOptions {
            max_anisotropy: Some(4),
            ..TextureOptions::default().with_scale_mode(ScaleMode::Nearest)
        },
    };
    let asset = UnresolvedAsset::new("export/hero.atlas").with_data(options);
    let atlas: SpineAtlas = world.load(asset).expect("an atlas");
    assert_eq!(
        [0, 1].map(|page| world.width(&atlas, page)),
        [Some(26), Some(swatch)]
    );
    let first = descriptor(&world, atlas.textures()[0]);
    assert_eq!(first.style.max_anisotropy, 4);
    assert_eq!(
        first.style.min_filter,
        ScaleMode::Linear,
        "as the atlas says"
    );
}

#[test]
fn manifests_have_the_same_options() {
    let mut world = World::new();
    world.assets.add_file("images/swatch.png", SWATCH);
    let manifest = r#"{ "bundles": [{ "name": "game", "assets": [
        { "alias": "one", "src": "export/hero.atlas", "data": { "images": "images/swatch.png" } },
        { "alias": "two", "src": "export/hero.atlas?two", "data": {
            "images": { "other.png": "images/swatch.png" }, "imageMetadata": { "maxAnisotropy": 2 }
        } },
        { "alias": "hero", "src": "export/hero.json", "data": { "scale": 2 } }
    ] }] }"#;
    world.assets.add_file("manifest.json", manifest.as_bytes());
    let manifest = world.load::<Asset>("manifest.json").expect("a file");
    let Asset::Json(manifest) = manifest else {
        panic!("a JSON file");
    };
    let manifest = AssetsManifest::from_json((*manifest).clone()).expect("a manifest");
    world.assets.add_manifest(manifest);
    let loading = world.assets.load_bundle("game", LoadOptions::default());
    let loaded: LoadedAssets = world
        .assets
        .block_on(&mut world.textures, loading)
        .expect("a bundle");
    let widths = |name| {
        let atlas: SpineAtlas = loaded.get(name).expect("an atlas");
        [0, 1].map(|page| world.width(&atlas, page).expect("a texture"))
    };
    let (one, two) = (widths("one"), widths("two"));
    assert_eq!((one[1], two[0]), (26, 26));
    assert_eq!(one[0], two[1]);
    assert_ne!(one[0], 26);
    loaded.get::<SpineSkeleton>("hero").expect("a skeleton");
}

#[test]
fn applications_play_skeletons_on_their_own() {
    let clock = ManualClock::default();
    let mut app = App::with_renderer(TestRenderer::new(), Rc::new(clock.clone()));
    let atlas = common::atlas();
    let data = SpineData::from_json(SKELETON, &atlas).expect("a skeleton");
    let node = app.with(|cx| {
        install(cx);
        cx.app.ticker.start();
        let mut spine = Spine::new(&data);
        spine.play(0, "swap", true).expect("an animation");
        let node = cx.scene.create_view(spine);
        auto_update(cx, node);
        node
    });
    let arm = |app: &mut App| {
        let spine = app.context().scene.view::<Spine>(node).expect("a skeleton");
        spine.bone_transform(1).expect("a bone").tx
    };
    let before = arm(&mut app);
    for _ in 0..4 {
        clock.advance(50.0);
        app.frame().expect("a frame");
    }
    // 10 pixels in a second.
    let moved = arm(&mut app) - before;
    assert!((moved - 2.0).abs() < 1e-3, "{moved}");
    // The callback goes with the node.
    let count = app.context().app.ticker.count();
    app.context().scene.destroy(node).expect("a node");
    clock.advance(50.0);
    app.frame().expect("a frame");
    assert_eq!(app.context().app.ticker.count(), count - 1);
}

#[test]
fn automatic_playback_bounds_unread_events() {
    let clock = ManualClock::default();
    let mut app = App::with_renderer(TestRenderer::new(), Rc::new(clock.clone()));
    let data = SpineData::from_json(SKELETON, &common::atlas()).expect("a skeleton");
    let node = app.with(|cx| {
        cx.app.ticker.set_speed(10.0);
        cx.app.ticker.start();
        let mut spine = Spine::new(&data);
        spine.play(0, "swap", true).expect("an animation");
        let node = cx.scene.create_view(spine);
        auto_update(cx, node);
        node
    });
    // One keyed event and one completion per second. Each tick advances half a second.
    for _ in 0..1100 {
        clock.advance(50.0);
        app.frame().expect("a frame");
    }
    let spine = app
        .context()
        .scene
        .view_mut::<Spine>(node)
        .expect("a skeleton");
    assert_eq!(
        spine.dropped_events(),
        1101 - Spine::MAX_PENDING_EVENTS as u64
    );
    assert_eq!(spine.drain_events().count(), Spine::MAX_PENDING_EVENTS);
    spine.update(0.5);
    assert_eq!(spine.drain_events().count(), 1);
    assert_eq!(
        spine.dropped_events(),
        1101 - Spine::MAX_PENDING_EVENTS as u64
    );
}

#[test]
fn installing_makes_files_known() {
    let mut app = App::with_renderer(TestRenderer::new(), Rc::new(ManualClock::default()));
    app.with(install);
    let assets = app.context().app.assets.clone();
    assets.add_file("hero.json", SKELETON.as_bytes());
    let loading = assets.load::<SpineSkeleton>("hero.json");
    let stores = AssetStores::new(&mut app.context().scene.textures);
    assets.block_on(stores, loading).expect("a skeleton");
}

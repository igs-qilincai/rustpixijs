// SVG files as graphics contexts. The first test is ported from PixiJS v8.24.0
// src/assets/loader/__tests__/Loader.test.ts (MIT, see THIRD_PARTY_NOTICES.md).

use std::rc::Rc;

#[cfg(not(target_arch = "wasm32"))]
use pollster::test as async_test;
use rpixi::assets::{
    Asset, AssetError, AssetsOptions, AssetsPreferences, LoadOptions, LoadStrategy, Spritesheet,
    UnresolvedAsset,
};
use rpixi_core::graphics::{GradientTextures, Graphics, GraphicsContext};
use rpixi_core::interface::testing::RecordingRenderer;
use rpixi_core::interface::{FrameInput, NodeKind, RenderOptions, Renderer, Texture};
use rpixi_core::scene::Scene;
use serde_json::{Value, json};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as async_test;

use crate::support::{World, take_warnings};

const AS_SHAPES: AssetsPreferences = AssetsPreferences {
    parse_as_graphics_context: true,
};

/// 20 x 40 pixels as a texture. The shape has 10 x 20, at (2, 3).
const PICTURE: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="40" viewBox="0 0 100 200">
    <defs><linearGradient id="g"><stop stop-color="red"/><stop offset="1" stop-color="blue"/></linearGradient></defs>
    <g transform="scale(9)"><rect x="2" y="3" width="10" height="20" fill="url(#g)"/></g>
</svg>"##;

async fn world() -> World {
    let world = World::ready().await;
    world.site.add("picture.svg", PICTURE.as_bytes());
    world.site.take_fetched();
    take_warnings();
    world
}

fn asset(value: Value) -> UnresolvedAsset {
    UnresolvedAsset::from_json(value).unwrap()
}

fn shapes(alias: &str, src: &str) -> UnresolvedAsset {
    asset(json!({"alias": alias, "src": src, "data": {"parseAsGraphicsContext": true}}))
}

fn area(context: &GraphicsContext) -> [f32; 4] {
    let bounds = context.bounds();
    [bounds.x(), bounds.y(), bounds.width(), bounds.height()]
}

#[async_test]
async fn should_load_an_svg() {
    let mut world = World::ready().await;
    let logo = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 512 512">
        <path d="M0 0H512V512H0z" fill="#e72264"/><circle cx="256" cy="256" r="99" fill="#fff"/>
    </svg>"##;
    world.site.add("svg/logo.svg", logo.as_bytes());
    let data = json!({"parseAsGraphicsContext": true});
    let context: GraphicsContext = world
        .load(asset(json!({"src": "svg/logo.svg", "data": data})))
        .await;
    assert_eq!(context.bounds().width(), 512.0);
    assert_eq!(context.bounds().height(), 512.0);
    assert_eq!(context.instructions().len(), 2);
}

/// Neither what the document says about sizes nor the options of textures matter.
#[async_test]
async fn shapes_keep_the_numbers_of_the_file() {
    let mut world = world().await;
    let data = json!({"parseAsGraphicsContext": true, "width": 7, "height": 7, "resolution": 3});
    let context: GraphicsContext = world
        .load(asset(json!({"src": "picture.svg", "data": data})))
        .await;
    assert_eq!(area(&context), [2.0, 3.0, 10.0, 20.0]);
    assert!(world.textures.is_empty());
    assert!(
        world
            .assets
            .get::<GraphicsContext>("picture.svg")
            .unwrap()
            .same_as(&context)
    );
}

#[async_test]
async fn a_file_is_loaded_in_one_way_only() {
    let mut world = world().await;
    let texture: Texture = world.load("picture.svg").await;
    assert_eq!(world.size(&texture), (20.0, 40.0));
    for name in ["picture.svg", "shapes"] {
        let again: Texture = world.load(shapes(name, "picture.svg")).await;
        assert!(again.same_as(&texture));
    }
    assert!(world.assets.get::<GraphicsContext>("shapes").is_none());
    let result = world.try_load::<GraphicsContext>("shapes").await;
    let error = result.unwrap_err();
    assert_eq!(
        error.to_string(),
        "this is no graphics context but a texture"
    );
    world.unload("shapes").await;

    let context: GraphicsContext = world.load("shapes").await;
    let again: GraphicsContext = world.load("picture.svg").await;
    assert!(again.same_as(&context));
    let error = world.try_load::<Texture>("picture.svg").await.unwrap_err();
    assert_eq!(
        error.to_string(),
        "this is no texture but a graphics context"
    );
    assert_eq!(world.site.take_fetched(), ["picture.svg"; 2]);

    // Another address is another file.
    let texture: Texture = world.load("picture.svg?texture").await;
    assert_eq!(world.size(&texture), (20.0, 40.0));
    world.unload("picture.svg?texture").await;
    assert_eq!(area(&context), [2.0, 3.0, 10.0, 20.0]);
}

#[async_test]
async fn the_first_of_two_calls_decides() {
    let mut world = world().await;
    let first = world
        .assets
        .load::<GraphicsContext>(shapes("shapes", "picture.svg"));
    let second = world.assets.load::<GraphicsContext>("picture.svg");
    let first = world.wait(first).await.unwrap();
    assert!(world.wait(second).await.unwrap().same_as(&first));
    assert_eq!(world.site.take_fetched(), ["picture.svg"]);
    assert_eq!(take_warnings(), [""; 0]);
}

/// The same names stay and go as with PixiJS.
#[async_test]
async fn unloading_empties_the_context() {
    let mut world = world().await;
    let context: GraphicsContext = world.load(shapes("one", "picture.svg")).await;
    let copy = context.deep_clone();
    world
        .load::<GraphicsContext>(shapes("two", "picture.svg"))
        .await;
    world.unload("two").await;
    assert!(context.is_empty());
    assert_eq!(area(&copy), [2.0, 3.0, 10.0, 20.0]);
    for name in ["two", "picture.svg"] {
        assert!(world.assets.get::<Asset>(name).is_none(), "{name}");
    }
    assert!(
        world
            .assets
            .get::<GraphicsContext>("one")
            .unwrap()
            .same_as(&context)
    );

    take_warnings();

    let again: GraphicsContext = world.load("one").await;
    assert!(!again.same_as(&context));
    assert_eq!(area(&again), [2.0, 3.0, 10.0, 20.0]);
    assert_eq!(take_warnings(), ["[Cache] already has key: one"]);

    world.assets.reset();
    world.update();
    assert!(again.is_empty());
}

/// As in the example of PixiJS that shows an SVG file.
#[async_test]
async fn nodes_can_show_a_file() {
    let mut world = world().await;
    let context: GraphicsContext = world.load(shapes("shapes", "picture.svg")).await;
    let mut scene = Scene::new();
    scene.resources.insert(GradientTextures::new());
    let root = scene.create(NodeKind::Container);
    let nodes = [(); 2].map(|()| {
        let node = scene.create_view(Graphics::from_context(context.clone()));
        scene.add_child(root, node).unwrap();
        node
    });
    let bounds = scene.local_bounds(nodes[0]).unwrap();
    let center = [
        (bounds.x() + bounds.width()) / 2.0,
        (bounds.y() + bounds.height()) / 2.0,
    ];
    scene.set_pivot(nodes[0], center).unwrap();
    scene.set_width(nodes[1], 128.0).unwrap();
    assert_eq!(scene.width(nodes[1]).unwrap(), 128.0);

    let mut renderer = RecordingRenderer::new();
    let mut count = |scene: &mut Scene| {
        for _ in 0..2 {
            let input = FrameInput {
                root,
                resolution: 1.0,
                delta_ms: 16.0,
            };
            assert!(scene.update(&input).errors.is_empty());
            let mut frame = scene.render_frame().unwrap();
            renderer
                .render(&mut frame, &RenderOptions::default())
                .unwrap();
        }
        let shown = renderer.recording().elements().count();
        (shown, scene.textures.len())
    };
    assert_eq!(count(&mut scene), (2, 1));
    world.unload("shapes").await;
    assert_eq!(count(&mut scene).0, 0);
    // The texture of the gradient goes with the last one who holds the context.
    drop(context);
    for node in nodes {
        scene.destroy(node).unwrap();
    }
    assert_eq!(count(&mut scene), (0, 0));
}

#[async_test]
async fn damaged_files_are_errors() {
    let mut world = world().await;
    let rectangle = r#"<rect width="5" height="5"/>"#;
    for (content, message) in [
        ("", "there is no <svg> element"),
        ("<html/>", "there is no <svg> element"),
        (r#"<svg><path d="M0 0 L10"/></svg>"#, "malformed path data"),
        ("<svg><path/></svg>", "<path> needs the attribute d"),
        (r#"<svg><path d="M0 0" fill="nothing"/></svg>"#, "nothing"),
    ] {
        world.site.add("damaged.svg", content.as_bytes());
        let damaged = shapes("damaged", "damaged.svg");
        let error = world.try_load::<GraphicsContext>(damaged.clone()).await;
        let error = error.unwrap_err();
        assert!(
            matches!(error.cause(), AssetError::Invalid { .. }),
            "{error}"
        );
        assert!(error.to_string().contains(message), "{error}");
        let skip = LoadOptions::default().with_strategy(LoadStrategy::Skip);
        let loading = world.assets.load_with(damaged, skip);
        let skipped: Option<GraphicsContext> = world.wait(loading).await.unwrap();
        assert!(skipped.is_none());
    }
    // As in PixiJS, these are none.
    for (content, count) in [
        ("<svg/>".to_owned(), 0),
        (format!("\u{feff}<svg>{rectangle}"), 1),
    ] {
        world.site.add("damaged.svg", content.into_bytes());
        let context: GraphicsContext = world.load("damaged").await;
        assert_eq!(context.instructions().len(), count);
        world.unload("damaged").await;
    }
    let missing = world.try_load::<GraphicsContext>(shapes("missing", "missing.svg"));
    let missing = missing.await.unwrap_err();
    assert!(matches!(
        missing.cause(),
        AssetError::Status { status: 404, .. }
    ));
    assert_eq!(take_warnings(), [""; 0]);
}

#[async_test]
async fn preferences_apply_to_files_without_a_choice() {
    let mut world = World::with(AssetsOptions {
        preferences: Some(AS_SHAPES),
        ..Default::default()
    })
    .await;
    let url = "data:image/svg+xml,%3Csvg width='9' height='9'%3E%3Crect width='5' height='5'/%3E%3C/svg%3E";
    let context: GraphicsContext = world.load(url).await;
    assert_eq!(area(&context), [0.0, 0.0, 5.0, 5.0]);

    world.site.add("picture.svg", PICTURE.as_bytes());
    let choose = |name: &str, choice: Value| {
        let src = format!("picture.svg?{name}");
        asset(json!({"alias": name, "src": src, "data": {"parseAsGraphicsContext": choice}}))
    };
    for (index, choice) in [json!(false), json!(0), json!("")].into_iter().enumerate() {
        let name = format!("no{index}");
        world.load::<Texture>(choose(&name, choice)).await;
    }
    world
        .load::<GraphicsContext>(choose("null", json!(null)))
        .await;
    // What counts is the preference at the time of the call.
    let loading = world.assets.load::<GraphicsContext>("picture.svg?early");
    world.assets.set_preferences(AssetsPreferences::default());
    world.wait(loading).await.unwrap();
    world.load::<Texture>(choose("null2", json!(null))).await;
    world.load::<Texture>("picture.svg").await;
    for (index, choice) in [json!(1), json!("x"), json!([])].into_iter().enumerate() {
        let name = format!("yes{index}");
        world.load::<GraphicsContext>(choose(&name, choice)).await;
    }
}

#[async_test]
async fn bundles_can_hold_shapes() {
    let mut world = world().await;
    let shapes =
        json!({"alias": "shapes", "src": "picture.svg", "data": {"parseAsGraphicsContext": true}});
    let texture = json!({"alias": "texture", "src": "picture.svg?texture"});
    let assets = [shapes, texture].map(asset);
    world.assets.add_bundle("pictures", assets);
    let loading = world.assets.load_bundle("pictures", LoadOptions::default());
    let bundle = world.wait(loading).await.unwrap();
    let context: GraphicsContext = bundle.get("shapes").unwrap();
    let texture: Texture = bundle.get("texture").unwrap();
    assert_eq!(area(&context), [2.0, 3.0, 10.0, 20.0]);
    assert!(world.is_alive(&texture));
    let unloading = world.assets.unload_bundle("pictures");
    world.wait(unloading).await.unwrap();
    assert!(context.is_empty());
    assert!(world.textures.is_empty());
    assert!(world.assets.get::<Asset>("shapes").is_none());
}

/// The preference is meant for all files, so the image of a spritesheet needs a choice of its own.
#[async_test]
async fn spritesheets_need_textures() {
    let mut world = world().await;
    let sheet = br#"{"frames": {"a": {"frame": {"x": 0, "y": 0, "w": 5, "h": 5}}}, "meta": {"image": "picture.svg"}}"#;
    world.site.add("sheet.json", sheet);
    world.assets.set_preferences(AS_SHAPES);
    let result = world.try_load::<Rc<Spritesheet>>("sheet.json").await;
    let error = result.err().unwrap();
    assert!(
        matches!(error.cause(), AssetError::WrongType { .. }),
        "{error}"
    );
    world.unload("picture.svg").await;

    let options = json!({"textureOptions": {"parseAsGraphicsContext": false}});
    let sheet = asset(json!({"alias": "sheet", "src": "sheet.json?2", "data": options}));
    let sheet: Rc<Spritesheet> = world.load(sheet).await;
    assert_eq!(world.size(sheet.texture("a").unwrap()), (5.0, 5.0));
}

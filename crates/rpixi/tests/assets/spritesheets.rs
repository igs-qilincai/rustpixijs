// Ported from PixiJS v8.24.0 src/spritesheet/__tests__/Spritesheet.test.ts and spritesheetAsset.test.ts
// (MIT, see THIRD_PARTY_NOTICES.md).

use std::cell::RefCell;
use std::rc::Rc;

#[cfg(not(target_arch = "wasm32"))]
use pollster::test as async_test;
use rpixi::assets::{
    Asset, AssetData, AssetError, AssetsOptions, Frame, LoadOptions, LoadStrategy, Spritesheet,
    SpritesheetData, UnresolvedAsset,
};
use rpixi_core::interface::{ScaleMode, Texture, TextureDescriptor, TextureLibrary};
use rpixi_core::math::{GroupD8, Point};
use rpixi_core::shapes::Rectangle;
use serde_json::{Value, json};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as async_test;

use crate::files::png;
use crate::support::{BASE, SHEET, World, take_warnings};

/// A sheet of 64 x 64 pixels.
fn sheet(json: &Value) -> (Spritesheet, TextureLibrary) {
    let mut textures = TextureLibrary::default();
    let source = textures
        .create(TextureDescriptor::new(64, 64), vec![0; 64 * 64 * 4])
        .unwrap();
    let texture = Texture::from(source);
    let data = SpritesheetData::from_json(json).unwrap();
    let sheet = Spritesheet::new(&texture, data.clone(), &mut textures).unwrap();
    assert!(sheet.source().same_as(&texture));
    assert_eq!(*sheet.data(), data);
    (sheet, textures)
}

fn size(textures: &TextureLibrary, texture: &Texture) -> (f32, f32) {
    let orig = textures.layout(texture).unwrap().orig;
    (orig.width, orig.height)
}

#[async_test]
async fn should_create_an_instance() {
    let (sheet, _) = sheet(&json!({"frames": {}, "meta": {}}));
    assert_eq!(sheet.resolution(), 1.0);
    assert!(sheet.textures().is_empty());
}

#[async_test]
async fn should_create_instance_with_scale_resolution() {
    for (scale, resolution) in [
        (json!("1"), 1.0),
        (json!(1), 1.0),
        (json!("0.5"), 0.5),
        (json!(2), 2.0),
        (json!("2x"), 2.0),
        (json!("chicken"), 1.0),
        (Value::Null, 1.0),
    ] {
        let (sheet, textures) = sheet(&json!({
            "frames": {"star.png": {
                "frame": {"x": 2.7, "y": 4, "w": 10.9, "h": 12},
                "anchor": {"x": 0.5, "y": 0.25},
                "borders": {"left": 1, "top": 2, "right": 3, "bottom": 4},
            }, "plain.png": {"frame": {"x": 0, "y": 0, "w": 1, "h": 1}}},
            "animations": {"star": ["star.png", "star.png"]},
            "meta": {"scale": scale, "image": "building1@2x.png"},
        }));
        let image = sheet.data().meta.image.as_deref();
        assert_eq!(image, Some("building1@2x.png"));
        assert_eq!(sheet.resolution(), resolution);
        let source = textures.get(sheet.source().source()).unwrap();
        assert_eq!(source.descriptor().resolution, resolution);
        let star = sheet.texture("star.png").unwrap();
        assert_eq!(
            size(&textures, star),
            (10.0 / resolution, 12.0 / resolution)
        );
        let frame = textures.layout(star).unwrap().frame;
        assert_eq!((frame.x, frame.y), (2.0 / resolution, 4.0 / resolution));
        assert_eq!(sheet.textures().len(), 2);
        let plain = sheet.texture("plain.png").unwrap();
        assert_eq!(plain.default_anchor(), None);
        let animation = sheet.animation("star").unwrap();
        assert_eq!(animation.len(), 2);
        assert_eq!(animation[0].default_anchor(), Some(Point::new(0.5, 0.25)));
        let borders = animation[0].default_borders().unwrap();
        assert_eq!(
            [borders.left, borders.top, borders.right, borders.bottom],
            [1.0, 2.0, 3.0, 4.0]
        );
    }
}

fn frame(json: Value) -> (Texture, TextureLibrary) {
    let (sheet, textures) = sheet(&json!({"frames": {"frame": json}, "meta": {"scale": 1}}));
    (sheet.texture("frame").unwrap().clone(), textures)
}

#[async_test]
async fn should_parse_frames() {
    for (json, expected) in [
        // Full data, untrimmed
        (
            json!({
                "frame": {"x": 0, "y": 0, "w": 14, "h": 16}, "rotated": false, "trimmed": false,
                "spriteSourceSize": {"x": 0, "y": 0, "w": 14, "h": 16}, "sourceSize": {"w": 14, "h": 16},
            }),
            (14.0, 16.0),
        ),
        // Trimmed
        (
            json!({
                "frame": {"x": 0, "y": 28, "w": 14, "h": 14}, "rotated": false, "trimmed": true,
                "spriteSourceSize": {"x": 0, "y": 0, "w": 40, "h": 20}, "sourceSize": {"w": 40, "h": 20},
            }),
            (40.0, 20.0),
        ),
        // Minimal data
        (
            json!({"frame": {"x": 0, "y": 0, "w": 14, "h": 14}}),
            (14.0, 14.0),
        ),
        // Without the source size
        (
            json!({
                "frame": {"x": 0, "y": 14, "w": 14, "h": 14}, "rotated": false, "trimmed": false,
                "spriteSourceSize": {"x": 0, "y": 0, "w": 20, "h": 30},
            }),
            (14.0, 14.0),
        ),
        // Without saying whether it is trimmed, as Shoebox does
        (
            json!({
                "frame": {"x": 0, "y": 0, "w": 14, "h": 16},
                "spriteSourceSize": {"x": 0, "y": 0, "w": 120, "h": 100},
                "sourceSize": {"w": 120, "h": 100},
            }),
            (120.0, 100.0),
        ),
    ] {
        let (texture, textures) = frame(json);
        assert_eq!(size(&textures, &texture), expected);
    }
}

#[async_test]
async fn rotated_and_trimmed_frames_have_the_right_places() {
    let (texture, textures) = frame(json!({
        "frame": {"x": 3, "y": 5, "w": 10, "h": 20}, "rotated": true, "trimmed": true,
        "spriteSourceSize": {"x": 2, "y": 4, "w": 10, "h": 20}, "sourceSize": {"w": 16, "h": 32},
    }));
    let layout = textures.layout(&texture).unwrap();
    assert_eq!(layout.frame, Rectangle::new(3.0, 5.0, 20.0, 10.0));
    assert_eq!(layout.orig, Rectangle::new(0.0, 0.0, 16.0, 32.0));
    assert_eq!(
        texture.frame().trim,
        Some(Rectangle::new(2.0, 4.0, 10.0, 20.0))
    );
    assert_eq!(texture.frame().rotate, GroupD8::S);
}

#[async_test]
async fn frames_can_be_a_list_and_animations_can_miss_some() {
    let (sheet, _) = sheet(&json!({
        "frames": [{"frame": {"x": 0, "y": 0, "w": 1, "h": 1}}, {}],
        "animations": {"all": ["0", "1", "2"]},
    }));
    assert_eq!(sheet.textures().keys().collect::<Vec<_>>(), ["0"]);
    assert_eq!(sheet.animation("all").unwrap().len(), 1);
}

#[async_test]
async fn the_order_of_the_file_is_kept() {
    let names: Vec<_> = (0..40).rev().map(|index| format!("{index}.png")).collect();
    let frames: serde_json::Map<_, _> = names
        .iter()
        .map(|name| {
            (
                name.clone(),
                json!({"frame": {"x": 0, "y": 0, "w": 1, "h": 1}}),
            )
        })
        .collect();
    let text = json!({"frames": frames}).to_string();
    let (sheet, _) = sheet(&serde_json::from_str(&text).unwrap());
    assert!(sheet.textures().keys().eq(&names));
}

#[async_test]
async fn a_sheet_can_be_made_in_code() {
    let mut data = SpritesheetData::default();
    data.frames.insert(
        "a".to_owned(),
        Frame {
            frame: Some(rpixi::assets::FrameRect {
                x: 0.0,
                y: 0.0,
                w: 8.0,
                h: 8.0,
            }),
            ..Default::default()
        },
    );
    let json = serde_json::to_value(&data).unwrap();
    assert_eq!(SpritesheetData::from_json(&json).unwrap(), data);
    assert_eq!(sheet(&json).0.textures().len(), 1);
}

const URL: &str = "spritesheet/spritesheet.json";

#[async_test]
async fn should_load_a_spritesheet() {
    let mut world = World::ready().await;
    let sheet: Rc<Spritesheet> = world.load(URL).await;
    for name in ["left.png", "right.png"] {
        assert_eq!(world.size(sheet.texture(name).unwrap()), (4.0, 8.0));
        assert!(world.assets.get::<Texture>(name).is_some());
    }
    assert_eq!(sheet.animation("blink").unwrap().len(), 3);
    assert_eq!(world.textures.len(), 1);
    assert!(take_warnings().is_empty());
}

#[async_test]
async fn should_load_a_spritesheet_with_cache_prefix() {
    let mut world = World::ready().await;
    let data = AssetData::new().with("cachePrefix", "sheet/");
    let sheet: Rc<Spritesheet> = world.load(UnresolvedAsset::new(URL).with_data(data)).await;
    assert!(!world.assets.has("left.png"));
    let left: Texture = world.assets.get("sheet/left.png").unwrap();
    assert!(left.same_as(sheet.texture("left.png").unwrap()));
}

#[async_test]
async fn should_do_nothing_if_the_resource_is_no_spritesheet() {
    let mut world = World::ready().await;
    let json: Rc<Value> = world.load("json/test.json").await;
    let expected = json!({"testNumber": 23, "testString": "Test String 23"});
    assert_eq!(*json, expected);
    for url in ["json/test.json", "text/note.txt"] {
        let result = world.try_load::<Rc<Spritesheet>>(url).await;
        assert!(matches!(result, Err(AssetError::WrongType { .. })), "{url}");
    }
}

#[async_test]
async fn should_find_the_format_of_the_image_in_the_name() {
    let world = World::new();
    for (url, format, resolution) in [
        ("my-sprite-sheet.json", "json", None),
        ("my-sprite-sheet@0.5x.webp.json", "webp", Some(0.5)),
        ("my-sprite-sheet@2x.png.json", "png", Some(2.0)),
        ("my-sprite-sheet@2x.json", "json", Some(2.0)),
    ] {
        world.assets.add(url);
        let resolved = world.assets.resolve(url);
        assert_eq!(resolved.src, url);
        assert_eq!(resolved.format.as_deref(), Some(format), "{url}");
        assert_eq!(resolved.resolution, resolution, "{url}");
    }
}

const PART_SIZES: [(u32, u32); 3] = [(1, 1), (64, 64), (190, 229)];

/// Three files that all name the two others.
fn add_parts(world: &World) {
    let image = png(200, 8, 0, &[], &vec![vec![0; 200]; 240]);
    for (index, (width, height)) in PART_SIZES.into_iter().enumerate() {
        let others: Vec<_> = (0..3)
            .filter(|other| *other != index)
            .map(|other| format!("part-{other}.json"))
            .collect();
        let frame = json!({"frame": {"x": index, "y": 0, "w": width, "h": height}});
        let sheet = json!({
            "frames": {format!("star{index}.png"): frame},
            "meta": {"image": format!("part-{index}.png"), "related_multi_packs": others},
        });
        world.site.add(
            &format!("sheets/part-{index}.json"),
            sheet.to_string().into_bytes(),
        );
        world
            .site
            .add(&format!("sheets/part-{index}.png"), image.clone());
    }
}

#[async_test]
async fn should_load_a_multi_packed_spritesheet() {
    let mut world = World::ready().await;
    add_parts(&world);
    let options = json!({"src": "sheets/part-0.json?v=1", "data": {"textureOptions": {"scaleMode": "nearest"}}});
    let sheet: Rc<Spritesheet> = world
        .load(UnresolvedAsset::from_json(options).unwrap())
        .await;
    let linked = sheet.linked_sheets();
    assert_eq!(linked.len(), 2);
    assert_eq!(linked[0].linked_sheets().len(), 2);
    for (index, (width, height)) in PART_SIZES.into_iter().enumerate() {
        let name = format!("star{index}.png");
        let star: Texture = world.assets.get(&name).unwrap();
        // The query is copied to all of them.
        assert_eq!(
            world.origin(&star),
            format!("{BASE}sheets/part-{index}.png?v=1")
        );
        assert_eq!(world.describe(&star).style.mag_filter, ScaleMode::Nearest);
        assert_eq!(world.size(&star), (width as f32, height as f32));
    }
    assert!(
        world
            .assets
            .has("https://example.com/assets/sheets/part-1.json")
    );
    assert_eq!(world.site.take_fetched().len(), 6);

    // The parts have to be unloaded one by one, as in PixiJS.
    drop((sheet, linked));
    for index in 0..3 {
        world.assets.add((
            format!("part{index}").as_str(),
            format!("sheets/part-{index}.json?v=1"),
        ));
        let _: Asset = world.load(format!("part{index}")).await;
        world.unload(&format!("part{index}")).await;
    }
    assert!(world.textures.is_empty());
}

#[async_test]
async fn parts_that_are_loaded_at_the_same_time_do_not_wait_for_each_other() {
    let mut world = World::ready().await;
    add_parts(&world);
    let loading: Vec<_> = (0..3)
        .map(|index| format!("sheets/part-{index}.json"))
        .map(|url| world.assets.load::<Rc<Spritesheet>>(url))
        .collect();
    for loading in loading {
        world.wait(loading).await.unwrap();
    }
    assert_eq!(world.textures.len(), 3);
}

/// What two parts find out about each other is no failure of a file.
#[async_test]
async fn parts_are_complete_whatever_happens_to_files_that_fail() {
    let urls = [0, 1, 2].map(|index| format!("sheets/part-{index}.json"));
    for strategy in [LoadStrategy::Throw, LoadStrategy::Skip, LoadStrategy::Retry] {
        for is_bundle in [false, true] {
            let errors = Rc::new(RefCell::new(Vec::new()));
            let seen = errors.clone();
            let mut world = World::with(AssetsOptions {
                load_options: LoadOptions::default()
                    .with_strategy(strategy)
                    .with_error(move |error, _| seen.borrow_mut().push(error.to_string())),
                ..Default::default()
            })
            .await;
            add_parts(&world);
            let options = LoadOptions::default();
            let loaded = if is_bundle {
                world.assets.add_bundle("parts", &urls);
                let loading = world.assets.load_bundle("parts", options);
                world.wait(loading).await.unwrap()
            } else {
                let loading = world.assets.load_all(&urls, options);
                world.wait(loading).await.unwrap()
            };
            for (index, url) in urls.iter().enumerate() {
                assert!(loaded.get::<Rc<Spritesheet>>(url).is_ok(), "{strategy:?}");
                assert!(world.assets.has(&format!("star{index}.png")));
            }
            assert_eq!(world.textures.len(), 3);
            assert_eq!(*errors.borrow(), [""; 0]);
            assert!(world.site.take_naps().is_empty());
        }
    }
}

/// With PixiJS, the sheet keeps the image that is gone.
#[async_test]
async fn an_image_can_be_unloaded_while_its_sheet_is_loading() {
    let mut world = World::ready().await;
    add_parts(&world);
    let url = "sheets/part-0.json";
    world.site.hold("sheets/part-2.json");
    let loading = world.assets.load::<Rc<Spritesheet>>(url);
    world.until(|world| world.textures.len() == 2).await;
    let unloading = world.assets.unload("sheets/part-0.png");
    world.wait(unloading).await.unwrap();
    assert_eq!(world.textures.len(), 1);
    world.site.resume();
    world.wait(loading).await.unwrap();
    world.update();
    assert!(!world.assets.has("star0.png") && !world.assets.has(url));

    let sheet: Rc<Spritesheet> = world.load(url).await;
    assert!(world.is_alive(sheet.source()));
    let star: Texture = world.assets.get("star0.png").unwrap();
    assert!(world.is_alive(&star));
}

#[async_test]
async fn should_ignore_related_packs_that_are_missing_or_of_the_wrong_type() {
    let mut world = World::ready().await;
    for (index, related) in [
        Value::Null,
        json!("a.json"),
        json!([1, {}]),
        json!({"a": 1}),
    ]
    .into_iter()
    .enumerate()
    {
        let mut sheet: Value = serde_json::from_str(SHEET).unwrap();
        sheet["meta"]["related_multi_packs"] = related;
        let url = format!("spritesheet/{index}.json");
        world.site.add(&url, sheet.to_string().into_bytes());
        let sheet: Rc<Spritesheet> = world.load(url).await;
        assert!(sheet.linked_sheets().is_empty());
        take_warnings();
    }
}

#[async_test]
async fn should_unload_and_reload_spritesheet() {
    let mut world = World::ready().await;
    let sheet: Rc<Spritesheet> = world.load(URL).await;
    world.unload(URL).await;
    assert!(!world.is_alive(sheet.source()));
    assert!(world.textures.is_empty());
    let again: Rc<Spritesheet> = world.load(URL).await;
    assert!(world.is_alive(again.source()));
    assert_ne!(again.source().source(), sheet.source().source());
}

#[async_test]
async fn should_use_a_texture_that_is_there_already() {
    let mut world = World::ready().await;
    let bunny: Texture = world.load("textures/bunny.png").await;
    let data = AssetData::new().with_object("texture", bunny.clone());
    let sheet: Rc<Spritesheet> = world.load(UnresolvedAsset::new(URL).with_data(data)).await;
    assert!(sheet.source().same_as(&bunny));
    assert_eq!(world.site.take_fetched(), ["textures/bunny.png", URL]);
}

#[async_test]
async fn should_use_the_image_filename_of_the_data() {
    let mut world = World::ready().await;
    world
        .site
        .add("spritesheet/other.png", crate::support::PICTURE);
    let data = AssetData::new().with("imageFilename", "other.png");
    let sheet: Rc<Spritesheet> = world.load(UnresolvedAsset::new(URL).with_data(data)).await;
    let bunny: Texture = world.load("spritesheet/other.png").await;
    assert!(sheet.source().same_as(&bunny));
}

#[async_test]
async fn damaged_sheets_are_errors() {
    let mut world = World::ready().await;
    for (index, json) in [
        r#"{"frames": 7}"#,
        r#"{"frames": {}}"#,
        r#"{"frames": {}, "meta": {}}"#,
        r#"{"frames": {}, "meta": {"image": "missing.png"}}"#,
        r#"{"frames": {}, "meta": {"image": "spritesheet.json"}}"#,
        r#"{"frames": {"a": 1}, "meta": {"image": "spritesheet.png"}}"#,
        r#"{"frames": {"a": {"frame": {"x": "1"}}}, "meta": {"image": "spritesheet.png"}}"#,
        r#"{"frames": {}, "meta": {"image": "spritesheet.png", "scale": -1}}"#,
        r#"{"frames": {}, "meta": {"image": "spritesheet.png"}"#,
    ]
    .into_iter()
    .enumerate()
    {
        let url = format!("spritesheet/damaged-{index}.json");
        world.site.add(&url, json.as_bytes().to_vec());
        let result = world.try_load::<Rc<Spritesheet>>(url).await;
        assert!(result.is_err(), "{json}");
    }
    // Something refers to itself.
    let own = r#"{"frames": {}, "meta": {"image": "own.json"}}"#;
    world.site.add("spritesheet/own.json", own.as_bytes());
    let error = world.try_load::<Asset>("spritesheet/own.json").await;
    assert!(matches!(error.unwrap_err().cause(), AssetError::Cycle(_)));
}

#[async_test]
async fn frames_outside_of_the_image_are_harmless() {
    let huge = json!({"x": -1e30, "y": 1e30, "w": 1e38, "h": -5});
    let (texture, textures) = frame(json!({"frame": huge, "rotated": true}));
    assert!(textures.layout(&texture).is_some());
}

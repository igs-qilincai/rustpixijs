// The first two are ported from PixiJS v8.24.0 src/assets/__tests__/loadSVG.test.ts, others from Loader.test.ts and
// spritesheetAsset.test.ts (MIT, see THIRD_PARTY_NOTICES.md). Only sizes count, since there is no renderer
// for SVG yet.

use std::cell::RefCell;
use std::rc::Rc;

#[cfg(not(target_arch = "wasm32"))]
use pollster::test as async_test;
use rpixi::assets::{
    Asset, AssetData, AssetError, AssetsOptions, AssetsPreferences, Custom, ImageData, LocalFuture,
    Spritesheet, SvgBackend, SvgPicture, UnresolvedAsset,
};
use rpixi_core::interface::Texture;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as async_test;

use crate::support::World;

/// Draws nothing, but remembers what it was asked for.
#[derive(Clone, Default)]
struct Backend(Rc<RefCell<Vec<SvgPicture>>>);

struct Shapes(String);

impl SvgBackend for Backend {
    fn draw(&self, picture: SvgPicture) -> LocalFuture<Result<ImageData, AssetError>> {
        let (width, height) = (picture.width, picture.height);
        self.0.borrow_mut().push(picture);
        Box::pin(std::future::ready(Ok(ImageData {
            width,
            height,
            pixels: vec![0; width as usize * height as usize * 4],
        })))
    }

    fn parse(&self, source: &str) -> Result<Asset, AssetError> {
        Ok(Asset::custom(Shapes(source.to_owned())))
    }
}

async fn world() -> (World, Backend) {
    let world = World::ready().await;
    let backend = Backend::default();
    world.assets.set_svg_backend(backend.clone());
    (world, backend)
}

fn svg(attributes: &str) -> String {
    format!(r#"<svg xmlns="http://www.w3.org/2000/svg" {attributes}><circle r="25"/></svg>"#)
}

#[async_test]
async fn should_load_svg_with_decimal_resolution_without_trimming() {
    let (mut world, backend) = world().await;
    for resolution in [1.0, 1.0125, 1.03, 1.04, 1.5, 2.3] {
        let source = svg(r#"width="100" height="100""#);
        let url = format!("data:image/svg+xml;utf8,{source}<!-- {resolution} -->");
        let data = AssetData::new().with("resolution", resolution);
        let texture: Texture = world.load(UnresolvedAsset::new(url).with_data(data)).await;
        let descriptor = world.describe(&texture);
        assert_eq!(descriptor.resolution, resolution as f32);
        assert_eq!(descriptor.width, (100.0 * resolution as f32).ceil() as u32);
        assert_eq!(descriptor.height, descriptor.width);
        let picture = backend.0.take().remove(0);
        assert_eq!(picture.drawn_width, 100.0 * resolution as f32);
    }
}

#[async_test]
async fn the_size_comes_from_the_data_or_the_file() {
    let (mut world, backend) = world().await;
    let size =
        |width: u32, height: u32| AssetData::new().with("width", width).with("height", height);
    world
        .site
        .add("tiger.svg", svg(r#"viewBox="0 0 900 900""#).into_bytes());
    world
        .site
        .add("tiger@2x.svg", svg(r#"viewBox="0 0 900 900""#).into_bytes());
    for (url, data, expected) in [
        ("tiger.svg", AssetData::new(), (150, 150)),
        ("tiger@2x.svg", AssetData::new(), (300, 300)),
        ("tiger.svg?large", size(700, 500), (700, 500)),
        ("tiger@2x.svg?large", size(700, 500), (1400, 1000)),
    ] {
        world
            .load::<Texture>(UnresolvedAsset::new(url).with_data(data))
            .await;
        let picture = backend.0.take().remove(0);
        assert_eq!((picture.width, picture.height), expected, "{url}");
    }
}

#[async_test]
async fn sizes_that_make_no_sense_are_errors() {
    let (mut world, backend) = world().await;
    for attributes in [
        r#"width="0" height="10""#,
        r#"width="1e30" height="10""#,
        r#"width="16385" height="1""#,
        r#"width="16000" height="16000""#,
    ] {
        let url = format!("data:image/svg+xml,{}", svg(attributes));
        assert!(
            world.try_load::<Texture>(url).await.is_err(),
            "{attributes}"
        );
    }
    assert!(backend.0.borrow().is_empty());
}

#[async_test]
async fn svg_can_be_read_as_shapes() {
    let (mut world, backend) = world().await;
    world.site.add("logo.svg", svg("").into_bytes());
    let data = AssetData::new().with("parseAsGraphicsContext", true);
    let shapes: Custom<Shapes> = world
        .load(UnresolvedAsset::new("logo.svg").with_data(data))
        .await;
    assert_eq!(shapes.0.0, svg(""));

    world.assets.set_preferences(AssetsPreferences {
        parse_as_graphics_context: true,
    });
    world.load::<Custom<Shapes>>("logo.svg?again").await;
    assert!(backend.0.borrow().is_empty());
}

#[async_test]
async fn preferences_can_be_set_at_the_start() {
    let mut world = World::with(AssetsOptions {
        preferences: Some(AssetsPreferences {
            parse_as_graphics_context: true,
        }),
        ..Default::default()
    })
    .await;
    world.assets.set_svg_backend(Backend::default());
    world
        .load::<Custom<Shapes>>("data:image/svg+xml,%3Csvg/%3E")
        .await;
}

#[async_test]
async fn should_load_a_spritesheet_with_an_svg() {
    let (mut world, _) = world().await;
    let source = svg(r#"width="800" height="600""#);
    world.site.add("sheet.svg", source.into_bytes());
    let sheet = br#"{"frames": {
            "pic1": {"frame": {"x": 0, "y": 0, "w": 150, "h": 150}},
            "pic2": {"frame": {"x": 150, "y": 0, "w": 200, "h": 200}},
            "pic3": {"frame": {"x": 350, "y": 0, "w": 210, "h": 210}}
        }, "meta": {"image": "sheet.svg"}}"#;
    world.site.add("sheet.json", sheet);
    let sheet: Rc<Spritesheet> = world.load("sheet.json").await;
    for (name, side) in [("pic1", 150.0), ("pic2", 200.0), ("pic3", 210.0)] {
        assert_eq!(world.size(sheet.texture(name).unwrap()), (side, side));
    }
    world.unload("sheet.json").await;
    assert!(world.textures.is_empty());
}

#[async_test]
async fn svg_needs_a_backend() {
    let mut world = World::ready().await;
    let result = world
        .try_load::<Texture>("data:image/svg+xml,%3Csvg/%3E")
        .await;
    assert!(matches!(
        result.unwrap_err().cause(),
        AssetError::Unsupported(_)
    ));
}

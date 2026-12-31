// The first two are ported from PixiJS v8.24.0 src/assets/__tests__/loadSVG.test.ts, others from Loader.test.ts and
// spritesheetAsset.test.ts (MIT, see THIRD_PARTY_NOTICES.md).

use std::rc::Rc;

#[cfg(not(target_arch = "wasm32"))]
use pollster::test as async_test;
use rpixi::assets::{
    Asset, AssetData, AssetError, AssetLimits, Assets, AssetsOptions, AssetsPreferences, Custom,
    ImageData, Spritesheet, SvgBackend, SvgOptions, UnresolvedAsset,
};
use rpixi_core::interface::{Texture, TextureRegion};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as async_test;

use crate::facade::base64;
use crate::support::World;

/// 200 x 100 pixels.
const PICTURE: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 50" width="200">
    <linearGradient id="g"><stop stop-color="#f00"/><stop offset="1" stop-color="#00f"/></linearGradient>
    <clipPath id="c"><circle cx="65" cy="15" r="8"/></clipPath>
    <mask id="m"><rect x="80" y="5" width="15" height="10" fill="#fff"/></mask>
    <pattern id="p" width="4" height="4" patternUnits="userSpaceOnUse"><path d="M0 0H2V4H0z" fill="#090"/></pattern>
    <filter id="f"><feColorMatrix values="0 0 1 0 0  0 1 0 0 0  1 0 0 0 0  0 0 0 1 0"/></filter>
    <g transform="translate(5 5)">
        <rect width="20" height="20" fill="#c60"/>
        <g transform="rotate(90 10 10) scale(.5)"><rect width="20" height="10" fill="#06c"/></g>
    </g>
    <rect x="30" y="5" width="20" height="20" fill="url(#g)"/>
    <rect x="55" y="5" width="20" height="20" fill="#393" clip-path="url(#c)"/>
    <rect x="80" y="5" width="15" height="20" fill="#909" mask="url(#m)"/>
    <g opacity=".5"><path d="M5 30h15v15h-15z" fill="red"/><path d="M10 30h15v15h-15z" fill="blue"/></g>
    <path d="M32 37H48" stroke="#063" stroke-width="6" stroke-linecap="round"/>
    <rect x="56" y="30" width="16" height="16" fill="url(#p)"/>
    <rect x="80" y="30" width="15" height="15" fill="#0cf" filter="url(#f)"/>
</svg>"##;

fn svg(attributes: &str) -> String {
    with_content(attributes, r#"<circle r="25"/>"#)
}

fn with_content(attributes: &str, content: &str) -> String {
    format!(r#"<svg xmlns="http://www.w3.org/2000/svg" {attributes}>{content}</svg>"#)
}

fn at_resolution(resolution: f64) -> SvgOptions {
    SvgOptions {
        width: None,
        height: None,
        resolution,
        limits: AssetLimits::default(),
    }
}

async fn draw(source: &str, options: SvgOptions) -> Result<ImageData, AssetError> {
    let assets = Assets::new();
    let image = assets.context().draw_svg(source.to_owned(), options);
    image.await
}

fn pixel(image: &ImageData, (x, y): (u32, u32)) -> [u8; 4] {
    let at = ((y * image.width + x) * 4) as usize;
    image.pixels[at..at + 4].try_into().unwrap()
}

#[async_test]
async fn should_load_svg_with_decimal_resolution_without_trimming() {
    let mut world = World::ready().await;
    let source = with_content(
        r#"width="100" height="100""#,
        r#"<path d="M0 0H100V100H0z"/>"#,
    );
    // The last one is a little more than 110 pixels.
    for resolution in [1.0_f64, 1.0125, 1.03, 1.04, 1.5, 2.3, 1.1] {
        let side = (100.0 * resolution).ceil() as u32;
        let url = format!("data:image/svg+xml;utf8,{source}<!-- {resolution} -->");
        let data = AssetData::new().with("resolution", resolution);
        let texture: Texture = world.load(UnresolvedAsset::new(url).with_data(data)).await;
        let descriptor = world.describe(&texture);
        assert_eq!(descriptor.resolution, resolution as f32);
        assert_eq!((descriptor.width, descriptor.height), (side, side));

        let image = draw(&source, at_resolution(resolution)).await.unwrap();
        assert_eq!((image.width, image.height), (side, side));
        assert_eq!(pixel(&image, (side - 2, side - 2)), [0, 0, 0, 255]);
        let covered = 100.0 * resolution + 1.0 - f64::from(side);
        let [.., alpha] = pixel(&image, (side - 1, 50));
        assert!(
            (f64::from(alpha) - covered * 255.0).abs() <= 32.0,
            "{alpha} at {resolution}"
        );
    }
}

#[async_test]
async fn should_load_svg_assets_from_data_urls() {
    let mut world = World::ready().await;
    let source = with_content(
        r#"width="100" height="100" viewBox="0 0 100 100""#,
        r#"<circle cx="50" cy="50" r="25" fill="red"/>"#,
    );
    let encoded = [('<', "%3C"), ('>', "%3E"), ('"', "%22"), (' ', "%20")]
        .into_iter()
        .fold(source.clone(), |text, (from, to)| text.replace(from, to));
    for url in [
        format!("data:image/svg+xml,%0A%20%20{encoded}%0A"),
        format!("data:image/svg+xml;base64,{}", base64(source.as_bytes())),
    ] {
        let texture: Texture = world.load(url).await;
        assert_eq!(world.size(&texture), (100.0, 100.0));
        let point = |x| TextureRegion {
            x,
            y: 50,
            width: 1,
            height: 1,
            ..TextureRegion::default()
        };
        let content = world.textures.get(texture.source()).unwrap();
        for (x, expected) in [(20, [0; 4]), (50, [255, 0, 0, 255])] {
            assert_eq!(content.rows(&point(x)).collect::<Vec<_>>(), [expected]);
        }
    }
}

/// The colors were measured in Chrome 159.
#[async_test]
async fn documents_look_as_in_chrome() {
    let image = draw(PICTURE, at_resolution(1.0)).await.unwrap();
    assert_eq!((image.width, image.height), (200, 100));
    for (point, expected) in [
        // Moved by a group
        ((9, 10), [0, 0, 0, 0]),
        ((10, 10), [204, 102, 0, 255]),
        ((20, 40), [204, 102, 0, 255]),
        ((40, 20), [0, 102, 204, 255]),
        ((49, 49), [204, 102, 0, 255]),
        ((50, 49), [0, 0, 0, 0]),
        // Gradient
        ((60, 30), [251, 0, 3, 255]),
        ((80, 30), [124, 0, 130, 255]),
        ((99, 30), [3, 0, 252, 255]),
        // Clip path
        ((112, 12), [0, 0, 0, 0]),
        ((130, 30), [51, 153, 51, 255]),
        // Mask
        ((160, 10), [153, 0, 153, 255]),
        ((189, 29), [153, 0, 153, 255]),
        ((189, 30), [0, 0, 0, 0]),
        // Two shapes in a translucent group
        ((12, 62), [255, 0, 0, 128]),
        ((30, 80), [0, 0, 255, 128]),
        ((48, 88), [0, 0, 255, 128]),
        // Line with round ends
        ((50, 88), [0, 0, 0, 0]),
        ((60, 74), [0, 102, 51, 255]),
        ((80, 74), [0, 102, 51, 255]),
        ((80, 81), [0, 0, 0, 0]),
        // Pattern
        ((112, 62), [0, 153, 0, 255]),
        ((115, 62), [0, 153, 0, 255]),
        ((116, 62), [0, 0, 0, 0]),
        ((120, 91), [0, 153, 0, 255]),
        ((120, 92), [0, 0, 0, 0]),
        // Filter that swaps red and blue
        ((170, 75), [255, 204, 0, 255]),
    ] {
        let actual = pixel(&image, point);
        let is_near = actual.iter().zip(expected).all(|(a, b)| a.abs_diff(b) <= 2);
        assert!(is_near, "{actual:?} instead of {expected:?} at {point:?}");
    }
}

/// Everything is stretched to the size in the data.
#[async_test]
async fn the_size_comes_from_the_data_or_the_file() {
    let mut world = World::ready().await;
    let size =
        |width: u32, height: u32| AssetData::new().with("width", width).with("height", height);
    let source = with_content(
        r#"viewBox="0 0 900 900""#,
        r#"<path d="M0 0H900V450H0z" fill="red"/>"#,
    );
    world.site.add("tiger.svg", source.clone().into_bytes());
    world.site.add("tiger@2x.svg", source.clone().into_bytes());
    for (url, data, expected) in [
        ("tiger.svg", AssetData::new(), (150, 150)),
        ("tiger@2x.svg", AssetData::new(), (300, 300)),
        ("tiger.svg?large", size(700, 500), (700, 500)),
        ("tiger@2x.svg?large", size(700, 500), (1400, 1000)),
    ] {
        let asset = UnresolvedAsset::new(url).with_data(data);
        let texture: Texture = world.load(asset).await;
        let descriptor = world.describe(&texture);
        assert_eq!((descriptor.width, descriptor.height), expected, "{url}");
    }
    let options = SvgOptions {
        width: Some(70.0),
        height: Some(50.0),
        ..at_resolution(2.0)
    };
    let image = draw(&source, options).await.unwrap();
    for (point, expected) in [((139, 49), [255, 0, 0, 255]), ((139, 50), [0; 4])] {
        assert_eq!(pixel(&image, point), expected);
    }
}

/// The sizes were measured in Chrome 159. A size of 0 is an error.
#[async_test]
async fn sizes_are_those_of_chrome() {
    for (attributes, expected) in [
        (r#""#, (300, 150)),
        (r#"width="200" height="100""#, (200, 100)),
        (r#"width="200""#, (200, 150)),
        (r#"height="100""#, (300, 100)),
        (r#"viewBox="0 0 900 900""#, (150, 150)),
        (r#"viewBox="0 0 100 50""#, (300, 150)),
        (r#"viewBox="0 0 50 100""#, (75, 150)),
        (r#"viewBox="0 0 1 3""#, (50, 150)),
        (r#"viewBox="10 20 7 5""#, (210, 150)),
        (r#"viewBox="0 0 333 1000""#, (50, 150)),
        (r#"viewBox="0 0 1000 333""#, (300, 100)),
        (r#"viewBox="0 0 100 50" width="200""#, (200, 100)),
        (r#"viewBox="0 0 100 50" height="200""#, (400, 200)),
        (
            r#"viewBox="0 0 100 50" width="200" height="200""#,
            (200, 200),
        ),
        (
            r#"viewBox="0 0 100 50" width="100%" height="100%""#,
            (300, 150),
        ),
        (r#"viewBox="0 0 100 50" width="50%" height="80""#, (160, 80)),
        (r#"width="50%" height="80""#, (300, 80)),
        (r#"width="2in" height="1cm""#, (192, 38)),
        (r#"width="10em" height="10ex""#, (160, 83)),
        (r#"width="10rem" height="3pc""#, (160, 48)),
        (r#"width="30pt" height="20mm""#, (40, 76)),
        (r#"width="20q" height="10px""#, (19, 10)),
        (r#"width="20.4" height="20.6""#, (20, 21)),
        (r#"width="0" height="10" viewBox="0 0 10 10""#, (0, 10)),
        (r#"width="-5" height="10""#, (0, 10)),
        (r#"width="abc" height="10""#, (300, 10)),
        (r#"width="1e2" height="50""#, (100, 50)),
        (r#"width=" 20 " height="10""#, (20, 10)),
        (r#"width="20 px" height="10""#, (300, 10)),
        (r#"width="10vw" height="10vh""#, (0, 0)),
        (r#"viewBox="0 0 0 10""#, (300, 150)),
        (r#"viewBox="0 0 -5 10""#, (300, 150)),
        (r#"viewBox="0,0,30,60""#, (75, 150)),
        (r#"viewBox="0 0 30""#, (300, 150)),
        (r#"style="width:70px;height:30px""#, (300, 150)),
        (
            r#"preserveAspectRatio="none" viewBox="0 0 100 50""#,
            (300, 150),
        ),
        (
            r#"preserveAspectRatio="none" viewBox="0 0 100 50" width="30""#,
            (300, 150),
        ),
        (
            r#"preserveAspectRatio=" none slice" viewBox="0 0 50 50""#,
            (300, 150),
        ),
        (r#"preserveAspectRatio="none" width="30""#, (300, 150)),
        (r#"preserveAspectRatio="none" height="30""#, (300, 150)),
        (
            r#"preserveAspectRatio="none" width="30" height="20""#,
            (30, 20),
        ),
        (r#"preserveAspectRatio="xMinYMin" width="30""#, (30, 150)),
    ] {
        let source = format!(
            "<?xml version='1.0'?><!DOCTYPE svg><!-- <svg width='1'> -->{}",
            svg(attributes)
        );
        let size = match draw(&source, at_resolution(1.0)).await {
            Ok(image) => (image.width, image.height),
            Err(_) => (0, 0),
        };
        let expected = if expected.0 == 0 { (0, 0) } else { expected };
        assert_eq!(size, expected, "{attributes}");
    }
}

/// Without `viewBox`, Chrome stretches the exact size to the rounded one, and lengths in percent to the
/// whole. An empty `viewBox` hides everything.
#[async_test]
async fn sizes_without_a_view_box_stretch_the_picture() {
    let content = r#"<path d="M0 0H10V10H0z" fill="red"/>"#;
    for (attributes, inside, outside) in [
        (r#"width="50%" height="80""#, (19, 9), (20, 9)),
        (r#"width="100" height="25%""#, (9, 39), (9, 40)),
        (r#"width="1.5" height="100""#, (1, 9), (1, 10)),
        (
            r#"width="50%" height="80" preserveAspectRatio="xMinYMin""#,
            (19, 9),
            (20, 9),
        ),
        (
            r#"width="150" preserveAspectRatio="none""#,
            (19, 9),
            (20, 9),
        ),
        (r#"viewBox="0 0 30 10""#, (99, 99), (100, 99)),
    ] {
        let source = with_content(attributes, content);
        let image = draw(&source, at_resolution(1.0)).await.unwrap();
        assert_eq!(pixel(&image, inside), [255, 0, 0, 255], "{attributes}");
        assert_eq!(pixel(&image, outside), [0; 4], "{attributes}");
    }
    let source = with_content(r#"viewBox="0 0 0 10""#, content);
    let image = draw(&source, at_resolution(1.0)).await.unwrap();
    assert!(image.pixels.iter().all(|value| *value == 0));
}

/// Everything has its place in the exact size, which is then stretched to the whole pixels of the image.
#[async_test]
async fn sizes_with_fractions_leave_no_margin() {
    for (attributes, content, expected) in [
        // 300 x 7.5
        (
            r#"viewBox="0 0 100 2.5""#,
            "M0 0H100V2.5H0z",
            (0..300, 0..8),
        ),
        // 3.75 x 150
        (
            r#"viewBox="0 0 2.5 100""#,
            "M0 0H2.5V100H0z",
            (0..4, 0..150),
        ),
        // 300 x 85.4
        (
            r#"viewBox="0 0 1226 349""#,
            "M0 0H1226V349H0z",
            (0..300, 0..85),
        ),
        // A square of 20.4 x 20.4 in the middle of 20.4 x 30.6
        (
            r#"viewBox="0 0 10 10" width="20.4" height="30.6""#,
            "M0 0H10V10H0z",
            (0..20, 6..25),
        ),
    ] {
        let source = with_content(attributes, &format!(r#"<path d="{content}"/>"#));
        let image = draw(&source, at_resolution(1.0)).await.unwrap();
        let middle = (image.width / 2, image.height / 2);
        let columns: Vec<_> = (0..image.width)
            .filter(|x| pixel(&image, (*x, middle.1))[3] == 255)
            .collect();
        let rows: Vec<_> = (0..image.height)
            .filter(|y| pixel(&image, (middle.0, *y))[3] == 255)
            .collect();
        assert_eq!(columns, expected.0.collect::<Vec<_>>(), "{attributes}");
        assert_eq!(rows, expected.1.collect::<Vec<_>>(), "{attributes}");
    }
}

/// What is missing or in percent refers to the pixels of the image, and the content does not grow with them.
#[async_test]
async fn relative_sizes_do_not_stretch_the_picture() {
    let content = r#"<path d="M0 0H10V10H0z" fill="red"/>"#;
    for (attributes, size, resolution, expected) in [
        ("", (None, None), 2.0, (10, 10)),
        ("", (None, None), 0.5, (10, 10)),
        ("", (Some(70.0), Some(50.0)), 1.0, (10, 10)),
        ("", (Some(70.0), None), 2.0, (10, 10)),
        (r#"width="100""#, (None, None), 2.0, (20, 10)),
        (r#"width="100""#, (Some(50.0), Some(50.0)), 4.0, (20, 10)),
        (r#"height="80""#, (None, None), 2.0, (10, 20)),
        (r#"height="80""#, (None, Some(40.0)), 1.0, (10, 5)),
        (r#"width="50%" height="80""#, (None, None), 2.0, (20, 20)),
        (r#"width="50%" height="25%""#, (None, None), 2.0, (20, 40)),
        (r#"width="100%" height="100%""#, (None, None), 3.0, (10, 10)),
        // The image has whole pixels, 11 x 11.
        ("", (Some(10.3), Some(10.3)), 1.0, (9, 9)),
        (r#"width="100" height="80""#, (None, None), 2.0, (20, 20)),
        (r#"viewBox="0 0 30 15""#, (None, None), 0.5, (50, 50)),
        (
            r#"viewBox="0 0 30 15" width="50%""#,
            (Some(60.0), None),
            0.5,
            (10, 50),
        ),
    ] {
        let source = with_content(attributes, content);
        let options = SvgOptions {
            width: size.0,
            height: size.1,
            ..at_resolution(resolution)
        };
        let image = draw(&source, options).await.unwrap();
        let red = |x, y| pixel(&image, (x, y)) == [255, 0, 0, 255];
        let count = (
            (0..image.width).filter(|x| red(*x, 1)).count(),
            (0..image.height).filter(|y| red(1, *y)).count(),
        );
        assert_eq!(count, expected, "{attributes} {size:?} at {resolution}");
    }
}

/// Browsers ignore what they cannot read, so that the color around it stays.
#[async_test]
async fn colors_are_those_of_chrome() {
    const STYLE: &str = "<style>:root { --a: var(--b); --b: #f80; --c: nothing }
        .a { fill: var(--a) } .b { fill: rgb(1 2 3 / 50%); fill: nothing }
        /* .c { ; */ .c /* } */ { /* ; */ fill /* : */ : /* a */ rebeccapurple /* b */; /**/ }</style>
        <filter id='light' x='0' y='0' width='1' height='1' color-interpolation-filters='sRGB'>
        <feDiffuseLighting surfaceScale='0' lighting-color='nothing'><feDistantLight elevation='90'/>
        </feDiffuseLighting></filter>";
    for (attributes, expected) in [
        (r#"fill="nothing""#, [0, 170, 0, 255]),
        (r#"style="fill:nothing""#, [0, 170, 0, 255]),
        (r#"fill="var(--none)""#, [0, 170, 0, 255]),
        (r#"fill="var(--none, #123)""#, [17, 34, 51, 255]),
        (r#"fill="var(--a)""#, [255, 136, 0, 255]),
        (r#"fill="red" style="fill:nothing""#, [255, 0, 0, 255]),
        (r#"fill="red" style="fill:var(--c)""#, [0, 170, 0, 255]),
        (r#"class="a""#, [255, 136, 0, 255]),
        (r#"class="b""#, [1, 2, 3, 128]),
        (r#"class="c""#, [102, 51, 153, 255]),
        (r#"filter="url(#light)""#, [255, 255, 255, 255]),
        (
            r#"fill="none" stroke="nothing" stroke-width="20""#,
            [170, 0, 0, 255],
        ),
        (r#"fill="none" stroke="initial" stroke-width="20""#, [0; 4]),
        (r#"fill="url(#none)""#, [0; 4]),
        (r#"fill="url(#none) red""#, [255, 0, 0, 255]),
        (r#"fill="url(#none) nothing""#, [0, 170, 0, 255]),
        (r#"fill="rebeccapurple""#, [102, 51, 153, 255]),
        (r#"fill="rgb(255 0 0 / 50%)""#, [255, 0, 0, 128]),
        (r#"fill="rgb(10% 200 30)""#, [26, 200, 30, 255]),
        (r#"fill="oklch(0.7 0.15 50)""#, [231, 127, 62, 255]),
        (r#"fill="oklab(0.5 0.1 -0.1)""#, [129, 69, 154, 255]),
        (r#"fill="color(srgb 1 0.5 0)""#, [255, 128, 0, 255]),
        (
            r#"fill="color(display-p3 0.8 0.5 0.2)""#,
            [217, 123, 21, 255],
        ),
        (
            r#"fill="url(#none) oklch(0.7 0.15 50)""#,
            [231, 127, 62, 255],
        ),
    ] {
        let content = format!(
            r##"{STYLE}<g fill="#0a0" stroke="#a00" stroke-width="0"><path d="M0 0H8V8H0z" {attributes}/></g>"##
        );
        let source = with_content(r#"width="8" height="8""#, &content);
        let image = draw(&source, at_resolution(1.0)).await.unwrap();
        let actual = pixel(&image, (4, 4));
        // Browsers can only be asked for colors that were multiplied by alpha.
        let is_near = actual.iter().zip(expected).all(|(a, b)| a.abs_diff(b) <= 1);
        assert!(is_near, "{actual:?} for {attributes}");
    }
}

#[async_test]
async fn what_makes_no_sense_is_an_error() {
    let mut world = World::ready().await;
    for source in [
        svg(r#"width="0" height="10""#),
        svg(r#"width="1e30" height="10""#),
        svg(r#"width="16385" height="1""#),
        svg(r#"width="16000" height="16000""#),
        with_content("", "<g>"),
        "no document".to_owned(),
        String::new(),
    ] {
        let url = format!("data:image/svg+xml,{source}");
        assert!(world.try_load::<Texture>(url).await.is_err(), "{source}");
    }
}

/// An `image` element with the file in it.
fn embedded(mime: &str, bytes: &[u8]) -> String {
    let bytes = base64(bytes);
    format!(
        r#"<image width="40" height="40" style="image-rendering:pixelated" href="data:{mime};base64,{bytes}"/>"#
    )
}

const SWATCH: &[u8] = include_bytes!("../fixtures/swatch.png");

#[async_test]
async fn images_in_documents_are_drawn() {
    let source = with_content(r#"width="40" height="40""#, &embedded("image/png", SWATCH));
    let image = draw(&source, at_resolution(1.0)).await.unwrap();
    for (point, expected) in [
        ((2, 2), [0, 255, 0, 255]),
        ((37, 2), [252, 255, 0, 255]),
        ((17, 7), [108, 225, 69, 255]),
    ] {
        assert_eq!(pixel(&image, point), expected);
    }
}

/// Text is drawn with the fonts of the system, which a container may not have.
#[cfg(any(target_os = "macos", target_os = "windows", target_arch = "wasm32"))]
#[async_test]
async fn text_is_drawn() {
    for font in ["", r#"font-family="monospace""#, r#"font-family="Nowhere""#] {
        let text = format!(r#"<text y="80" font-size="90" {font}>M</text>"#);
        let source = with_content(r#"width="90" height="90""#, &text);
        let image = draw(&source, at_resolution(1.0)).await.unwrap();
        let (pixels, _) = image.pixels.as_chunks::<4>();
        let covered = pixels.iter().filter(|[.., alpha]| *alpha > 128).count();
        assert!((800..5000).contains(&covered), "{covered} with {font}");
    }
}

/// Neither upper and lower case nor the kind of name matters.
#[cfg(any(target_os = "macos", target_os = "windows", target_arch = "wasm32"))]
#[async_test]
async fn fonts_are_found_by_their_names() {
    let draw_text = async |attributes: &str, text: &str| {
        let text = format!(r#"<text y="30" font-size="30" {attributes}>{text}</text>"#);
        let source = with_content(r#"width="90" height="40""#, &text);
        draw(&source, at_resolution(1.0)).await.unwrap().pixels
    };
    let regular = draw_text(r#"font-family="Arial""#, "Hag").await;
    let bold = draw_text(r#"font-family="Arial" font-weight="bold""#, "Hag").await;
    let other = draw_text(r#"font-family="Nowhere""#, "Hag").await;
    assert!(regular != bold && regular != other && bold != other);
    for (attributes, expected) in [
        (r#"font-family="arial""#, &regular),
        (r#"font-family="ArialMT""#, &regular),
        (r#"font-family="Nowhere, arialmt""#, &regular),
        (r#"font-family="Arial-BoldMT""#, &bold),
        (r#"font-family="ArialMT" font-weight="bold""#, &bold),
        (r#"font-family="Nowhere, Nothing""#, &other),
    ] {
        assert!(
            draw_text(attributes, "Hag").await == *expected,
            "{attributes}"
        );
    }
    // No font has the last character. The others stay as they are.
    let start = |pixels: &[u8]| -> Vec<u8> {
        let (rows, _) = pixels.as_chunks::<{ 90 * 4 }>();
        rows.iter().flat_map(|row| row[..50 * 4].to_vec()).collect()
    };
    let missing = draw_text(r#"font-family="Arial""#, "Hag\u{f0000}").await;
    assert!(start(&missing) == start(&regular));
}

#[cfg(any(target_os = "macos", target_os = "windows", target_arch = "wasm32"))]
#[async_test]
async fn text_without_a_size_has_16_pixels() {
    let draw_text = async |attributes: &str| {
        let text = format!(r#"<text y="30" {attributes}>Hag</text>"#);
        let source = with_content(r#"width="90" height="40""#, &text);
        draw(&source, at_resolution(1.0)).await.unwrap().pixels
    };
    let expected = draw_text(r#"font-size="16""#).await;
    assert!(expected != draw_text(r#"font-size="15""#).await);
    assert!(draw_text("").await == expected);
}

struct Backend;

struct Shapes(String);

impl SvgBackend for Backend {
    fn parse(&self, source: &str) -> Result<Asset, AssetError> {
        Ok(Asset::custom(Shapes(source.to_owned())))
    }
}

#[async_test]
async fn svg_can_be_read_as_shapes() {
    let mut world = World::ready().await;
    world.site.add("logo.svg", svg("").into_bytes());
    let data = AssetData::new().with("parseAsGraphicsContext", true);
    let asset = UnresolvedAsset::new("logo.svg").with_data(data);
    let result = world.try_load::<Custom<Shapes>>(asset.clone()).await;
    assert!(matches!(
        result.err().unwrap().cause(),
        AssetError::Unsupported(_)
    ));

    world.assets.set_svg_backend(Backend);
    let shapes: Custom<Shapes> = world.load(asset).await;
    assert_eq!(shapes.0.0, svg(""));

    world.assets.set_preferences(AssetsPreferences {
        parse_as_graphics_context: true,
    });
    world.load::<Custom<Shapes>>("logo.svg?again").await;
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
    world.assets.set_svg_backend(Backend);
    world
        .load::<Custom<Shapes>>("data:image/svg+xml,%3Csvg/%3E")
        .await;
}

#[async_test]
async fn should_load_a_spritesheet_with_an_svg() {
    let mut world = World::ready().await;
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

/// What only the renderer for the desktop has to take care of. Browsers do it themselves.
#[cfg(not(target_arch = "wasm32"))]
mod desktop {
    use super::*;

    fn is_empty(image: &ImageData) -> bool {
        image.pixels.iter().all(|value| *value == 0)
    }

    fn picture(content: &str) -> String {
        with_content(r#"width="40" height="40""#, content)
    }

    /// Elements of which each one refers to the next. `@` in the text stands for its number, and `+` for the
    /// next one.
    fn chain(length: usize, element: &str, last: &str) -> String {
        let elements: String = (0..length)
            .map(|at| {
                element
                    .replace('@', &at.to_string())
                    .replace('+', &(at + 1).to_string())
            })
            .collect();
        elements + &last.replace('@', &length.to_string())
    }

    async fn draw_picture(content: &str) -> Result<ImageData, AssetError> {
        draw(&picture(content), at_resolution(1.0)).await
    }

    #[pollster::test]
    async fn nothing_else_is_read() {
        let file = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/picture.png");
        assert!(std::fs::exists(file).unwrap());
        for href in [
            file,
            &format!("file://{file}"),
            "tests/fixtures/picture.png",
            "http://example.com/picture.png",
        ] {
            let image = format!(r#"<image width="40" height="40" href="{href}"/>"#);
            assert!(is_empty(&draw_picture(&image).await.unwrap()), "{href}");
            let image = format!(r#"<filter id="f"><feImage href="{href}"/></filter>"#)
                + r#"<g filter="url(#f)"><path d="M0 0H40V40H0z" fill="none"/></g>"#;
            assert!(is_empty(&draw_picture(&image).await.unwrap()), "{href}");
        }
        let entity = format!(r#"<!DOCTYPE svg [<!ENTITY file SYSTEM "file://{file}">]>"#)
            + &picture("<text>&file;</text>");
        assert!(draw(&entity, at_resolution(1.0)).await.is_err());
    }

    #[pollster::test]
    async fn embedded_images_have_limits() {
        // All of them have 8 x 8 pixels.
        let webp = include_bytes!("../fixtures/swatch.webp");
        // It claims to have only one, and has an extension before the picture.
        let gif = [
            &b"GIF89a\x01\0\x01\0\x81\0\0\xff\0\0\0\xff\0\0\0\0\0\0\0"[..],
            b"!\xf9\x04\0\0\0\0\0",
            b",\0\0\0\0\x08\0\x08\0\0",
            b"\x08\x0f\0\x01\x08\x1cH\xb0\xa0\xc1\x83\x08\x13*L\x18\x10\0;",
        ]
        .concat();
        let limited = |image_side, image_pixels| SvgOptions {
            width: Some(5.0),
            height: Some(5.0),
            limits: AssetLimits {
                image_side,
                image_pixels,
                ..AssetLimits::default()
            },
            ..at_resolution(1.0)
        };
        for (mime, bytes) in [
            ("image/png", SWATCH),
            ("image/webp", webp),
            // Browsers look at the content only.
            ("image/png", webp),
            ("image/gif", &gif),
        ] {
            let source = picture(&embedded(mime, bytes));
            // In a document in the document as well
            let nested = picture(&embedded("image/svg+xml", source.as_bytes()));
            for (options, expected) in [
                (limited(8, 64), true),
                (limited(7, 64), false),
                (limited(8, 63), false),
            ] {
                for source in [&source, &nested] {
                    let drawn = draw(source, options).await.unwrap();
                    assert_eq!(!is_empty(&drawn), expected, "{source}");
                }
            }
        }
    }

    #[pollster::test]
    async fn embedded_documents_need_their_type() {
        let square = picture(r#"<path d="M0 0H40V40H0z"/>"#);
        for (mime, is_drawn) in [("image/svg+xml", true), ("text/xml", false)] {
            let source = embedded(mime, square.as_bytes());
            assert_eq!(!is_empty(&draw_picture(&source).await.unwrap()), is_drawn);
        }
    }

    #[pollster::test]
    async fn documents_that_refer_to_themselves_are_errors() {
        for content in [
            r##"<g id="a"><use href="#b"/></g><g id="b"><use href="#a"/></g>"##,
            r##"<g id="a"><use href="#a"/></g>"##,
            r#"<mask id="a"><path mask="url(#a)"/></mask>"#,
            r#"<pattern id="a"><path fill="url( '#a' )"/></pattern>"#,
            r#"<clipPath id="a" style="clip-path:url(&quot;#a&quot;)"/>"#,
        ] {
            assert!(draw_picture(content).await.is_err(), "{content}");
        }
        // Neither links nor colors refer to anything.
        let content = r##"<g id="abc"><a href="#abc"><path d="M0 0H9V9H0z" fill="#abc"/></a></g>"##;
        assert!(!is_empty(&draw_picture(content).await.unwrap()));
    }

    /// They would overflow the stack, which ends the whole application.
    #[pollster::test]
    async fn too_deep_documents_are_errors() {
        let nest = |start: &str, end, times| {
            [
                &start.repeat(times),
                r#"<path d="M0 0H9V9H0z"/>"#,
                &str::repeat(end, times),
            ]
            .concat()
        };
        for content in [
            nest("<g>", "</g>", 100_000),
            nest(r#"<g opacity=".9">"#, "</g>", 1100),
            chain(
                100_000,
                r##"<mask id="n@"><g mask="url(#n+)"/></mask>"##,
                "",
            ),
            chain(100_000, r##"<mask id="n@" mask="url(#n+)"/>"##, ""),
            chain(100_000, r##"<clipPath id="n@" clip-path="url(#n+)"/>"##, ""),
            chain(
                100_000,
                r##"<marker id="n@"><path marker-end="url(#n+)"/></marker>"##,
                "",
            ),
            chain(100_000, r##"<pattern id="n@" href="#n+"/>"##, ""),
            chain(
                100_000,
                r##"<filter id="n@"><feImage href="#n+"/></filter>"##,
                "",
            ),
            chain(100_000, r##"<g id="n@"><use href="#n+"/></g>"##, ""),
            // Names in quotes can have spaces.
            chain(
                100_000,
                r##"<pattern id="n @"><path fill="url('#n +')"/></pattern>"##,
                "",
            ),
            // Style sheets can connect elements, too.
            chain(
                100,
                r##"<style>.n@ { mask: url("#n+") }</style><mask id="n@"/>"##,
                "",
            ) + &nest("<g>", "</g>", 100),
        ] {
            let error = draw_picture(&content).await.unwrap_err();
            assert!(matches!(error, AssetError::Invalid { .. }), "{error}");
        }
    }

    /// As much as is allowed has to fit onto the stack, also with another document in the deepest place.
    #[pollster::test]
    async fn deep_documents_do_not_overflow_the_stack() {
        const SQUARE: &str = "M0 0H9V9H0z";
        for (tag, link, attributes) in [
            (
                "pattern",
                "fill",
                r#"width="9" height="9" patternUnits="userSpaceOnUse""#,
            ),
            ("mask", "mask", r#"fill="red""#),
            ("clipPath", "clip-path", ""),
            (
                "marker",
                "marker-start",
                r#"markerWidth="9" markerHeight="9""#,
            ),
        ] {
            let link = |name| format!(r##"{link}="url(#{name})""##);
            let content = |length, last: &str| {
                let path = format!(r#"<path d="{SQUARE}" stroke="red" {}/>"#, link("n+"));
                let element = format!(r#"<{tag} id="n@" {attributes}>{path}</{tag}>"#);
                let last = format!(r#"<{tag} id="n@" {attributes}>{last}</{tag}>"#);
                chain(length, &element, &last)
                    + &format!(r#"<path d="{SQUARE}" stroke="red" {}/>"#, link("n0"))
            };
            let inner = content(2000, &format!(r#"<path d="{SQUARE}"/>"#));
            let image = embedded("image/svg+xml", picture(&inner).as_bytes());
            let result = draw_picture(&content(4000, &image)).await;
            assert!(result.is_ok(), "{tag}: {result:?}");
        }
        // A document in a document may only have half as many.
        for (length, is_allowed) in [(2000, true), (2500, false)] {
            let element = r#"<mask id="n@"><path d="M0 0H9V9z" mask="url(#n+)"/></mask>"#;
            let inner = chain(length, element, "") + r#"<path d="M0 0H9V9H0z"/>"#;
            assert!(!is_empty(&draw_picture(&inner).await.unwrap()));
            let image = embedded("image/svg+xml", picture(&inner).as_bytes());
            let image = draw_picture(&image).await.unwrap();
            assert_eq!(!is_empty(&image), is_allowed, "{length}");
        }
        // Each document may have half as many levels as the one around it.
        let element = r#"<mask id="n@"><path d="M0 0H9V9z" mask="url(#n+)"/></mask>"#;
        let mut content = String::new();
        for _ in 0..8 {
            content = chain(4000, element, &format!(r#"<mask id="n@">{content}</mask>"#))
                + r#"<path d="M0 0H9V9H0z" mask="url(#n0)"/>"#;
            content = embedded("image/svg+xml", picture(&content).as_bytes());
        }
        assert!(draw_picture(&content).await.is_ok());
    }

    #[pollster::test]
    async fn huge_numbers_of_elements_are_errors() {
        // A billion rectangles
        let uses = r##"<use href="#n+"/>"##.repeat(10);
        let content = chain(
            9,
            &format!(r#"<g id="n@">{uses}</g>"#),
            r#"<path id="n@" d="M0 0H9V9H0z"/>"#,
        );
        assert!(draw_picture(&content).await.is_err());
        // The same in entities
        let entities: String = (0..9)
            .map(|at| {
                format!(
                    r#"<!ENTITY e{} "{}">"#,
                    at + 1,
                    format!("&e{at};").repeat(10)
                )
            })
            .collect();
        let source = format!(r#"<!DOCTYPE svg [<!ENTITY e0 "xxxxxxxxxx">{entities}]>"#)
            + &picture("<text>&e9;</text>");
        assert!(draw(&source, at_resolution(1.0)).await.is_err());
    }

    /// The parser would allow all of them and need more memory than there is.
    #[pollster::test]
    async fn entities_that_grow_too_much_are_errors() {
        const SQUARE: &str = r#"<path d="M0 0H40V40H0z"/>"#;
        // An entity in an entity, and how often each one is used
        for (length, inner, outer, is_allowed) in [
            (100, 100, 90, true),
            (100, 100, 110, false),
            (10_000, 1, 90, true),
            (10_000, 1, 110, false),
            // More than a megabyte, but not much more than the file has itself
            (300_000, 1, 4, true),
            (300_000, 1, 6, false),
        ] {
            let source = format!(
                r#"<!DOCTYPE svg [<!ENTITY a "{}"><!ENTITY b '{}'>]>"#,
                " ".repeat(length),
                "&a;".repeat(inner)
            ) + &picture(&(SQUARE.to_owned() + &"&b;".repeat(outer)));
            match draw(&source, at_resolution(1.0)).await {
                Ok(image) => assert!(is_allowed && !is_empty(&image), "{length}"),
                Err(error) => {
                    assert!(!is_allowed, "{length}: {error}");
                    assert!(error.to_string().contains("entities"), "{error}");
                }
            }
        }
    }

    /// They are drawn into an image first, which would need more memory than there is.
    #[pollster::test]
    async fn too_large_patterns_are_errors() {
        const SQUARE: &str = r#"<path d="M0 0H9V9H0z" fill="red"/>"#;
        let pattern = |id: &str, attributes: &str, content: &str| {
            format!(r#"<pattern id="{id}" width="1" height="1" {attributes}>{content}</pattern>"#)
        };
        let draw_patterns = |attributes, using: &str| {
            let picture = pattern("a", attributes, SQUARE) + using;
            async move { draw_picture(&picture).await }
        };
        let large = r#"patternTransform="scale(1e6)""#;
        let filled = r##"<path d="M0 0H40V40H0z" fill="url(#a)"/>"##;
        for using in [
            filled.to_owned(),
            format!("<g opacity='.5'>{filled}</g>"),
            r##"<path d="M0 0H40V40H0z" stroke="url(#a)"/>"##.to_owned(),
            r##"<text y="20" font-size="20" fill="url(#a)">M</text>"##.to_owned(),
            pattern("b", "", filled) + &filled.replace("#a", "#b"),
            format!(r##"<mask id="b">{filled}</mask><g mask="url(#b)">{SQUARE}</g>"##),
            format!(
                r##"<mask id="c">{filled}</mask><mask id="b" mask="url(#c)">{SQUARE}</mask>
                    <g mask="url(#b)">{SQUARE}</g>"##
            ),
            format!(
                r##"<filter id="b"><feImage href="#c"/></filter><defs><g id="c">{filled}</g></defs>
                    <g filter="url(#b)">{SQUARE}</g>"##
            ),
        ] {
            // Without a font there is no text.
            let is_drawn = !using.contains("text") || cfg!(target_os = "macos");
            let result = draw_patterns(large, &using).await;
            assert_eq!(
                matches!(result, Err(AssetError::TooLarge { .. })),
                is_drawn,
                "{using}"
            );
            assert!(draw_patterns("", &using).await.is_ok(), "{using}");
        }
        assert!(draw_patterns(large, SQUARE).await.is_ok());
    }

    /// tiny-skia would end the whole application.
    #[pollster::test]
    async fn too_large_shapes_are_errors() {
        const SQUARE: &str = r#"<path d="M0 0H40V40H0z""#;
        const TURNED: &str = r#"transform="rotate(45)"><path d="M0 0C26e3 0 26e3 9 0 9z"/>"#;
        let curve = |size: &str| format!(r#"<path d="M20 0C-{size} 9 {size} 30 20 40z"/>"#);
        for shape in [
            curve("1e6"),
            r#"<path d="M20 0Q1e6 20 20 40z"/>"#.to_owned(),
            r#"<circle r="1e5" cx="-1e5"/>"#.to_owned(),
            r#"<path d="M0 0L-1e12 9 1e12 30"/>"#.to_owned(),
            r#"<path d="M0 0L-3e8 9 3e8 30"/>"#.to_owned(),
            format!(
                r#"{SQUARE} fill="none" stroke="red" stroke-width="6e3" stroke-linejoin="miter-clip"
                    stroke-miterlimit="100"/>"#
            ),
            format!(r#"{SQUARE} fill="none" stroke="red" stroke-width="1e20"/>"#),
            format!(r#"{SQUARE} stroke="red" stroke-width="1e5" stroke-linejoin="round"/>"#),
            format!(r#"{SQUARE} stroke="red" stroke-width="1e5" stroke-linecap="round"/>"#),
            format!(r#"<g transform="scale(1e5)">{}</g>"#, curve("9")),
            format!(r#"<g transform="translate(-1e6)">{}</g>"#, curve("1e6")),
            format!(
                r##"<clipPath id="a">{}</clipPath>{SQUARE} clip-path="url(#a)"/>"##,
                curve("1e6")
            ),
            format!(
                r##"<clipPath id="a">{}</clipPath><clipPath id="b" clip-path="url(#a)">{SQUARE}/></clipPath>
                    {SQUARE} clip-path="url(#b)"/>"##,
                curve("1e6")
            ),
            format!(
                r##"<mask id="a">{}</mask>{SQUARE} mask="url(#a)"/>"##,
                curve("1e6")
            ),
            // The shape in the clip path is as large as the picture.
            format!(
                r##"<clipPath id="a" transform="scale(1e5)">{}</clipPath>{SQUARE} clip-path="url(#a)"/>"##,
                curve("9")
            ),
            // The mask itself is large, not what is in it.
            format!(
                r##"<mask id="a" maskUnits="userSpaceOnUse" x="0" y="-7e6" width="6e7" height="8e6">
                    {SQUARE}/></mask><g transform="rotate(80) scale(190)">{SQUARE} mask="url(#a)"/></g>"##
            ),
            format!(
                r##"<pattern id="a" width="1" height="1">{}</pattern>{SQUARE} fill="url(#a)"/>"##,
                curve("1e6")
            ),
            // Filters are drawn first and rotated then.
            format!(r##"<filter id="a"><feOffset/></filter><g filter="url(#a)" {TURNED}</g>"##),
            embedded("image/svg+xml", picture(&curve("1e6")).as_bytes()),
            format!(
                r#"<g transform="scale(1e9)">{}</g>"#,
                embedded("image/png", SWATCH)
            ),
        ] {
            let result = draw_picture(&shape).await;
            assert!(
                matches!(result, Err(AssetError::Invalid { .. })),
                "{shape}: {result:?}"
            );
        }
        for shape in [
            curve("9e3"),
            r#"<path d="M-1e7 -1e7H1e7V1e7H-1e7z"/>"#.to_owned(),
            format!(r#"{SQUARE} stroke="red" stroke-width="1e6"/>"#),
            // Curves around the picture, or beside it
            r#"<circle r="1e6"/>"#.to_owned(),
            format!(r#"{SQUARE}/><circle r="1e5" cx="2e5"/>"#),
            format!("{SQUARE}/><g {TURNED}</g>"),
            format!(
                r#"{SQUARE}/><g transform="translate(1e6)">{}</g>"#,
                curve("9")
            ),
        ] {
            let image = draw_picture(&shape).await.unwrap();
            assert_eq!(pixel(&image, (20, 20))[3], 255, "{shape}");
        }
    }

    /// Chrome uses others if the system has another language.
    #[cfg(target_os = "macos")]
    #[pollster::test]
    async fn generic_fonts_are_those_of_chrome_in_english() {
        let draw_text = async |family: &str| {
            let text = format!(r#"<text y="20" font-size="20" {family}>Ha</text>"#);
            draw_picture(&text).await.unwrap().pixels
        };
        for (generic, name) in [
            ("serif", "Times"),
            ("sans-serif", "Helvetica"),
            ("cursive", "Apple Chancery"),
            ("fantasy", "Papyrus"),
            ("monospace", "Menlo"),
        ] {
            let generic = draw_text(&format!(r#"font-family="{generic}""#)).await;
            let named = draw_text(&format!(r#"font-family="{name}""#)).await;
            let default = draw_text("").await;
            assert!(generic == named, "{name}");
            assert_eq!(generic == default, name == "Times", "{name}");
        }
    }

    /// Without a font there is no text.
    #[cfg(target_os = "macos")]
    #[pollster::test]
    async fn too_large_text_is_an_error() {
        // The lower end of the letter is in the picture.
        for (size, is_allowed) in [("60", true), ("1e6", false)] {
            let text =
                format!(r#"<text x="20" y="20" text-anchor="middle" font-size="{size}">O</text>"#);
            assert_eq!(draw_picture(&text).await.is_ok(), is_allowed, "{size}");
        }
    }

    /// They need images for everything around the picture that they may move into it.
    #[pollster::test]
    async fn too_large_filters_are_errors() {
        let options = SvgOptions {
            limits: AssetLimits {
                image_pixels: 40 * 40,
                ..AssetLimits::default()
            },
            ..at_resolution(1.0)
        };
        for (size, is_allowed) in [("100%", true), ("200%", false)] {
            let source = picture(&format!(
                r##"<filter id="a" x="0" y="0" width="{size}" height="100%"><feOffset/></filter>
                    <path d="M0 0H40V40H0z" filter="url(#a)"/>"##
            ));
            match draw(&source, options).await {
                Ok(image) => assert!(is_allowed && pixel(&image, (20, 20))[3] == 255),
                Err(error) => assert!(
                    !is_allowed && matches!(error, AssetError::TooLarge { .. }),
                    "{error}"
                ),
            }
        }
    }

    /// Every level draws eight times as much, which is still fast enough with four.
    #[pollster::test]
    async fn masks_in_masks_are_drawn() {
        let paths = r##"<path d="M0 0H40V40H0z" fill="#fff" mask="url(#n+)"/>"##.repeat(8);
        let content = chain(
            3,
            &format!(r#"<mask id="n@">{paths}</mask>"#),
            r##"<mask id="n@"><path d="M0 0H20V40H0z" fill="#fff"/></mask>"##,
        ) + r##"<path d="M0 0H40V40H0z" fill="red" mask="url(#n0)"/>"##;
        let image = draw_picture(&content).await.unwrap();
        assert_eq!(pixel(&image, (19, 20)), [255, 0, 0, 255]);
        assert_eq!(pixel(&image, (20, 20)), [0; 4]);
    }

    /// Draws the files that a list in `RPIXI_SVG_DIR` names.
    #[pollster::test]
    #[ignore = "a part of tests/compare-svg.mjs"]
    async fn draw_files() {
        let directory = std::path::PathBuf::from(std::env::var_os("RPIXI_SVG_DIR").unwrap());
        for line in std::fs::read_to_string(directory.join("list"))
            .unwrap()
            .lines()
        {
            let [name, width, height, resolution] = line.split(' ').collect::<Vec<_>>()[..] else {
                panic!("{line}");
            };
            let source = std::fs::read_to_string(directory.join(format!("{name}.svg"))).unwrap();
            let options = SvgOptions {
                width: width.parse().ok(),
                height: height.parse().ok(),
                ..at_resolution(resolution.parse().unwrap())
            };
            let image = draw(&source, options).await.unwrap();
            let mut bytes = [image.width.to_le_bytes(), image.height.to_le_bytes()].concat();
            bytes.extend_from_slice(&image.pixels);
            std::fs::write(directory.join(format!("{name}.rgba")), bytes).unwrap();
        }
    }

    /// More than there are threads.
    #[pollster::test]
    async fn many_pictures_are_drawn_at_once() {
        let assets = Assets::new();
        let images: Vec<_> = (0..100)
            .map(|_| {
                assets
                    .context()
                    .draw_svg(PICTURE.to_owned(), at_resolution(1.0))
            })
            .collect();
        for image in images {
            assert_eq!(pixel(&image.await.unwrap(), (20, 40)), [204, 102, 0, 255]);
        }
    }
}

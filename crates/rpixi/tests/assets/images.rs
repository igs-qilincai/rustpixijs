//! Colors and sizes of decoded images. The values were measured in Chrome 159, so on the web this only proves
//! that they still are the same.

#[cfg(not(target_arch = "wasm32"))]
use pollster::test as async_test;
use rpixi::assets::{AssetError, Assets, ImageData, ImageFormat};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as async_test;

use crate::files::{
    adobe_segment, chunk, cmyk_jpeg, cmyk_profile, exif, gray_profile, icc_chunk, icc_segment,
    jpeg_with, jpeg_with_first, png, png_with, rgb_profile, segment, webp_with_icc,
};

/// The first column and row, the last ones and some between, as far as the image is large enough.
const POINTS: [(u32, u32); 6] = [(0, 0), (7, 0), (3, 1), (5, 3), (2, 5), (6, 6)];

macro_rules! images {
    ($($name:literal, $file:expr, ($width:literal, $height:literal) $pixels:tt;)*) => {
        [$(($name, $file.to_vec(), ($width, $height), &$pixels[..])),*]
    };
}

const SWATCH: &[u8] = include_bytes!("../fixtures/swatch.png");
const PHOTO: &[u8] = include_bytes!("../fixtures/photo.jpg");
/// The only photo with all colors of every pixel.
const PROGRESSIVE: &[u8] = include_bytes!("../fixtures/photo-progressive.jpg");
const GRAY: &[u8] = include_bytes!("../fixtures/photo-gray.jpg");
const CMYK: &[u8] = include_bytes!("../fixtures/photo-cmyk.jpg");
const WEBP: &[u8] = include_bytes!("../fixtures/photo.webp");
const ALPHA_WEBP: &[u8] = include_bytes!("../fixtures/photo-alpha.webp");
const SWATCH_WEBP: &[u8] = include_bytes!("../fixtures/swatch.webp");

/// What is in the swatch files: four rows of opaque colors and four with less and less alpha.
fn swatch(x: u32, y: u32) -> [u8; 4] {
    let alpha = if y < 4 { 255 } else { 230 - y * 25 };
    [x * 36, 255 - y * 30, x * y * 23 % 256, alpha].map(|value| value as u8)
}

fn swatch_with(chunks: &[Vec<u8>]) -> Vec<u8> {
    png_with(SWATCH, chunks)
}

fn turned_swatch() -> Vec<u8> {
    // Another height than width, so that turning it shows.
    let rows: [Vec<u8>; 6] =
        std::array::from_fn(|y| (0..8).flat_map(|x| swatch(x, y as u32)).collect());
    png(8, 8, 6, &[chunk(b"eXIf", &exif(6))], &rows)
}

fn gray_png(chunks: &[Vec<u8>]) -> Vec<u8> {
    let rows = [0, 255].map(|y| {
        (0..8)
            .flat_map(|x| (x * 9000 + y as u16).to_be_bytes())
            .collect()
    });
    png(8, 16, 0, chunks, &rows)
}

fn gray_png_with_alpha(chunks: &[Vec<u8>]) -> Vec<u8> {
    let rows = [255, 90].map(|alpha| (0..8).flat_map(|x| [x * 36, alpha]).collect());
    png(8, 8, 4, chunks, &rows)
}

/// Two bits for each pixel.
pub fn palette_png(chunks: &[Vec<u8>]) -> Vec<u8> {
    let colors = chunk(b"PLTE", &[255, 0, 0, 0, 255, 0, 0, 0, 255, 90, 90, 90]);
    let alpha = chunk(b"tRNS", &[255, 128, 0]);
    let chunks = [chunks, &[colors, alpha]].concat();
    png(8, 2, 3, &chunks, &[vec![0b00_01_10_11, 0b11_10_01_00]])
}

fn gamma() -> Vec<u8> {
    chunk(b"gAMA", &55_000_u32.to_be_bytes())
}

/// Nearly Display P3.
fn primaries() -> Vec<u8> {
    let values = [31270, 32900, 68000, 32000, 26500, 69000, 15000, 6000];
    chunk(b"cHRM", &values.map(u32::to_be_bytes).concat())
}

fn color_space(primaries: u8, transfer: u8) -> Vec<u8> {
    chunk(b"cICP", &[primaries, transfer, 0, 1])
}

async fn decode(bytes: Vec<u8>, is_premultiplied: bool) -> ImageData {
    let assets = Assets::new();
    let image = assets
        .context()
        .decode_image(bytes.into(), is_premultiplied);
    image.await.unwrap()
}

fn samples(image: &ImageData) -> Vec<[u8; 4]> {
    POINTS
        .into_iter()
        .filter(|(x, y)| *x < image.width && *y < image.height)
        .map(|(x, y)| {
            let at = ((y * image.width + x) * 4) as usize;
            image.pixels[at..at + 4].try_into().unwrap()
        })
        .collect()
}

/// As they are drawn. Browsers do not keep more of colors that are transparent.
fn premultiply([r, g, b, a]: [u8; 4]) -> [i32; 4] {
    let color = |value: u8| (i32::from(value) * i32::from(a) + 127) / 255;
    [color(r), color(g), color(b), a.into()]
}

#[async_test]
async fn colors_are_those_of_chrome() {
    let mut problems = Vec::new();
    for (name, bytes, size, expected) in images! {
        "swatch", SWATCH, (8, 8) [[0, 255, 0, 255], [252, 255, 0, 255], [108, 225, 69, 255], [180, 165, 89, 255], [73, 104, 231, 105], [217, 77, 61, 80]];
        "swatch with gAMA", swatch_with(&[gamma()]), (8, 8) [[0, 255, 0, 255], [253, 255, 0, 255], [126, 231, 86, 255], [193, 179, 107, 255], [90, 124, 236, 105], [223, 96, 77, 80]];
        "swatch with gAMA and sRGB", swatch_with(&[gamma(), chunk(b"sRGB", &[0])]), (8, 8) [[0, 255, 0, 255], [252, 255, 0, 255], [108, 225, 69, 255], [180, 165, 89, 255], [73, 104, 231, 105], [217, 77, 61, 80]];
        "swatch with gAMA and cHRM", swatch_with(&[gamma(), primaries()]), (8, 8) [[0, 255, 0, 255], [252, 255, 0, 255], [79, 234, 53, 255], [195, 179, 96, 255], [80, 124, 243, 105], [242, 83, 67, 80]];
        "swatch with gAMA and iCCP", swatch_with(&[gamma(), icc_chunk(&rgb_profile())]), (8, 8) [[0, 255, 0, 255], [251, 255, 0, 255], [32, 229, 0, 255], [185, 166, 74, 255], [61, 107, 240, 105], [236, 61, 45, 80]];
        "swatch with gAMA and cICP", swatch_with(&[gamma(), color_space(12, 13)]), (8, 8) [[0, 255, 0, 255], [251, 255, 0, 255], [32, 228, 11, 255], [183, 164, 75, 255], [63, 104, 238, 105], [236, 61, 51, 80]];
        "swatch with cICP 1/1", swatch_with(&[color_space(1, 1)]), (8, 8) [[0, 255, 0, 255], [252, 255, 0, 255], [100, 223, 59, 255], [176, 160, 80, 255], [63, 97, 228, 105], [214, 67, 51, 80]];
        "swatch with cICP 1/11", swatch_with(&[color_space(1, 11)]), (8, 8) [[0, 255, 0, 255], [252, 255, 0, 255], [100, 223, 59, 255], [176, 160, 80, 255], [63, 97, 228, 105], [214, 67, 51, 80]];
        "swatch with cICP 1/15", swatch_with(&[color_space(1, 15)]), (8, 8) [[0, 255, 0, 255], [252, 255, 0, 255], [100, 223, 59, 255], [176, 160, 80, 255], [63, 97, 228, 105], [214, 67, 51, 80]];
        "swatch with cICP 9/14", swatch_with(&[color_space(9, 14)]), (8, 8) [[0, 255, 0, 255], [255, 255, 0, 255], [0, 234, 0, 255], [189, 158, 61, 255], [0, 97, 240, 105], [255, 0, 35, 80]];
        "swatch with cICP 1/4", swatch_with(&[color_space(1, 4)]), (8, 8) [[0, 255, 0, 255], [252, 255, 0, 255], [108, 226, 67, 255], [181, 166, 88, 255], [70, 104, 231, 105], [217, 77, 57, 80]];
        "swatch with cICP 6/6", swatch_with(&[color_space(6, 6)]), (8, 8) [[63, 251, 0, 255], [251, 253, 0, 255], [110, 220, 57, 255], [174, 159, 79, 255], [70, 100, 231, 105], [210, 73, 48, 80]];
        "swatch, turned", turned_swatch(), (6, 8) [[0, 104, 0, 105], [36, 195, 46, 255], [108, 255, 0, 255], [180, 165, 89, 255]];
        "gray PNG", gray_png(&[]), (8, 2) [[0, 0, 0, 255], [246, 246, 246, 255], [106, 106, 106, 255]];
        "gray PNG with iCCP", gray_png(&[icc_chunk(&rgb_profile())]), (8, 2) [[0, 0, 0, 255], [246, 246, 246, 255], [106, 106, 106, 255]];
        "gray PNG with iCCP for gray", gray_png(&[icc_chunk(&gray_profile())]), (8, 2) [[0, 0, 0, 255], [249, 249, 249, 255], [141, 141, 141, 255]];
        "gray PNG with alpha and iCCP for gray", gray_png_with_alpha(&[icc_chunk(&gray_profile())]), (8, 2) [[0, 0, 0, 255], [253, 253, 253, 255], [142, 142, 142, 90]];
        "PNG with a palette", palette_png(&[]), (8, 1) [[255, 0, 0, 255], [255, 0, 0, 255]];
        "PNG with a palette and iCCP", palette_png(&[icc_chunk(&rgb_profile())]), (8, 1) [[255, 0, 0, 255], [255, 0, 0, 255]];
        "photo", PHOTO, (24, 16) [[1, 2, 191, 255], [65, 5, 165, 255], [28, 16, 186, 255], [50, 44, 170, 255], [17, 76, 178, 255], [58, 92, 155, 255]];
        "progressive photo", PROGRESSIVE, (24, 16) [[1, 0, 198, 255], [69, 2, 170, 255], [32, 14, 186, 255], [49, 44, 172, 255], [20, 75, 176, 255], [60, 91, 156, 255]];
        "photo with ICC", jpeg_with(PHOTO, &[icc_segment(&rgb_profile())]), (24, 16) [[0, 0, 201, 255], [70, 0, 173, 255], [24, 7, 195, 255], [48, 39, 178, 255], [0, 76, 186, 255], [42, 93, 161, 255]];
        "photo, turned", jpeg_with(PHOTO, &[segment(0xe1, &[b"Exif\0\0", &exif(6)[..]].concat())]), (16, 24) [[8, 220, 159, 255], [7, 117, 176, 255], [9, 181, 159, 255], [29, 150, 161, 255], [48, 196, 136, 255], [61, 134, 149, 255]];
        "photo in RGB", jpeg_with_first(PROGRESSIVE, &adobe_segment(0)), (24, 16) [[23, 227, 112, 255], [41, 201, 148, 255], [39, 211, 123, 255], [60, 191, 120, 255], [70, 188, 92, 255], [89, 166, 107, 255]];
        "photo in RGB with ICC", jpeg_with(&jpeg_with_first(PROGRESSIVE, &adobe_segment(0)), &[icc_segment(&rgb_profile())]), (24, 16) [[0, 232, 97, 255], [0, 206, 145, 255], [0, 216, 114, 255], [0, 196, 113, 255], [0, 193, 78, 255], [51, 170, 101, 255]];
        "subsampled photo in RGB", jpeg_with_first(PHOTO, &adobe_segment(0)), (24, 16) [[23, 223, 112, 255], [41, 198, 145, 255], [39, 211, 120, 255], [60, 190, 121, 255], [70, 189, 90, 255], [89, 165, 106, 255]];
        "gray photo", GRAY, (24, 16) [[23, 23, 23, 255], [41, 41, 41, 255], [39, 39, 39, 255], [60, 60, 60, 255], [70, 70, 70, 255], [89, 89, 89, 255]];
        "gray photo with ICC", jpeg_with(GRAY, &[icc_segment(&rgb_profile())]), (24, 16) [[16, 16, 16, 255], [36, 36, 36, 255], [34, 34, 34, 255], [57, 57, 57, 255], [68, 68, 68, 255], [88, 88, 88, 255]];
        "gray photo with ICC for gray", jpeg_with(GRAY, &[icc_segment(&gray_profile())]), (24, 16) [[46, 46, 46, 255], [72, 72, 72, 255], [69, 69, 69, 255], [95, 95, 95, 255], [106, 106, 106, 255], [125, 125, 125, 255]];
        "photo in CMYK", CMYK, (24, 16) [[0, 0, 200, 255], [70, 0, 172, 255], [29, 15, 185, 255], [50, 45, 171, 255], [20, 75, 177, 255], [60, 90, 157, 255]];
        "photo in CMYK with ICC for CMYK", jpeg_with(CMYK, &[icc_segment(&cmyk_profile())]), (24, 16) [[97, 54, 124, 255], [135, 54, 104, 255], [114, 61, 118, 255], [124, 77, 116, 255], [103, 86, 127, 255], [127, 97, 118, 255]];
        "photo in YCCK", jpeg_with_first(CMYK, &adobe_segment(2)), (24, 16) [[154, 255, 255, 255], [123, 172, 255, 255], [146, 228, 255, 255], [145, 207, 255, 255], [166, 252, 255, 255], [154, 203, 255, 255]];
        "photo in YCCK with ICC for CMYK", jpeg_with(&jpeg_with_first(CMYK, &adobe_segment(2)), &[icc_segment(&cmyk_profile())]), (24, 16) [[152, 207, 230, 255], [142, 155, 200, 255], [151, 190, 220, 255], [154, 179, 213, 255], [164, 209, 231, 255], [162, 179, 212, 255]];
        "lossy WebP", WEBP, (24, 16) [[5, 0, 200, 255], [67, 4, 169, 255], [33, 13, 193, 255], [47, 42, 169, 255], [17, 78, 180, 255], [56, 96, 155, 255]];
        "lossy WebP with ICC", webp_with_icc(WEBP, 24, 16, &rgb_profile()), (24, 16) [[1, 0, 210, 255], [72, 0, 178, 255], [30, 3, 203, 255], [44, 37, 177, 255], [0, 78, 188, 255], [36, 97, 161, 255]];
        "lossy WebP with alpha", ALPHA_WEBP, (24, 16) [[0, 0, 200, 23], [62, 0, 168, 41], [33, 7, 190, 39], [46, 42, 167, 61], [15, 76, 179, 70], [54, 95, 155, 89]];
        "lossless WebP", SWATCH_WEBP, (8, 8) [[0, 255, 0, 255], [252, 255, 0, 255], [108, 225, 69, 255], [180, 165, 89, 255], [70, 104, 228, 105], [214, 73, 57, 80]];
    } {
        let image = decode(bytes, false).await;
        let actual_size = (image.width, image.height);
        let actual = samples(&image);
        let is_close = actual_size == size
            && actual.len() == expected.len()
            && actual.iter().zip(expected).all(|(a, b): (_, &[u8; 4])| {
                let pairs = premultiply(*a).into_iter().zip(premultiply(*b));
                // Browsers calculate inks with less loss.
                let tolerance = if name.contains("ICC for CMYK") { 3 } else { 2 };
                pairs.into_iter().all(|(a, b)| (a - b).abs() <= tolerance)
            });
        if !is_close {
            problems.push(format!("{name}: {actual_size:?} {actual:?}"));
        }
    }
    assert!(problems.is_empty(), "\n{}", problems.join("\n"));
}

/// Browsers add black to the other inks, and only then use the profile.
#[async_test]
async fn black_ink_makes_the_others_darker() {
    let profile = icc_segment(&cmyk_profile());
    let mut problems = Vec::new();
    for (inks, plain, converted) in [
        ([0, 0, 0, 0], [255, 255, 255], [240, 240, 240]),
        ([0, 0, 0, 77], [178, 178, 178], [192, 165, 155]),
        ([77, 77, 77, 0], [178, 178, 178], [192, 165, 155]),
        ([200, 40, 10, 90], [35, 139, 158], [104, 114, 131]),
        ([20, 60, 120, 180], [69, 57, 39], [140, 77, 44]),
        ([0, 0, 0, 255], [0, 0, 0], [113, 44, 21]),
    ] {
        for (segments, expected) in [(&[][..], plain), (&[profile.clone()][..], converted)] {
            let image = decode(cmyk_jpeg(inks, segments), false).await;
            assert_eq!((image.width, image.height), (8, 8));
            let actual = &image.pixels[..4];
            assert_eq!(image.pixels, actual.repeat(64));
            let is_close = |(a, b): (&u8, u8)| a.abs_diff(b) <= 3;
            if actual[3] != 255 || !actual[..3].iter().zip(expected).all(is_close) {
                problems.push(format!("{inks:?}: {actual:?} instead of {expected:?}"));
            }
        }
    }
    assert!(problems.is_empty(), "\n{}", problems.join("\n"));
}

/// Browsers ignore profiles for other kinds of colors, except those for RGB in gray images.
#[async_test]
async fn unsuitable_color_profiles_are_ignored() {
    let (rgb, gray, cmyk) = (rgb_profile(), gray_profile(), cmyk_profile());
    let mut problems = Vec::new();
    for (name, plain, profiles) in [
        ("photo.jpg", PHOTO.to_vec(), [&gray, &cmyk]),
        ("photo-gray.jpg", GRAY.to_vec(), [&cmyk, &cmyk]),
        ("photo-cmyk.jpg", CMYK.to_vec(), [&rgb, &gray]),
        ("photo.webp", WEBP.to_vec(), [&gray, &cmyk]),
        ("swatch.png", SWATCH.to_vec(), [&gray, &cmyk]),
        ("gray.png", gray_png(&[]), [&cmyk, &cmyk]),
        ("palette.png", palette_png(&[]), [&gray, &cmyk]),
    ] {
        let expected = decode(plain.clone(), false).await;
        for profile in profiles {
            let bytes = match name.split_once('.') {
                Some((_, "jpg")) => jpeg_with(&plain, &[icc_segment(profile)]),
                Some((_, "webp")) => webp_with_icc(&plain, 24, 16, profile),
                _ => png_with(&plain, &[icc_chunk(profile)]),
            };
            if decode(bytes, false).await != expected {
                let kind = String::from_utf8_lossy(&profile[16..20]);
                problems.push(format!("{name} with a profile for {kind}"));
            }
        }
    }
    assert!(problems.is_empty(), "{problems:?}");
}

/// Some encoders name the general format for images first and AVIF only among the others.
#[async_test]
async fn avif_is_recognized_by_each_of_its_brands() {
    let avif = include_bytes!("../../src/assets/platform/tiny.avif");
    let brands = usize::from(avif[3]);
    let with_brand = |old: &[u8], new: &[u8]| {
        let mut bytes = avif.to_vec();
        for brand in bytes[8..brands].as_chunks_mut::<4>().0 {
            if brand == old {
                brand.copy_from_slice(new);
            }
        }
        bytes
    };
    let mut general = avif.to_vec();
    general[8..12].copy_from_slice(b"mif1");
    for bytes in [avif, &general[..], &with_brand(b"avif", b"avis")] {
        assert_eq!(ImageFormat::detect(bytes), Some(ImageFormat::Avif));
        assert_eq!(ImageFormat::detect(&bytes[..11]), None);
    }
    let mut other = with_brand(b"avif", b"heic");
    assert_eq!(ImageFormat::detect(&other), None);
    // Neither the version nor what comes after the list is a brand.
    other[12..16].copy_from_slice(b"avif");
    other[brands..brands + 4].copy_from_slice(b"avif");
    assert_eq!(ImageFormat::detect(&other), None);
    let assets = Assets::new();
    match assets.context().decode_image(general.into(), false).await {
        Ok(image) => assert_eq!((image.width, image.height), (2, 2)),
        // There is no decoder for the desktop.
        Err(error) => assert!(
            cfg!(not(target_arch = "wasm32")) && matches!(error, AssetError::Unsupported(_)),
            "{error}"
        ),
    }
}

#[async_test]
async fn premultiplied_colors_are_kept_as_they_are() {
    for bytes in [SWATCH, SWATCH_WEBP] {
        let image = decode(bytes.to_vec(), true).await;
        let expected: Vec<_> = (0..64).flat_map(|at| swatch(at % 8, at / 8)).collect();
        assert_eq!(image.pixels, expected);
    }
}

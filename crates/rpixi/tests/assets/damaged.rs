//! Files that are cut off, changed or made up. Whatever happens, it has to be an error or an image, soon.
//!
//! RPIXI_FUZZ_ROUNDS asks for more rounds: `RPIXI_FUZZ_ROUNDS=20000 cargo test --release -p rpixi --test assets damaged`

#[cfg(not(target_arch = "wasm32"))]
use pollster::test as async_test;
use rpixi::assets::{AssetError, Assets, ImageData, LoadContext};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as async_test;

use crate::files::{
    adobe_segment, chunk, cmyk_profile, crc32, exif, icc_chunk, icc_segment, jpeg_with,
    jpeg_with_first, png_with, rgb_profile, segment, webp_with_icc,
};
use crate::images::palette_png;

fn images() -> [(&'static str, Vec<u8>); 13] {
    let swatch = include_bytes!("../fixtures/swatch.png");
    let photo = include_bytes!("../fixtures/photo.jpg");
    let cmyk = include_bytes!("../fixtures/photo-cmyk.jpg");
    let progressive = include_bytes!("../fixtures/photo-progressive.jpg");
    let webp = include_bytes!("../fixtures/photo.webp");
    let alpha = include_bytes!("../fixtures/photo-alpha.webp");
    let lossless = include_bytes!("../fixtures/swatch.webp");
    let profile = rgb_profile();
    let orientation = segment(0xe1, &[b"Exif\0\0", &exif(6)[..]].concat());
    [
        ("swatch.png", swatch.to_vec()),
        ("icc.png", png_with(swatch, &[icc_chunk(&profile)])),
        (
            "cicp.png",
            png_with(swatch, &[chunk(b"cICP", &[12, 13, 0, 1])]),
        ),
        ("turned.png", png_with(swatch, &[chunk(b"eXIf", &exif(6))])),
        ("palette.png", palette_png(&[])),
        ("turned.jpg", jpeg_with(photo, &[orientation])),
        ("progressive.jpg", progressive.to_vec()),
        ("rgb.jpg", jpeg_with_first(progressive, &adobe_segment(0))),
        ("icc.jpg", jpeg_with(photo, &[icc_segment(&profile)])),
        ("cmyk.jpg", jpeg_with(cmyk, &[icc_segment(&cmyk_profile())])),
        ("alpha.webp", alpha.to_vec()),
        ("icc.webp", webp_with_icc(webp, 24, 16, &profile)),
        ("lossless.webp", lossless.to_vec()),
    ]
}

async fn decode(context: &LoadContext, bytes: Vec<u8>) -> Result<ImageData, AssetError> {
    let result = context.decode_image(bytes.into(), false).await;
    match &result {
        Ok(image) => {
            let pixels = u64::from(image.width) * u64::from(image.height);
            assert_eq!(image.pixels.len() as u64, pixels * 4);
        }
        Err(error) => assert!(!error.to_string().contains("crashed"), "{error}"),
    }
    result
}

#[async_test]
async fn files_that_are_cut_off_are_errors() {
    let assets = Assets::new();
    let context = assets.context();
    for (name, bytes) in images() {
        // Decoders stop at the last chunk of a PNG file, of which they need the name but not the checksum.
        let needed = if name.ends_with(".png") {
            bytes.len() - 4
        } else {
            bytes.len()
        };
        for length in (0..needed).step_by(if length_matters(name) { 1 } else { 7 }) {
            let result = decode(&context, bytes[..length].to_vec()).await;
            assert!(
                result.is_err(),
                "{name} with {length} of {} bytes",
                bytes.len()
            );
        }
        assert!(decode(&context, bytes).await.is_ok(), "{name}");
    }
}

/// The browser takes longer.
fn length_matters(name: &str) -> bool {
    cfg!(not(target_arch = "wasm32")) || name == "alpha.webp"
}

/// A small generator, so that every run is the same.
pub struct Random(pub u64);

impl Random {
    pub fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 16) as usize % limit
    }
}

/// Checksums hide most damage in PNG files from the code behind them, so they are corrected.
fn correct_checksums(png: &mut [u8]) {
    let mut at = 8;
    while let Some(length) = png.get(at..at + 4) {
        let length = u32::from_be_bytes(length.try_into().unwrap()) as usize;
        let Some(end) = at.checked_add(length).map(|end| end + 8) else {
            return;
        };
        if end + 4 > png.len() {
            return;
        }
        let crc = crc32(&png[at + 4..end]);
        png[end..end + 4].copy_from_slice(&crc.to_be_bytes());
        at = end + 4;
    }
}

#[async_test]
async fn changed_files_are_errors_or_images() {
    let rounds = option_env!("RPIXI_FUZZ_ROUNDS").and_then(|rounds| rounds.parse().ok());
    let rounds = rounds.unwrap_or(if cfg!(target_arch = "wasm32") { 5 } else { 60 });
    let assets = Assets::new();
    let context = assets.context();
    let mut random = Random(0x5eed);
    for (name, bytes) in images() {
        for _ in 0..rounds {
            let mut damaged = bytes.clone();
            for _ in 0..=random.below(4) {
                let at = random.below(damaged.len());
                match random.below(6) {
                    0 => damaged[at] = 0xff,
                    1 => damaged[at] = 0,
                    2 => damaged[at] ^= 1 << random.below(8),
                    3 => {
                        damaged.remove(at);
                    }
                    4 => damaged.insert(at, random.below(256) as u8),
                    _ => damaged[at] = random.below(256) as u8,
                }
            }
            if name.ends_with(".png") {
                correct_checksums(&mut damaged);
            }
            decode(&context, damaged).await.ok();
        }
    }
}

fn image(name: &str) -> Vec<u8> {
    let mut images = images().into_iter();
    images.find(|(known, _)| *known == name).unwrap().1
}

/// Changes bytes of an image at a place.
fn patched(name: &str, patches: &[(usize, &[u8])]) -> Vec<u8> {
    let mut bytes = image(name);
    for (at, patch) in patches {
        bytes[*at..at + patch.len()].copy_from_slice(patch);
    }
    if name.ends_with(".png") {
        correct_checksums(&mut bytes);
    }
    bytes
}

/// Without checks, some of these would ask for terabytes.
#[async_test]
async fn huge_images_are_refused_before_there_is_memory_for_them() {
    let frame = image("icc.jpg")
        .windows(2)
        .position(|marker| marker == [0xff, 0xc0])
        .unwrap();
    let side = |side: u32| side.to_be_bytes();
    let assets = Assets::new();
    let context = assets.context();
    for bytes in [
        patched(
            "swatch.png",
            &[(16, &side(0x7fff_ffff)), (20, &side(0x7fff_ffff))],
        ),
        patched("swatch.png", &[(16, &side(16_385))]),
        patched("swatch.png", &[(16, &side(16_384)), (20, &side(16_384))]),
        patched("icc.jpg", &[(frame + 5, &[0xff; 4])]),
        // 16384 x 16384, one less than the numbers in the header
        patched("lossless.webp", &[(21, &[0xff, 0xff, 0xff, 0x0f])]),
        patched("alpha.webp", &[(24, &[0xff; 6])]),
    ] {
        let result = decode(&context, bytes).await;
        assert!(
            matches!(result, Err(AssetError::TooLarge { .. })),
            "{result:?}"
        );
    }
    for bytes in [
        patched("swatch.png", &[(16, &side(0))]),
        patched("icc.jpg", &[(frame + 7, &[0, 0])]),
    ] {
        assert!(decode(&context, bytes).await.is_err());
    }
}

/// The header is read twice, by us and by the decoder. For the decoder, the small frame is within a segment.
#[async_test]
async fn no_header_hides_the_size_of_an_image() {
    let photo = image("icc.jpg");
    let is_frame = |marker: &[u8]| marker == [0xff, 0xc0];
    let frame = photo.windows(2).position(is_frame).unwrap();
    let small = &photo[frame..frame + 19];
    let mut large = photo[2..].to_vec();
    large[frame - 2 + 5..][..4].copy_from_slice(&[0x40, 0, 0x40, 0]);
    let bytes = [&photo[..2], &[0xff, 0xd0, 0, 21], small, &large].concat();
    let assets = Assets::new();
    let error = decode(&assets.context(), bytes).await.unwrap_err();
    if cfg!(not(target_arch = "wasm32")) {
        assert!(matches!(error, AssetError::TooLarge { .. }), "{error}");
    }
}

#[async_test]
async fn nested_json_does_not_overflow_the_stack() {
    let assets = Assets::new();
    let mut textures = rpixi_core::interface::TextureLibrary::default();
    assets.add_file("deep.json", "[".repeat(1_000_000).into_bytes());
    let loading = assets.load::<rpixi::assets::Asset>("deep.json");
    assert!(assets.complete(&mut textures, loading).await.is_err());
}

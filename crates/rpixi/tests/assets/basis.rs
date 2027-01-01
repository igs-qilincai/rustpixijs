//! Synthetic, solid-color UASTC blocks and containers made entirely in this test.

#[cfg(not(target_arch = "wasm32"))]
use pollster::test as async_test;
use rpixi::assets::{AssetError, AssetLimits, AssetsOptions, TextureOptions, UnresolvedAsset};
use rpixi_core::interface::{
    AlphaMode, AstcBlock, Texture, TextureCompression, TextureContent, TextureFormat,
};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as async_test;

use crate::support::World;

fn checksum(bytes: &[u8]) -> u16 {
    let mut state = 0xffffu16;
    for &b in bytes {
        state ^= u16::from(b) << 8;
        for _ in 0..8 {
            state = if state & 0x8000 == 0 {
                state << 1
            } else {
                (state << 1) ^ 0x1021
            };
        }
    }
    !state
}

fn word(bytes: &mut [u8], at: usize, n: u16) {
    bytes[at..at + 2].copy_from_slice(&n.to_le_bytes());
}

fn put(bytes: &mut [u8], at: usize, n: usize) {
    bytes[at..at + 4].copy_from_slice(&(n as u32).to_le_bytes());
}

fn seal(data: &mut [u8]) {
    let len = data.len() - 77;
    put(data, 8, len);
    let data_sum = checksum(&data[77..]);
    word(data, 12, data_sum);
    let header_sum = checksum(&data[8..77]);
    word(data, 6, header_sum);
}

fn color(i: u32) -> [u8; 4] {
    (0x8032_1172_u32.wrapping_add(i.wrapping_mul(0x165d_3a19))).to_le_bytes()
}

fn blocks(w: u32, h: u32, level: u32) -> Vec<u8> {
    let mut bytes = Vec::new();
    for block in 0..w.div_ceil(4) * h.div_ceil(4) {
        // UASTC mode 8, RGBA, all encoder hints left at zero.
        let rgba = u32::from_le_bytes(color(block + level));
        let solid = 0x17 | (u128::from(rgba) << 5);
        bytes.extend(solid.to_le_bytes());
    }
    bytes
}

fn basis(mut w: u32, mut h: u32, count: u8) -> Vec<u8> {
    let mut data = vec![0; 77 + 23 * usize::from(count)];
    data[..6].copy_from_slice(b"sB\x13\0M\0");
    data[14] = count;
    data[17] = 1;
    data[20] = 1;
    data[21] = 0x14;
    put(&mut data, 65, 77);
    for level in 0..count {
        let at = 77 + 23 * usize::from(level);
        let raw = blocks(w, h, u32::from(level));
        let pos = data.len();
        data[at + 3] = level;
        data[at + 4] = 1;
        word(&mut data, at + 5, w as u16);
        word(&mut data, at + 7, h as u16);
        word(&mut data, at + 9, w.div_ceil(4) as u16);
        word(&mut data, at + 11, h.div_ceil(4) as u16);
        put(&mut data, at + 13, pos);
        put(&mut data, at + 17, raw.len());
        word(&mut data, at + 21, checksum(&raw));
        data.extend(raw);
        w = (w / 2).max(1);
        h = (h / 2).max(1);
    }
    seal(&mut data);
    data
}

async fn ready(supported: &[TextureCompression]) -> World {
    let mut world = World::new();
    world.assets.set_texture_compressions(supported);
    world.init(AssetsOptions::default()).await.unwrap();
    world
}

fn levels<'a>(world: &'a World, texture: &Texture) -> &'a [Vec<u8>] {
    let TextureContent::Pixels(levels) = world.textures.get(texture.source()).unwrap().content()
    else {
        panic!("missing pixels")
    };
    levels
}

#[async_test]
async fn uastc_chooses_the_best_available_blocks_and_keeps_the_logical_size() {
    use TextureCompression::{Astc, Bc, Etc2};
    let astc = TextureFormat::Astc {
        block: AstcBlock::B4x4,
        srgb: false,
    };
    for (known, expected) in [
        (&[Etc2, Astc, Bc][..], TextureFormat::Bc7RgbaUnorm),
        (&[Etc2, Astc], astc),
        (&[Etc2], TextureFormat::Etc2Rgba8Unorm),
        (&[], TextureFormat::Rgba8Unorm),
    ] {
        let mut w = ready(known).await;
        let name = "logo@2x.basis";
        w.site.add(name, basis(9, 7, 4));
        w.assets.add(("logo", ["logo.png", name]));
        let texture: Texture = w.load("logo").await;
        let descriptor = w.describe(&texture);
        assert_eq!(descriptor.format, expected);
        assert_eq!(descriptor.alpha_mode, AlphaMode::Straight);
        assert_eq!(descriptor.mip_level_count, 4);
        assert!(!descriptor.generate_mipmaps);
        assert_eq!(w.size(&texture), (4.5, 3.5));
        let pixels = levels(&w, &texture);
        if expected == TextureFormat::Rgba8Unorm {
            assert_eq!((descriptor.width, descriptor.height), (9, 7));
            for (i, (width, height)) in [(9, 7), (4, 3), (2, 1), (1, 1)].into_iter().enumerate() {
                let mut colors = Vec::new();
                for y in 0..height {
                    for x in 0..width {
                        colors.extend(color(i as u32 + x / 4 + y / 4 * u32::div_ceil(width, 4)));
                    }
                }
                assert_eq!(pixels[i], colors);
            }
        } else {
            assert_eq!((descriptor.width, descriptor.height), (12, 8));
            assert_eq!(
                pixels.iter().map(Vec::len).collect::<Vec<_>>(),
                [96, 32, 16, 16]
            );
            assert_eq!(pixels[1][..16], pixels[1][16..]);
            assert_ne!(pixels[0][..16], pixels[0][16..32]);
            for (i, level) in pixels.iter().enumerate() {
                let rgba = color(i as u32);
                match expected {
                    TextureFormat::Astc { .. } => {
                        assert_eq!(
                            &level[8..16],
                            rgba.map(|channel| [channel; 2]).as_flattened()
                        )
                    }
                    TextureFormat::Etc2Rgba8Unorm => assert_eq!(level[0], rgba[3]),
                    TextureFormat::Bc7RgbaUnorm => assert_eq!(level[0] & 0x7f, 0x40),
                    _ => unreachable!(),
                }
            }
        }
        w.unload("logo").await;
        assert!(w.textures.is_empty());
    }
}

#[async_test]
async fn explicit_parser_options_and_a_new_target_on_reload() {
    let mut w = ready(&[TextureCompression::Bc]).await;
    let name = "pixels.bin";
    w.site.add(name, basis(4, 4, 1));
    let options = TextureOptions::default().with_alpha_mode(AlphaMode::Premultiplied);
    let file = UnresolvedAsset::new(name)
        .with_data(options)
        .with_parser("loadBasis");
    let texture: Texture = w.load(file).await;
    assert_eq!(w.describe(&texture).format, TextureFormat::Bc7RgbaUnorm);
    assert_eq!(w.describe(&texture).alpha_mode, AlphaMode::Premultiplied);
    w.assets.set_texture_compressions(&[]);
    w.unload(name).await;
    let texture: Texture = w.load(name).await;
    assert_eq!(levels(&w, &texture)[0], color(0).repeat(16));
}

async fn reject(w: &mut World, bytes: Vec<u8>) -> AssetError {
    let name = "bad.basis";
    w.site.add(name, bytes);
    let err = w.try_load::<Texture>(name).await.unwrap_err();
    assert!(!w.assets.has(name));
    assert!(w.textures.is_empty());
    err.cause().clone()
}

#[async_test]
async fn damaged_files_are_rejected_before_upload_and_can_be_retried() {
    let mut w = ready(&[]).await;
    let good = basis(8, 4, 2);
    for at in 0..good.len() {
        reject(&mut w, good[..at].to_vec()).await;
    }
    for at in 0..good.len() {
        let mut bad = good.clone();
        bad[at] ^= 0x80;
        reject(&mut w, bad).await;
    }
    // Correct outer checksums must never allow malformed directories,
    // inconsistent block dimensions, overlap or truncated levels.
    for (at, value) in [
        (14, 0),
        (14, 17),
        (17, 2),
        (20, 2),
        (21, 8),
        (23, 1),
        (39, 1),
        (69, 1),
        (65, 0),
        (65, u32::MAX),
        (77, 1),
        (80, 1),
        (81, 2),
        (82, 0),
        (84, 0),
        (86, 0),
        (88, 0),
        (90, 77),
        (90, u32::MAX),
        (94, 1),
        (98, 0),
        (113, 123),
        (117, 15),
    ] {
        let mut bad = good.clone();
        put(&mut bad, at, value as usize);
        seal(&mut bad);
        reject(&mut w, bad).await;
    }
    let mut bad = good.clone();
    bad.push(0);
    seal(&mut bad);
    reject(&mut w, bad).await;
    let mut bad = good.clone();
    bad[123] = 0x45;
    let sum = checksum(&bad[123..155]);
    word(&mut bad, 98, sum);
    seal(&mut bad);
    assert!(reject(&mut w, bad).await.to_string().contains("block 0"));
    w.assets.set_limits(AssetLimits {
        image_pixels: 31,
        ..Default::default()
    });
    assert!(matches!(
        reject(&mut w, good.clone()).await,
        AssetError::TooLarge { .. }
    ));
    w.assets.set_limits(AssetLimits::default());
    w.site.add("bad.basis", good);
    let texture: Texture = w.load("bad.basis").await;
    assert_eq!(w.size(&texture), (8., 4.));
}

fn ktx2(w: u32, h: u32, count: u32, premultiplied: bool) -> Vec<u8> {
    let dfd = 80 + count as usize * 24;
    let mut data = vec![0; (dfd + 44).next_multiple_of(16)];
    data[..12].copy_from_slice(b"\xabKTX 20\xbb\r\n\x1a\n");
    for (at, n) in [
        (16, 1),
        (20, w as usize),
        (24, h as usize),
        (36, 1),
        (40, count as usize),
        (48, dfd),
        (52, 44),
        (dfd, 44),
        (dfd + 20, 16),
        (dfd + 40, u32::MAX as usize),
    ] {
        put(&mut data, at, n);
    }
    word(&mut data, dfd + 8, 2);
    word(&mut data, dfd + 10, 40);
    data[dfd + 12..dfd + 18].copy_from_slice(&[166, 1, 2, u8::from(premultiplied), 3, 3]);
    data[dfd + 30..dfd + 32].copy_from_slice(&[127, 3]);
    for level in (0..count).rev() {
        let at = 80 + level as usize * 24;
        let raw = blocks((w >> level).max(1), (h >> level).max(1), level);
        let pos = data.len();
        put(&mut data, at, pos);
        put(&mut data, at + 8, raw.len());
        put(&mut data, at + 16, raw.len());
        data.extend(raw);
    }
    data
}

#[async_test]
async fn ktx2_uastc_preserves_channels_and_reverse_storage_order() {
    use TextureCompression::{Astc, Bc, Etc2};
    for supported in [&[Bc][..], &[Astc], &[Etc2], &[]] {
        let mut w = ready(supported).await;
        w.site.add("source.basis", basis(9, 7, 4));
        let reference: Texture = w.load("source.basis").await;
        let expected = levels(&w, &reference).to_vec();
        for (premultiplied, mode) in [
            (false, AlphaMode::Straight),
            (true, AlphaMode::Premultiplied),
        ] {
            let name = "image@2x.ktx2";
            w.site.add(name, ktx2(9, 7, 4, premultiplied));
            let texture: Texture = w.load(name).await;
            assert_eq!(w.size(&texture), (4.5, 3.5));
            let descriptor = w.describe(&texture);
            assert_eq!(descriptor.alpha_mode, mode);
            assert_eq!(descriptor.mip_level_count, 4);
            assert_eq!(descriptor.format, w.describe(&reference).format);
            assert_eq!(levels(&w, &texture), expected);
            w.unload(name).await;
        }
    }
}

#[async_test]
async fn ktx2_uastc_checks_the_descriptor_and_every_level_before_transcoding() {
    let mut w = ready(&[]).await;
    let name = "image.ktx2";
    let good = ktx2(8, 4, 2, false);
    let dfd = 128;
    let mut cases = vec![];
    for at in 0..good.len() {
        cases.push(good[..at].to_vec());
    }
    for (at, value) in [
        (16, 2),
        (20, u32::MAX),
        (24, 0),
        (28, 1),
        (32, 1),
        (40, 0),
        (44, 1),
        (44, 2),
        (48, 80),
        (52, 28),
        (64, 128),
        (80, 176),
        (84, 1),
        (88, 16),
        (96, 16),
        (104, 128),
        (112, 15),
        (120, 15),
        (dfd, 28),
        (dfd + 4, 1),
        (dfd + 8, 2),
        (dfd + 12, 163),
        (dfd + 14, 0),
        (dfd + 16, 0),
        (dfd + 20, 32),
        (dfd + 28, 1),
        (dfd + 30, 0x027f),
        (dfd + 40, 0),
    ] {
        let mut bad = good.clone();
        put(&mut bad, at, value as usize);
        cases.push(bad);
    }
    let mut shifted = good.clone();
    shifted.push(0);
    put(&mut shifted, 80, 193);
    cases.push(shifted);
    let mut block = good.clone();
    block[176] = 0x45;
    cases.push(block);
    for bad in cases {
        w.site.add(name, bad);
        w.try_load::<Texture>(name).await.unwrap_err();
        assert!(!w.assets.has(name));
        assert!(w.textures.is_empty());
    }
    w.site.add(name, good);
    let texture: Texture = w.load(name).await;
    assert_eq!(levels(&w, &texture)[1], color(1).repeat(8));
}

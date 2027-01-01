//! Hand-built BasisLZ streams. The two gray endpoints give RGB 124 and
//! alpha 157 with selector zero. No external files or encoders required.

use super::*;

#[derive(Default)]
struct Bits {
    next: usize,
    data: Vec<u8>,
}

impl Bits {
    fn write(&mut self, n: usize, value: usize) {
        for i in 0..n {
            if self.next.is_multiple_of(8) {
                self.data.push(0)
            }
            self.data[self.next / 8] |= (((value >> i) & 1) as u8) << (self.next % 8);
            self.next += 1;
        }
    }

    // Canonical, one-bit codes. Encode the code length alphabet
    // itself with just 0 ("absent") and 1 ("present").
    fn model(&mut self, values: &[usize]) {
        let count = values.iter().max().unwrap() + 1;
        self.write(14, count);
        self.write(5, 19);
        for slot in 0..19 {
            self.write(3, usize::from(matches!(slot, 4 | 18)))
        }
        for i in 0..count {
            self.write(1, usize::from(values.contains(&i)))
        }
    }
}

fn palettes(runs: bool) -> [Vec<u8>; 3] {
    let mut colors = Bits::default();
    for _ in 0..3 {
        colors.model(&[0, 4])
    }
    colors.model(&[0]);
    colors.write(1, 1); // grayscale
    colors.write(2, 0); // intensity 0, gray 16
    colors.write(2, 2); // intensity 0, gray 20

    let mut tables = Bits::default();
    tables.model(if runs { &[3, 256] } else { &[3] });
    tables.model(&[0, 1]);
    tables.model(if runs { &[65] } else { &[0] });
    tables.model(if runs { &[63] } else { &[0] });
    tables.write(13, 64);
    [colors.data, vec![4, 0, 0, 0, 0], tables.data]
}

fn stream(opacity: bool, runs: bool) -> Vec<u8> {
    let mut bits = Bits::default();
    bits.write(1, 0); // explicit endpoint followed by a copy from the left
    bits.write(1, usize::from(opacity));
    bits.write(1, 0); // selector zero or repeat the first history entry
    if runs {
        bits.write(1, 0);
        bits.write(8, 5); // selector run of eight
        bits.write(1, 1);
        bits.write(5, 0); // repeat the same predictor for the last three tiles
        bits.write(3, 0); // no change in endpoints
    }
    bits.data
}

fn image(alpha: bool, count: usize, runs: bool) -> Vec<u8> {
    let planes = 1 + usize::from(alpha);
    let mut file = vec![0; 77 + 23 * planes * count];
    file[..6].copy_from_slice(b"sB\x13\0M\0");
    file[14] = (planes * count) as u8;
    file[17] = 1;
    file[21] = if alpha { 0x15 } else { 0x11 };
    put(&mut file, 65, 77);
    word(&mut file, 39, 2);
    word(&mut file, 48, 1);
    for (at, section) in [41, 50, 57].into_iter().zip(palettes(runs)) {
        let offset = file.len();
        put(&mut file, at, offset);
        let length = (section.len() as u32).to_le_bytes();
        let n = if at == 57 { 4 } else { 3 };
        file[at + 4..at + 4 + n].copy_from_slice(&length[..n]);
        file.extend(section);
    }
    for i in 0..planes * count {
        let (level, plane) = (i / planes, i % planes);
        let width = ((if runs { 32u16 } else { 8 }) >> level).max(1);
        let height = (4u16 >> level).max(1);
        let at = 77 + i * 23;
        file[at + 3] = level as u8;
        file[at + 4] = plane as u8;
        for (j, n) in [width, height, width.div_ceil(4), 1]
            .into_iter()
            .enumerate()
        {
            word(&mut file, at + 5 + 2 * j, n);
        }
        let bytes = stream(plane == 1, runs);
        let offset = file.len();
        put(&mut file, at + 13, offset);
        put(&mut file, at + 17, bytes.len());
        let v = if plane == 1 { 160 } else { 128 };
        let etc1 = [v, v, v, 2, 255, 255, 255, 255].repeat(usize::from(width.div_ceil(4)));
        word(&mut file, at + 21, checksum(&etc1));
        file.extend(bytes);
    }
    seal(&mut file);
    file
}

fn at(file: &[u8], offset: usize) -> usize {
    u32::from_le_bytes(file[offset..offset + 4].try_into().unwrap()) as usize
}

async fn check(name: &str, bytes: &[u8], alpha: bool) {
    use TextureCompression::{Astc, Bc, Etc2};
    let a = if alpha { 157 } else { 255 };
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
        w.site.add(name, bytes.to_vec());
        let texture: Texture = w.load(name).await;
        let descriptor = w.describe(&texture);
        assert_eq!(descriptor.format, expected);
        assert_eq!(descriptor.alpha_mode, AlphaMode::Straight);
        assert_eq!(descriptor.mip_level_count, 3);
        assert_eq!(w.size(&texture), (8., 4.));
        for (i, level) in levels(&w, &texture).iter().enumerate() {
            // Independently verified against the PixiJS 8.24.0 worker
            // codecs for these synthetic colors.
            let blocks = if i == 0 { 2 } else { 1 };
            let expected = match expected {
                TextureFormat::Rgba8Unorm => [124, 124, 124, a].repeat(32 >> (2 * i)),
                TextureFormat::Astc { .. } => [
                    252, 253, 255, 255, 255, 255, 255, 255, 124, 124, 124, 124, 124, 124, a, a,
                ]
                .repeat(blocks),
                TextureFormat::Etc2Rgba8Unorm => [
                    a, 29, 146, 73, 36, 146, 73, 36, 128, 128, 128, 3, 255, 255, 255, 255,
                ]
                .repeat(blocks),
                TextureFormat::Bc7RgbaUnorm => {
                    let [lo, hi, k] = if alpha {
                        [119, 118, 174]
                    } else {
                        [255, 255, 175]
                    };
                    [
                        32, 158, 191, 231, 239, 249, lo, hi, k, 170, 170, 170, 0, 0, 0, 0,
                    ]
                    .repeat(blocks)
                }
                _ => unreachable!(),
            };
            assert_eq!(*level, expected);
        }
        w.unload(name).await;
        assert!(w.textures.is_empty());
    }
}

#[async_test]
async fn colors_and_alpha_are_paired_at_every_mip_level() {
    for alpha in [false, true] {
        check("panel.basis", &image(alpha, 3, false), alpha).await;
    }
}

#[async_test]
async fn variable_length_runs_are_bounded_by_the_number_of_tiles_and_blocks() {
    let mut w = ready(&[]).await;
    let valid = image(true, 1, true);
    let start = at(&valid, 90);
    for (byte, mask) in [(0, 0x20), (1, 0x20), (1, 0x08), (1, 0xc0)] {
        let mut bad = valid.clone();
        bad[start + byte] |= mask;
        seal(&mut bad);
        reject(&mut w, bad).await;
    }
    w.site.add("bad.basis", valid);
    let texture: Texture = w.load("bad.basis").await;
    assert_eq!(levels(&w, &texture)[0], [124, 124, 124, 157].repeat(32 * 4));
}

#[async_test]
async fn invalid_palettes_streams_and_slice_checksums_do_not_survive_resealing() {
    let mut w = ready(&[]).await;
    let good = image(true, 2, false);
    let first = at(&good, 90);
    for (i, value) in [
        (14, 3),
        (21, 17),
        (39, 0),
        (40, 65),
        (41, 0),
        (48, 0),
        (49, 65),
        (50, 0),
        (57, 0),
        (61, 0),
        (81, 1),
        (104, 0),
        (98, 0),
        (121, 0),
        (at(&good, 41), 0xff),
        (at(&good, 50), 1),
        (at(&good, 57), 0xff),
        (first, 2),
        (first + 1, 0),
        (first + 2, 1),
    ] {
        let mut bad = good.clone();
        assert_ne!(bad[i], value);
        bad[i] = value;
        seal(&mut bad);
        reject(&mut w, bad).await;
    }
    let mut extra = good.clone();
    extra.push(0);
    put(&mut extra, 77 + 3 * 23 + 17, 2);
    seal(&mut extra);
    reject(&mut w, extra).await;
}

// KTX2 holds the same encoded palettes and slices as the Basis file above.
// Its level directory starts at offset 80 and each level is stored in
// reverse order. Global data records use logical mip order.
fn ktx(alpha: bool) -> Vec<u8> {
    let planes = 1 + usize::from(alpha);
    let dfd = 80 + 24 * 3;
    let size = 28 + 16 * planes;
    let global = (dfd + size).next_multiple_of(8);
    let mut file = vec![0; global + 20 + 3 * 20];
    file[..12].copy_from_slice(b"\xabKTX 20\xbb\r\n\x1a\n");
    for (offset, n) in [
        (16, 1),
        (20, 8),
        (24, 4),
        (36, 1),
        (40, 3),
        (44, 1),
        (48, dfd),
        (52, size),
        (64, global),
        (dfd, size),
    ] {
        put(&mut file, offset, n);
    }
    word(&mut file, dfd + 8, 2);
    word(&mut file, dfd + 10, (size - 4) as u16);
    file[dfd + 12..dfd + 18].copy_from_slice(&[163, 1, 2, 0, 3, 3]);
    for plane in 0..planes {
        file[dfd + 20 + plane] = 8;
        let sample = dfd + 28 + 16 * plane;
        file[sample..sample + 4].copy_from_slice(if plane == 0 {
            &[0, 0, 63, 0]
        } else {
            &[64, 0, 63, 15]
        });
        file[sample + 12..sample + 16].fill(255);
    }
    word(&mut file, global, 2);
    word(&mut file, global + 2, 1);
    for (i, section) in palettes(false).into_iter().enumerate() {
        put(&mut file, global + 4 + i * 4, section.len());
        file.extend(section);
    }
    let length = file.len() - global;
    put(&mut file, 72, length);
    for level in (0..3).rev() {
        let pos = file.len();
        let record = global + 20 + level * 20;
        put(&mut file, record + 8, 1);
        if alpha {
            put(&mut file, record + 12, 1);
            put(&mut file, record + 16, 1);
        }
        put(&mut file, 80 + 24 * level, pos);
        put(&mut file, 88 + 24 * level, planes);
        file.extend(stream(false, false));
        if alpha {
            file.extend(stream(true, false));
        }
    }
    file
}

#[async_test]
async fn ktx2_basislz_accepts_color_gray_and_older_zero_plane_sizes() {
    for alpha in [false, true] {
        let mut data = ktx(alpha);
        let dfd = at(&data, 48);
        check("color.ktx2", &data, alpha).await;
        data[dfd + 20..dfd + 28].fill(0);
        check("old.ktx2", &data, alpha).await;
        // In a two-component file, RRR and GGG occupy RGB and alpha.
        data[dfd + 31] = 3;
        if alpha {
            data[dfd + 47] = 4;
        }
        check("gray.ktx2", &data, alpha).await;

        // One key/value pair followed by the four bytes of alignment
        // already present in this file. Move the palettes and levels.
        let kvd = dfd + at(&data, 52);
        data.splice(kvd..kvd, [4, 0, 0, 0, b'a', 0, b'b', 0]);
        put(&mut data, 56, kvd);
        put(&mut data, 60, 8);
        for field in [64, 80, 104, 128] {
            let shifted = at(&data, field) + 8;
            put(&mut data, field, shifted);
        }
        check("metadata.ktx2", &data, alpha).await;
    }
}

#[async_test]
async fn ktx2_basislz_rejects_bad_tables_and_overlapping_or_missing_planes() {
    let good = ktx(true);
    let dfd = at(&good, 48);
    let global = at(&good, 64);
    let rgb = at(&good, 80);
    let s = global + 20;
    let mut cases = Vec::new();
    for i in 0..good.len() {
        cases.push(good[..i].to_vec());
    }
    let max = u32::MAX as usize;
    for (index, n) in [
        (16, 0),
        (28, 1),
        (32, 1),
        (44, 0),
        (44, 2),
        (48, 80),
        (52, 44),
        (52, 59),
        (64, global - 1),
        (64, dfd),
        (68, 1),
        (72, 79),
        (72, at(&good, 72) + 1),
        (76, 1),
        (80, global),
        (80, at(&good, 104)),
        (88, 1),
        (92, 1),
        (96, 2),
        (104, rgb),
        (112, max),
        (128, 0),
        (dfd, 44),
        (dfd + 4, 1),
        (dfd + 8, 2),
        (dfd + 12, 166),
        (dfd + 16, 0),
        (dfd + 20, 8),
        (dfd + 24, 1),
        (dfd + 28, 0x033f0000),
        (dfd + 44, 0x0f3f0000),
        (dfd + 48, 1),
        (dfd + 56, 0),
        (global, 0),
        (global + 4, max),
        (global + 8, 0),
        (global + 12, 0),
        (global + 16, 1),
        (s, 2),
        (s + 4, 1),
        (s + 8, 0),
        (s + 8, max),
        (s + 12, 0),
        (s + 12, max),
        (s + 16, 0),
        (s + 16, max),
        (s + 36, 2),
        (s + 56, 0),
        (global + 80, max),
    ] {
        let mut bad = good.clone();
        assert_ne!(at(&good, index), n);
        put(&mut bad, index, n);
        cases.push(bad);
    }
    let mut extra = good.clone();
    extra.push(0);
    cases.push(extra);
    let mut misplaced = good.clone();
    misplaced.insert(global + at(&good, 72), 0);
    for field in [80, 104, 128] {
        put(&mut misplaced, field, at(&good, field) + 1);
    }
    cases.push(misplaced);
    let mut plain = ktx(false);
    let record = at(&plain, 64) + 20;
    put(&mut plain, record + 12, 1);
    cases.push(plain);
    let name = "image.ktx2";
    let mut w = ready(&[]).await;
    for bad in cases {
        w.site.add(name, bad);
        w.try_load::<Texture>(name).await.unwrap_err();
        assert!(!w.assets.has(name));
        assert!(w.textures.is_empty());
    }
    let mut retry = good;
    retry[dfd + 15] = 1;
    w.site.add(name, retry);
    let texture: Texture = w.load(name).await;
    assert_eq!(w.describe(&texture).alpha_mode, AlphaMode::Premultiplied);
}

#[cfg(any(target_os = "macos", target_arch = "wasm32"))]
async fn draw(backends: rpixi_render::wgpu::Backends) {
    use rpixi_core::interface::{CaptureOptions, FrameInput, Renderer};
    use rpixi_core::scene::{Scene, Sprite};
    use rpixi_render::{RendererOptions, WgpuRenderer, gpu::GpuOptions};
    let mut renderer = WgpuRenderer::new(RendererOptions {
        gpu: GpuOptions {
            backends,
            ..GpuOptions::default()
        },
        ..RendererOptions::default()
    })
    .await
    .unwrap();
    // Draw the translucent asset once per supported family, and once
    // with the uncompressed fallback even on a fully capable device.
    let supported = renderer.info().texture_compressions.clone();
    for family in supported.into_iter().map(Some).chain([None]) {
        for (name, bytes) in [
            ("tile.basis", image(true, 3, false)),
            ("tile.ktx2", ktx(true)),
        ] {
            let mut w = ready(family.as_slice()).await;
            w.site.add(name, bytes);
            let texture: Texture = w.load(name).await;
            assert_eq!(w.describe(&texture).format.compression(), family);
            let mut scene = Scene::new();
            std::mem::swap(&mut w.textures, &mut scene.textures);
            let root = scene.create(Sprite::new(texture));
            let update = scene.update(&FrameInput {
                root,
                resolution: 1.,
                delta_ms: 0.,
            });
            assert!(update.errors.is_empty(), "{:?}", update.errors);
            let options = CaptureOptions {
                width: 8,
                height: 4,
                clear: [0.; 4],
                transform: None,
                antialias: false,
                timeout: std::time::Duration::from_secs(20),
            };
            let result = renderer
                .capture(&mut scene.render_frame().unwrap(), &options)
                .await
                .unwrap();
            assert_eq!(result.pixels.len(), 128);
            for pixel in result.pixels.as_chunks::<4>().0 {
                // At the target, 124 with alpha 157 gives 76 after
                // multiplication. Check that stored value before also
                // checking the straight-alpha result of readback.
                let [r, g, b, a] = *pixel;
                let premultiplied =
                    [r, g, b].map(|v| ((u16::from(v) * u16::from(a) + 127) / 255) as u8);
                assert!(a.abs_diff(157) <= 1, "{family:?}: {pixel:?}");
                for value in premultiplied {
                    assert!(value.abs_diff(76) <= 1, "{family:?}: {pixel:?}");
                }
                // Dividing by alpha on readback rounds a second time.
                for value in [r, g, b] {
                    assert!(value.abs_diff(124) <= 2, "{family:?}: {pixel:?}");
                }
            }
            assert!(renderer.gpu().take_errors().is_empty());
            std::mem::swap(&mut w.textures, &mut scene.textures);
            w.unload(name).await;
            assert!(w.textures.is_empty());
        }
    }
}

#[cfg(target_os = "macos")]
#[async_test]
async fn gpu_metal_draws_compressed_and_rgba() {
    draw(rpixi_render::wgpu::Backends::METAL).await;
}

#[cfg(all(target_arch = "wasm32", feature = "webgpu"))]
#[async_test]
async fn gpu_webgpu_draws_compressed_and_rgba() {
    draw(rpixi_render::wgpu::Backends::BROWSER_WEBGPU).await;
}

#[cfg(all(target_arch = "wasm32", feature = "webgl"))]
#[async_test]
async fn gpu_webgl2_draws_compressed_and_rgba() {
    draw(rpixi_render::wgpu::Backends::GL).await;
}

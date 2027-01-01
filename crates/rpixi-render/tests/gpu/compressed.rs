//! Textures whose blocks the GPU decodes. All blocks here have a single color, which is simple to encode by hand.

use rpixi_core::interface::{
    AlphaMode, AstcBlock, ElementDesc, Renderer, TextureCompression, TextureDescriptor,
    TextureFormat, TextureId, TextureRegion, TextureShape,
};
use rpixi_render::RendererOptions;
use rpixi_render::wgpu::{Backends, Features};

use crate::harness::*;
use crate::loss::Device;

/// Writes numbers bit by bit, beginning with the lowest.
#[derive(Default)]
struct Bits {
    value: u128,
    length: u32,
}

impl Bits {
    fn push(mut self, value: u32, length: u32) -> Self {
        self.value |= u128::from(value) << self.length;
        self.length += length;
        self
    }

    fn bytes(self) -> Vec<u8> {
        self.value.to_le_bytes().to_vec()
    }
}

/// BC1, or the color of BC2 and BC3: two equal colors of 5, 6 and 5 bits, the first of which all pixels use.
fn bc1([r, g, b, _]: [u8; 4]) -> Vec<u8> {
    let [r, g, b] = [r, g, b].map(u16::from);
    let color = (r >> 3) << 11 | (g >> 2) << 5 | b >> 3;
    [color.to_le_bytes(), color.to_le_bytes(), [0; 2], [0; 2]].concat()
}

/// BC4, or the alpha of BC3: two equal values.
fn bc4(value: u8) -> Vec<u8> {
    vec![value, value, 0, 0, 0, 0, 0, 0]
}

/// Mode 6, with two equal colors of 7 bits and a shared lowest one.
fn bc7(color: [u8; 4]) -> Vec<u8> {
    let bits = Bits::default().push(1 << 6, 7);
    let bits = color.iter().fold(bits, |bits, channel| {
        let high = u32::from(channel >> 1);
        bits.push(high, 7).push(high, 7)
    });
    let lowest = u32::from(color[0] & 1);
    bits.push(lowest, 1).push(lowest, 1).bytes()
}

/// Mode 11, with two equal colors of 10 bits. 0 stays 0, and 462 is about 0.5.
fn bc6h(color: [u32; 3], is_signed: bool) -> Vec<u8> {
    let bits = Bits::default().push(3, 5);
    let colors = [color, color];
    let colors = colors.as_flattened().iter();
    // The sign takes a bit, so there is one less for the rest.
    let shift = u32::from(is_signed);
    colors
        .fold(bits, |bits, channel| bits.push(channel >> shift, 10))
        .bytes()
}

/// ETC2 with 5 bits per channel and no difference between the halves. Everything is brighter by 2, and `[base]` takes
/// that into account.
fn etc2([r, g, b, _]: [u8; 4]) -> Vec<u8> {
    vec![r & 0xf8, g & 0xf8, b & 0xf8, 2, 0, 0, 0, 0]
}

/// The alpha of ETC2, or one channel of EAC. Without a multiplier, this is the base value.
fn eac(value: u8) -> Vec<u8> {
    vec![value, 0, 0, 0, 0, 0, 0, 0]
}

/// A block that is a single color by definition.
fn astc(color: [u8; 4]) -> Vec<u8> {
    let mut block = vec![0xfc, 0xfd, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff];
    block.extend(color.iter().flat_map(|channel| [*channel; 2]));
    block
}

/// The color that five bits and the modifier of `etc2` make of a channel.
fn etc2_channel(value: u8) -> u8 {
    let high = value & 0xf8;
    (high | high >> 5).saturating_add(2)
}

fn rgb565([r, g, b, a]: [u8; 4]) -> [u8; 4] {
    let (r, g, b) = (r & 0xf8, g & 0xfc, b & 0xf8);
    [r | r >> 5, g | g >> 6, b | b >> 5, a]
}

/// What sampling does to encoded colors.
fn linear([r, g, b, a]: [u8; 4]) -> [u8; 4] {
    let decode = |channel: u8| {
        let value = f32::from(channel) / 255.0;
        let value = if value <= 0.04045 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        };
        (value * 255.0).round() as u8
    };
    [decode(r), decode(g), decode(b), a]
}

/// A block in a color, and how it looks. `None` for formats without an encoder.
fn block(format: TextureFormat, color: [u8; 4]) -> (Vec<u8>, [u8; 4]) {
    use TextureFormat as F;
    let [r, g, b, a] = color;
    let opaque = [r, g, b, 255];
    let signed = |value: u8| (value / 2).max(1);
    match format {
        F::Bc1RgbaUnorm => (bc1(color), rgb565(opaque)),
        F::Bc1RgbaUnormSrgb => (bc1(color), linear(rgb565(opaque))),
        F::Bc2RgbaUnorm | F::Bc2RgbaUnormSrgb => {
            let alpha = a >> 4;
            let bytes = [vec![alpha << 4 | alpha; 8], bc1(color)].concat();
            let shown = rgb565([r, g, b, alpha * 17]);
            let is_srgb = format == F::Bc2RgbaUnormSrgb;
            (bytes, if is_srgb { linear(shown) } else { shown })
        }
        F::Bc3RgbaUnorm => ([bc4(a), bc1(color)].concat(), rgb565(color)),
        F::Bc3RgbaUnormSrgb => ([bc4(a), bc1(color)].concat(), linear(rgb565(color))),
        F::Bc4RUnorm => (bc4(r), [r, 0, 0, 255]),
        F::Bc4RSnorm => (bc4(signed(r)), [r, 0, 0, 255]),
        F::Bc5RgUnorm => ([bc4(r), bc4(g)].concat(), [r, g, 0, 255]),
        F::Bc5RgSnorm => ([bc4(signed(r)), bc4(signed(g))].concat(), [r, g, 0, 255]),
        F::Bc6hRgbUfloat | F::Bc6hRgbFloat => {
            // Anything but black is one half here.
            let channels = [r, g, b].map(|channel| if channel == 0 { 0 } else { 462 });
            let shown = channels.map(|channel| if channel == 0 { 0 } else { 128 });
            let [r, g, b] = shown;
            (bc6h(channels, format == F::Bc6hRgbFloat), [r, g, b, 255])
        }
        F::Bc7RgbaUnorm => (bc7(color), color),
        F::Bc7RgbaUnormSrgb => (bc7(color), linear(color)),
        F::Etc2Rgb8Unorm | F::Etc2Rgb8A1Unorm => {
            let [r, g, b] = [r, g, b].map(etc2_channel);
            (etc2(color), [r, g, b, 255])
        }
        F::Etc2Rgb8UnormSrgb | F::Etc2Rgb8A1UnormSrgb => {
            let [r, g, b] = [r, g, b].map(etc2_channel);
            (etc2(color), linear([r, g, b, 255]))
        }
        F::Etc2Rgba8Unorm | F::Etc2Rgba8UnormSrgb => {
            let [r, g, b] = [r, g, b].map(etc2_channel);
            let shown = [r, g, b, a];
            let is_srgb = format == F::Etc2Rgba8UnormSrgb;
            let shown = if is_srgb { linear(shown) } else { shown };
            ([eac(a), etc2(color)].concat(), shown)
        }
        F::EacR11Unorm => (eac(r), [r, 0, 0, 255]),
        F::EacR11Snorm => (eac(signed(r)), [r, 0, 0, 255]),
        F::EacRg11Unorm => ([eac(r), eac(g)].concat(), [r, g, 0, 255]),
        F::EacRg11Snorm => ([eac(signed(r)), eac(signed(g))].concat(), [r, g, 0, 255]),
        F::Astc { srgb: false, .. } => (astc(color), color),
        F::Astc { srgb: true, .. } => (astc(color), linear(color)),
        _ => panic!("{format:?} is not compressed"),
    }
}

fn formats() -> Vec<TextureFormat> {
    use TextureFormat as F;
    let mut formats = vec![
        F::Bc1RgbaUnorm,
        F::Bc1RgbaUnormSrgb,
        F::Bc2RgbaUnorm,
        F::Bc2RgbaUnormSrgb,
        F::Bc3RgbaUnorm,
        F::Bc3RgbaUnormSrgb,
        F::Bc4RUnorm,
        F::Bc4RSnorm,
        F::Bc5RgUnorm,
        F::Bc5RgSnorm,
        F::Bc6hRgbUfloat,
        F::Bc6hRgbFloat,
        F::Bc7RgbaUnorm,
        F::Bc7RgbaUnormSrgb,
        F::Etc2Rgb8Unorm,
        F::Etc2Rgb8UnormSrgb,
        F::Etc2Rgb8A1Unorm,
        F::Etc2Rgb8A1UnormSrgb,
        F::Etc2Rgba8Unorm,
        F::Etc2Rgba8UnormSrgb,
        F::EacR11Unorm,
        F::EacR11Snorm,
        F::EacRg11Unorm,
        F::EacRg11Snorm,
    ];
    for block in AstcBlock::ALL {
        formats.extend([false, true].map(|srgb| F::Astc { block, srgb }));
    }
    formats
}

fn supported(stage: &Stage, format: TextureFormat) -> bool {
    let compression = format.compression().unwrap();
    stage
        .renderer
        .info()
        .texture_compressions
        .contains(&compression)
}

/// Use the adapter as the reference so a missing feature request cannot silently reduce coverage.
fn check_compressions(stage: &Stage, disabled: Features) {
    let features = stage.renderer.gpu().adapter().features() - disabled;
    let info = stage.renderer.info();
    for (compression, feature) in [
        (TextureCompression::Bc, Features::TEXTURE_COMPRESSION_BC),
        (TextureCompression::Etc2, Features::TEXTURE_COMPRESSION_ETC2),
        (TextureCompression::Astc, Features::TEXTURE_COMPRESSION_ASTC),
    ] {
        assert_eq!(
            info.texture_compressions.contains(&compression),
            features.contains(feature),
            "{compression:?} on {info:?}"
        );
    }
}

/// A 4 x 4 format for each family. When none is available, exercise the rejection path.
fn choose_4x4(stage: &Stage, bc: TextureFormat) -> TextureFormat {
    let astc = TextureFormat::Astc {
        block: AstcBlock::B4x4,
        srgb: false,
    };
    [bc, astc, TextureFormat::Etc2Rgba8Unorm]
        .into_iter()
        .find(|&format| supported(stage, format))
        .unwrap_or(bc)
}

/// A texture with blocks in some colors, a row after the other.
fn create(stage: &mut Stage, format: TextureFormat, columns: u32, colors: &[[u8; 4]]) -> TextureId {
    let size = format.block_size();
    let rows = colors.len() as u32 / columns;
    let descriptor = TextureDescriptor {
        format,
        alpha_mode: AlphaMode::Straight,
        style: NEAREST,
        ..TextureDescriptor::new(columns * size.width, rows * size.height)
    };
    let blocks = colors.iter().flat_map(|color| block(format, *color).0);
    let textures = &mut stage.builder.textures;
    textures.create(descriptor, blocks.collect()).unwrap()
}

/// Colors on black, so that alpha does not hide anything.
fn on_black([r, g, b, a]: [u8; 4]) -> [u8; 4] {
    let scale = |channel| (u32::from(channel) * u32::from(a)).div_ceil(255) as u8;
    [scale(r), scale(g), scale(b), 255]
}

async fn every_format_shows_its_colors(backend: Backends) {
    let mut stage = Stage::new(backend).await;
    check_compressions(&stage, Features::empty());
    let colors = [
        [200, 0, 0, 255],
        [0, 130, 0, 255],
        [100, 100, 100, 255],
        [40, 90, 240, 136],
    ];
    let formats = formats();
    assert_eq!(formats.len(), 52);
    for format in formats {
        let id = create(&mut stage, format, 2, &colors);
        let node = stage.builder.node();
        stage.write(|writer| draw(writer, node, &[sprite(0, [0.0, 0.0, 2.0, 2.0], id)]));
        let mut options = image(2, 2);
        options.clear = [0.0, 0.0, 0.0, 1.0];
        let shown = stage.capture_with(&options).await;
        stage.builder.textures.destroy(id);
        if !supported(&stage, format) {
            assert_eq!(rows(&shown), ["KK", "KK"], "{format:?}");
            assert_eq!(stage.renderer.stats().texture_uploads, 0, "{format:?}");
            continue;
        }
        for (index, color) in (0..).zip(colors) {
            let actual = pixel(&shown, index % 2, index / 2);
            let expected = on_black(block(format, color).1);
            let near = actual.iter().zip(expected).all(|(a, b)| a.abs_diff(b) <= 2);
            assert!(near, "{format:?}: {actual:?} instead of {expected:?}");
        }
    }
    assert_eq!(stage.renderer.gpu().take_errors(), [""; 0]);
}

const fn region(mip_level: u32, [x, y, width, height]: [u32; 4]) -> TextureRegion {
    TextureRegion {
        mip_level,
        layer: 0,
        x,
        y,
        width,
        height,
    }
}

/// One solid color for each mipmap level, none of which consists of whole blocks after the first one.
fn with_mipmaps(
    stage: &mut Stage,
    format: TextureFormat,
    (width, height): (u32, u32),
    colors: &[[u8; 4]],
) -> TextureId {
    let descriptor = TextureDescriptor {
        format,
        alpha_mode: AlphaMode::Straight,
        style: NEAREST,
        mip_level_count: colors.len() as u32,
        ..TextureDescriptor::new(width, height)
    };
    let size = format.block_size();
    let levels = (0..).zip(colors).map(|(level, color)| {
        let (width, height) = descriptor.level_size(level);
        let count = width.div_ceil(size.width) * height.div_ceil(size.height);
        block(format, *color).0.repeat(count as usize)
    });
    let levels = levels.collect();
    let textures = &mut stage.builder.textures;
    textures.create_with_mipmaps(descriptor, levels).unwrap()
}

/// One format for each kind and size of blocks, with a size that is whole blocks.
const MIPMAPPED: [(TextureFormat, (u32, u32)); 7] = [
    (TextureFormat::Bc1RgbaUnorm, (12, 12)),
    (TextureFormat::Bc3RgbaUnorm, (12, 12)),
    (TextureFormat::Bc7RgbaUnorm, (12, 12)),
    (TextureFormat::Etc2Rgba8Unorm, (12, 12)),
    (TextureFormat::EacRg11Unorm, (12, 12)),
    (
        TextureFormat::Astc {
            block: AstcBlock::B5x4,
            srgb: false,
        },
        (15, 12),
    ),
    (
        TextureFormat::Astc {
            block: AstcBlock::B12x12,
            srgb: false,
        },
        (12, 12),
    ),
];

const LEVELS: [[u8; 4]; 4] = [
    [255, 0, 0, 255],
    [0, 255, 0, 255],
    [255, 255, 0, 255],
    [90, 180, 0, 255],
];

/// Shows a texture in the sizes of its first four mipmap levels, one below the other.
fn show_levels(stage: &mut Stage, id: TextureId, (width, height): (u32, u32)) -> [u32; 4] {
    let mut top = 0;
    let mut tops = [0; 4];
    let mut elements: Vec<ElementDesc<'static>> = Vec::new();
    for level in 0..4_u32 {
        let size = [width >> level, height >> level].map(|side| side.max(1));
        tops[level as usize] = top;
        let [width, height] = size.map(|side| side as f32);
        elements.push(sprite(level.into(), [0.0, top as f32, width, height], id));
        top += size[1];
    }
    let node = stage.builder.node();
    stage.write(|writer| draw(writer, node, &elements));
    tops
}

async fn mipmap_levels_are_uploaded(backend: Backends) {
    let mut stage = Stage::new(backend).await;
    for (format, size) in MIPMAPPED {
        let id = with_mipmaps(&mut stage, format, size, &LEVELS);
        let tops = show_levels(&mut stage, id, size);
        let shown = stage.capture(16, 32).await;
        if !supported(&stage, format) {
            assert!(shown.pixels.iter().all(|&byte| byte == 0), "{format:?}");
            assert_eq!(stage.renderer.stats().texture_uploads, 0, "{format:?}");
            continue;
        }
        for (top, color) in tops.into_iter().zip(LEVELS) {
            assert_near(pixel(&shown, 0, top), block(format, color).1, 1);
        }
        assert_eq!(stage.renderer.stats().texture_uploads, 4);
    }
    assert_eq!(stage.renderer.gpu().take_errors(), [""; 0]);
}

async fn single_blocks_can_be_changed(backend: Backends) {
    let mut stage = Stage::new(backend).await;
    for (format, size) in MIPMAPPED {
        let id = with_mipmaps(&mut stage, format, size, &LEVELS);
        let tops = show_levels(&mut stage, id, size);
        stage.capture(16, 32).await;

        let (new, color) = block(format, [180, 40, 0, 255]);
        let blocks = format.block_size();
        let (columns, rows) = (size.0 / blocks.width, size.1 / blocks.height);
        let last = [
            (columns - 1) * blocks.width,
            (rows - 1) * blocks.height,
            blocks.width,
            blocks.height,
        ];
        // The last block of the second level is cut off by its edges.
        let level = [size.0 / 2, size.1 / 2];
        let [x, y] = [
            (level[0] - 1) / blocks.width * blocks.width,
            (level[1] - 1) / blocks.height * blocks.height,
        ];
        let cut = [x, y, level[0] - x, level[1] - y];
        let textures = &mut stage.builder.textures;
        textures.write(id, region(0, last), &new).unwrap();
        textures.write(id, region(1, cut), &new).unwrap();
        // Splits a block.
        assert!(textures.write(id, region(0, [1, 0, 1, 1]), &new).is_err());

        let shown = stage.capture(16, 32).await;
        let stats = stage.renderer.stats();
        let uploaded = (stats.texture_uploads, stats.uploaded_bytes as usize);
        if !supported(&stage, format) {
            assert!(shown.pixels.iter().all(|&byte| byte == 0), "{format:?}");
            assert_eq!(stats.texture_uploads, 0, "{format:?}");
            continue;
        }
        assert_eq!(uploaded, (2, 2 * blocks.bytes), "{format:?}");
        assert_near(pixel(&shown, size.0 - 1, size.1 - 1), color, 1);
        let (right, bottom) = (level[0] - 1, tops[1] + level[1] - 1);
        assert_near(pixel(&shown, right, bottom), color, 1);
        if columns > 1 {
            let first = block(format, LEVELS[0]).1;
            assert_near(pixel(&shown, 0, 0), first, 1);
        }
    }
    assert_eq!(stage.renderer.gpu().take_errors(), [""; 0]);
}

async fn alpha_of_blocks_is_used_as_it_is(backend: Backends) {
    let mut stage = Stage::new(backend).await;
    let format = choose_4x4(&stage, TextureFormat::Bc7RgbaUnorm);
    let textures = [
        // Nothing can multiply it on the way, so this is the same as straight alpha.
        (AlphaMode::PremultiplyOnUpload, [100, 0, 0, 128]),
        (AlphaMode::Straight, [100, 0, 0, 128]),
        (AlphaMode::Premultiplied, [50, 0, 0, 128]),
    ];
    let ids = textures.map(|(mode, color)| {
        let id = create(&mut stage, format, 1, &[color]);
        stage.builder.textures.set_alpha_mode(id, mode).unwrap();
        id
    });
    let node = stage.builder.node();
    let elements: Vec<_> = (0..)
        .zip(ids)
        .map(|(index, id)| sprite(index, [index as f32, 0.0, 1.0, 1.0], id))
        .collect();
    stage.write(|writer| draw(writer, node, &elements));
    let shown = stage.capture(3, 1).await;
    if !supported(&stage, format) {
        assert_eq!(rows(&shown), ["..."]);
        assert_eq!(stage.renderer.stats().texture_uploads, 0);
    } else {
        for (x, (mode, color)) in (0..).zip(textures) {
            // ETC2 rounds each channel to five bits and adds a modifier.
            let mut expected = block(format, color).1;
            if mode == AlphaMode::Premultiplied {
                for channel in &mut expected[..3] {
                    *channel = (u16::from(*channel) * 255).div_ceil(128) as u8;
                }
            }
            assert_near(pixel(&shown, x, 0), expected, 2);
        }
    }
    assert_eq!(stage.renderer.gpu().take_errors(), [""; 0]);
}

async fn blocks_come_back_on_a_new_device(backend: Backends) {
    let device = Device::new();
    let mut stage = Stage::with(RendererOptions {
        screen: device.screen(),
        width: 4.0,
        height: 4.0,
        ..options(backend)
    })
    .await;
    let (format, size) = [MIPMAPPED[5], MIPMAPPED[0], MIPMAPPED[3]]
        .into_iter()
        .find(|&(format, _)| supported(&stage, format))
        .unwrap_or(MIPMAPPED[5]);
    let id = with_mipmaps(&mut stage, format, size, &LEVELS);
    show_levels(&mut stage, id, size);
    let before = stage.capture(16, 32).await;
    let uploads = if supported(&stage, format) {
        assert_near(pixel(&before, 0, 0), block(format, LEVELS[0]).1, 1);
        4
    } else {
        assert!(before.pixels.iter().all(|&byte| byte == 0));
        0
    };
    let info = stage.renderer.info().clone();

    #[cfg(not(target_arch = "wasm32"))]
    device.lose(&stage.renderer);
    #[cfg(target_arch = "wasm32")]
    {
        let extension = device.lose(&stage.renderer).await;
        crate::loss::restore(extension).await;
    }
    stage.renderer.reopen(device.screen()).await.unwrap();
    assert_eq!(*stage.renderer.info(), info);
    assert!(stage.capture(16, 32).await == before);
    assert_eq!(stage.renderer.stats().texture_uploads, uploads);
    assert_eq!(stage.renderer.gpu().take_errors(), [""; 0]);
}

/// As on a device that has none of it.
async fn formats_without_hardware_are_left_out(backend: Backends) {
    let mut without = options(backend);
    without.gpu.disabled_features = Features::TEXTURE_COMPRESSION_BC
        | Features::TEXTURE_COMPRESSION_ETC2
        | Features::TEXTURE_COMPRESSION_ASTC;
    let mut stage = Stage::with(without).await;
    assert_eq!(stage.renderer.info().texture_compressions, []);
    let red = texture(&mut stage.builder.textures, 1, &[RED]);
    for format in formats() {
        let id = create(&mut stage, format, 1, &[WHITE]);
        let node = stage.builder.node();
        stage.write(|writer| {
            draw(
                writer,
                node,
                &[
                    sprite(0, [0.0, 0.0, 1.0, 1.0], id),
                    sprite(1, [1.0, 0.0, 1.0, 1.0], red),
                ],
            )
        });
        assert_eq!(rows(&stage.capture(2, 1).await), [".R"], "{format:?}");
        stage.builder.textures.destroy(id);
    }
    assert_eq!(stage.renderer.gpu().take_errors(), [""; 0]);

    // One of them alone.
    let mut without = options(backend);
    without.gpu.disabled_features = Features::TEXTURE_COMPRESSION_BC;
    let stage = Stage::with(without).await;
    check_compressions(&stage, Features::TEXTURE_COMPRESSION_BC);
}

async fn blocks_cannot_be_drawn_into(backend: Backends) {
    let mut stage = Stage::new(backend).await;
    let format = choose_4x4(&stage, TextureFormat::Bc1RgbaUnorm);
    let descriptor = TextureDescriptor {
        format,
        ..TextureDescriptor::new(4, 4)
    };
    let textures = &mut stage.builder.textures;
    let target = textures.create_target(descriptor.clone()).unwrap();
    let volume = TextureDescriptor {
        shape: TextureShape::D3 { depth: 2 },
        ..descriptor
    };
    let volume = textures
        .create(volume, vec![0; 2 * format.block_size().bytes])
        .unwrap();
    assert!(stage.render_to(target, None, None).is_err());
    let node = stage.builder.node();
    stage.write(|writer| draw(writer, node, &[sprite(0, [0.0, 0.0, 1.0, 1.0], volume)]));
    assert_eq!(rows(&stage.capture(1, 1).await), ["."]);
    assert_eq!(stage.renderer.gpu().take_errors(), [""; 0]);
}

on_all_backends!(
    every_format_shows_its_colors,
    mipmap_levels_are_uploaded,
    single_blocks_can_be_changed,
    alpha_of_blocks_is_used_as_it_is,
    blocks_come_back_on_a_new_device,
    formats_without_hardware_are_left_out,
    blocks_cannot_be_drawn_into,
);

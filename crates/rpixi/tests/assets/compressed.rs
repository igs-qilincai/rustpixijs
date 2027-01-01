// Ported from PixiJS v8.24.0 src/compressed-textures/__tests__: CompressedTextures.test.ts, ParseASTC.test.ts,
// ParseDDS.test.ts, ParseKTX.test.ts and TranscoderCleanup.test.ts (MIT, see THIRD_PARTY_NOTICES.md).

#[cfg(not(target_arch = "wasm32"))]
use pollster::test as async_test;
use rpixi::assets::{AssetData, AssetError, AssetsOptions, PreferOrder, TexturePreference};
use rpixi_core::interface::{
    AlphaMode, AstcBlock, Texture, TextureCompression, TextureContent, TextureFormat,
};
use rpixi_core::shapes::Rectangle;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::{wasm_bindgen_test as async_test, wasm_bindgen_test as test};

use crate::damaged::Random;
use crate::support::{World, take_warnings};

const ALL: [TextureCompression; 3] = [
    TextureCompression::Bc,
    TextureCompression::Etc2,
    TextureCompression::Astc,
];

fn put(bytes: &mut [u8], at: usize, value: u32) {
    bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
}

/// So many bytes that are different in every block of eight.
fn payload(length: usize) -> Vec<u8> {
    (0..length).map(|at| (at / 8 + at) as u8).collect()
}

fn astc(block: (u32, u32), (width, height): (u32, u32)) -> Vec<u8> {
    let mut bytes = vec![0x13, 0xab, 0xa1, 0x5c, block.0 as u8, block.1 as u8, 1];
    for side in [width, height, 1] {
        bytes.extend(&side.to_le_bytes()[..3]);
    }
    let blocks = width.div_ceil(block.0) * height.div_ceil(block.1);
    bytes.extend(payload(blocks as usize * 16));
    bytes
}

/// The format is a four-character code, and `levels` are the bytes of each mipmap level.
fn dds(four_cc: [u8; 4], (width, height): (u32, u32), levels: &[usize]) -> Vec<u8> {
    let mut bytes = vec![0; 128];
    bytes[..4].copy_from_slice(b"DDS ");
    for (at, value) in [
        (4, 124),
        (12, height),
        (16, width),
        (28, levels.len() as u32),
        (76, 32),
        (80, 4),
    ] {
        put(&mut bytes, at, value);
    }
    bytes[84..88].copy_from_slice(&four_cc);
    bytes.extend(payload(levels.iter().sum()));
    bytes
}

/// With the additional header, whose fields are the format, dimension, flags, array size and alpha mode.
fn dds_10(fields: [u32; 5], size: (u32, u32), length: usize) -> Vec<u8> {
    let mut bytes = dds(*b"DX10", size, &[]);
    bytes.extend(fields.iter().flat_map(|field| field.to_le_bytes()));
    bytes.extend(payload(length));
    bytes
}

/// Without a code but with bits per pixel and masks.
fn dds_masks(bits: u32, masks: [u32; 4], size: (u32, u32), levels: &[usize]) -> Vec<u8> {
    let mut bytes = dds([0; 4], size, levels);
    put(&mut bytes, 80, 0x41);
    put(&mut bytes, 88, bits);
    for (at, mask) in (92..).step_by(4).zip(masks) {
        put(&mut bytes, at, mask);
    }
    bytes
}

/// `gl` are the type, format and internal format. Every byte of level `i` is `i + 1`.
fn ktx(
    gl: [u32; 3],
    (width, height): (u32, u32),
    levels: &[usize],
    is_big_endian: bool,
) -> Vec<u8> {
    let number = |value: u32| {
        if is_big_endian {
            value.to_be_bytes()
        } else {
            value.to_le_bytes()
        }
    };
    let mut bytes = b"\xabKTX 11\xbb\r\n\x1a\n".to_vec();
    let [kind, format, internal] = gl;
    let count = levels.len() as u32;
    let metadata = 8;
    for field in [
        0x0403_0201,
        kind,
        1,
        format,
        internal,
        format,
        width,
        height,
        0,
        0,
        1,
        count,
        metadata,
    ] {
        bytes.extend(number(field));
    }
    bytes.extend([0xee; 8]);
    for (value, length) in (1..).zip(levels) {
        bytes.extend(number(*length as u32));
        bytes.extend(vec![value; length.next_multiple_of(4)]);
    }
    bytes
}

/// The smallest level comes first in the file, as the specification wants it.
fn ktx2(
    format: u32,
    (width, height): (u32, u32),
    levels: &[usize],
    is_premultiplied: bool,
) -> Vec<u8> {
    let mut bytes = b"\xabKTX 20\xbb\r\n\x1a\n".to_vec();
    let count = levels.len() as u32;
    let index_end = 80 + levels.len() * 24;
    for field in [
        format,
        1,
        width,
        height,
        0,
        0,
        1,
        count,
        0,
        index_end as u32,
        28,
    ] {
        bytes.extend(field.to_le_bytes());
    }
    bytes.resize(index_end, 0);
    let flags = u32::from(is_premultiplied) << 24;
    for field in [28, 0, 2 | 24 << 16, flags, 0, 0, 0] {
        bytes.extend(u32::to_le_bytes(field));
    }
    for (level, length) in levels.iter().enumerate().rev() {
        let entry = 80 + level * 24;
        let start = bytes.len() as u64;
        bytes[entry..entry + 8].copy_from_slice(&start.to_le_bytes());
        for at in [entry + 8, entry + 16] {
            bytes[at..at + 8].copy_from_slice(&(*length as u64).to_le_bytes());
        }
        bytes.extend(vec![level as u8 + 1; *length]);
    }
    bytes
}

async fn ready(supported: &[TextureCompression]) -> World {
    let world = World::new();
    world.assets.set_texture_compressions(supported);
    let mut world = world;
    world.init(AssetsOptions::default()).await.unwrap();
    world
}

fn levels<'a>(world: &'a World, texture: &Texture) -> &'a [Vec<u8>] {
    match world.textures.get(texture.source()).unwrap().content() {
        TextureContent::Pixels(levels) => levels,
        content => panic!("{content:?}"),
    }
}

fn lengths(world: &World, texture: &Texture) -> Vec<usize> {
    levels(world, texture).iter().map(Vec::len).collect()
}

async fn error_of(world: &mut World, name: &str, bytes: Vec<u8>) -> AssetError {
    world.site.add(name, bytes);
    match world.try_load::<Texture>(name).await {
        Ok(texture) => panic!("{name} is {:?}", world.describe(&texture)),
        Err(error) => error.cause().clone(),
    }
}

fn is_invalid(error: &AssetError, part: &str) -> bool {
    matches!(error, AssetError::Invalid { .. }) && error.to_string().contains(part)
}

fn is_unsupported(error: &AssetError, part: &str) -> bool {
    matches!(error, AssetError::Unsupported(message) if message.contains(part))
}

#[async_test]
async fn raw_astc_files_keep_their_blocks() {
    let mut world = ready(&ALL).await;
    for block in AstcBlock::ALL {
        let (x, y) = block.size();
        let file = astc((x, y), (66, 66));
        for srgb in [false, true] {
            let name = format!("{x}x{y}-{srgb}.astc");
            world.site.add(&name, file.clone());
            let data = AssetData::new().with("srgb", srgb);
            let asset = rpixi::assets::UnresolvedAsset::from(name.as_str()).with_data(data);
            let texture: Texture = world.load(asset).await;

            let descriptor = world.describe(&texture);
            assert_eq!(descriptor.format, TextureFormat::Astc { block, srgb });
            assert_eq!(descriptor.alpha_mode, AlphaMode::Straight);
            assert!(!descriptor.generate_mipmaps);
            let whole = (66_u32.next_multiple_of(x), 66_u32.next_multiple_of(y));
            assert_eq!((descriptor.width, descriptor.height), whole);
            assert_eq!(world.size(&texture), (66.0, 66.0));
            assert_eq!(levels(&world, &texture), [file[16..].to_vec()]);
        }
    }
    world.site.add("regression.astc", astc((5, 5), (66, 66)));
    let texture: Texture = world.load("regression.astc").await;
    assert_eq!(lengths(&world, &texture), [3136]);
    world.site.add("rectangle.astc", astc((8, 5), (1024, 512)));
    let texture: Texture = world.load("rectangle.astc").await;
    assert_eq!(world.size(&texture), (1024.0, 512.0));
}

#[async_test]
async fn astc_headers_are_checked() {
    let mut world = ready(&ALL).await;
    let good = || astc((5, 5), (66, 66));
    let with = |at: usize, value: u8| {
        let mut bytes = good();
        bytes[at] = value;
        bytes
    };
    let error = error_of(&mut world, "short.astc", vec![0; 15]).await;
    assert!(is_invalid(&error, "truncated"), "{error}");
    let error = error_of(&mut world, "magic.astc", with(0, 0)).await;
    assert!(is_invalid(&error, "begin"), "{error}");
    for at in [4, 5, 7, 10] {
        let error = error_of(&mut world, &format!("zero-{at}.astc"), with(at, 0)).await;
        assert!(is_invalid(&error, ""), "{at}: {error}");
    }
    for (at, value) in [(6, 0), (6, 2), (13, 0), (13, 2)] {
        let name = format!("volume-{at}-{value}.astc");
        let error = error_of(&mut world, &name, with(at, value)).await;
        assert!(is_unsupported(&error, "3D"), "{at}: {error}");
    }
    let mut cut = good();
    cut.pop();
    let error = error_of(&mut world, "cut.astc", cut).await;
    assert!(is_invalid(&error, "truncated"), "{error}");
    let mut long = good();
    long.push(0);
    let error = error_of(&mut world, "long.astc", long).await;
    assert!(is_invalid(&error, "longer"), "{error}");
    // All three bytes of a side count, so this is not one pixel wide.
    let error = error_of(&mut world, "wide.astc", astc((12, 12), (65_537, 1))).await;
    assert!(matches!(error, AssetError::TooLarge { .. }), "{error}");
}

#[async_test]
async fn dds_files_have_codes_numbers_or_masks() {
    let mut world = ready(&ALL).await;
    let codes: [(&[u8; 4], TextureFormat, usize); 11] = [
        (b"DXT1", TextureFormat::Bc1RgbaUnorm, 8),
        (b"DXT3", TextureFormat::Bc2RgbaUnorm, 16),
        (b"DXT5", TextureFormat::Bc3RgbaUnorm, 16),
        (b"ATI1", TextureFormat::Bc4RUnorm, 8),
        (b"BC4U", TextureFormat::Bc4RUnorm, 8),
        (b"BC4S", TextureFormat::Bc4RSnorm, 8),
        (b"ATI2", TextureFormat::Bc5RgUnorm, 16),
        (b"BC5U", TextureFormat::Bc5RgUnorm, 16),
        (b"BC5S", TextureFormat::Bc5RgSnorm, 16),
        (b"DXT2", TextureFormat::Bc2RgbaUnorm, 16),
        (b"DXT4", TextureFormat::Bc3RgbaUnorm, 16),
    ];
    for (code, format, block) in codes {
        let name = code.escape_ascii().to_string();
        // 16x8, 8x4, 4x2, 2x1 and 1x1 pixels
        let sizes = [8, 2, 1, 1, 1].map(|blocks| blocks * block);
        for count in [1, 5] {
            let name = format!("{name}-{count}.dds");
            world.site.add(&name, dds(*code, (16, 8), &sizes[..count]));
            let texture: Texture = world.load(name.as_str()).await;
            let descriptor = world.describe(&texture);
            assert_eq!(descriptor.format, format);
            assert_eq!(descriptor.mip_level_count, count as u32);
            let premultiplied = matches!(code, b"DXT2" | b"DXT4");
            assert_eq!(
                descriptor.alpha_mode,
                if premultiplied {
                    AlphaMode::Premultiplied
                } else {
                    AlphaMode::Straight
                }
            );
            assert_eq!(lengths(&world, &texture), sizes[..count]);
            let all: Vec<u8> = levels(&world, &texture).concat();
            assert_eq!(all, payload(all.len()), "{name}");
        }
    }
    for (number, format, bytes) in [
        (71, TextureFormat::Bc1RgbaUnorm, 32),
        (72, TextureFormat::Bc1RgbaUnormSrgb, 32),
        (75, TextureFormat::Bc2RgbaUnormSrgb, 64),
        (78, TextureFormat::Bc3RgbaUnormSrgb, 64),
        (95, TextureFormat::Bc6hRgbUfloat, 64),
        (96, TextureFormat::Bc6hRgbFloat, 64),
        (98, TextureFormat::Bc7RgbaUnorm, 64),
        (99, TextureFormat::Bc7RgbaUnormSrgb, 64),
        (28, TextureFormat::Rgba8Unorm, 256),
        (24, TextureFormat::Rgb10a2Unorm, 256),
        (2, TextureFormat::Rgba32Float, 1024),
        (61, TextureFormat::R8Unorm, 64),
    ] {
        for (alpha, mode) in [(1, AlphaMode::Straight), (2, AlphaMode::Premultiplied)] {
            let name = format!("{number}-{alpha}.dds");
            let file = dds_10([number, 3, 0, 1, alpha], (8, 8), bytes);
            world.site.add(&name, file);
            let texture: Texture = world.load(name.as_str()).await;
            let descriptor = world.describe(&texture);
            assert_eq!((descriptor.format, descriptor.alpha_mode), (format, mode));
            assert_eq!(levels(&world, &texture), [payload(bytes)]);
        }
    }
    for (bits, masks, format, sizes) in [
        (
            32,
            [0xff, 0xff00, 0xff_0000, 0xff00_0000],
            TextureFormat::Rgba8Unorm,
            [24, 4],
        ),
        (
            32,
            [0xff_0000, 0xff00, 0xff, 0xff00_0000],
            TextureFormat::Bgra8Unorm,
            [24, 4],
        ),
        (16, [0xff, 0, 0, 0xff00], TextureFormat::Rg8Unorm, [12, 2]),
        // PixiJS takes four bytes for each pixel of the smaller levels here.
        (8, [0xff, 0, 0, 0], TextureFormat::R8Unorm, [6, 1]),
    ] {
        let name = format!("{format:?}.dds");
        world
            .site
            .add(&name, dds_masks(bits, masks, (3, 2), &sizes));
        let texture: Texture = world.load(name.as_str()).await;
        assert_eq!(world.describe(&texture).format, format);
        assert_eq!(lengths(&world, &texture), sizes);
    }
}

#[async_test]
async fn dds_headers_are_checked() {
    let mut world = ready(&ALL).await;
    let good = || dds(*b"DXT1", (8, 8), &[32]);
    let with = |at: usize, value: u32| {
        let mut bytes = good();
        put(&mut bytes, at, value);
        bytes
    };
    for (name, bytes, part) in [
        ("magic.dds", with(0, 0), "begin"),
        ("header-size.dds", with(4, 0), "size"),
        ("pixel-format-size.dds", with(76, 0), "size"),
        (
            "empty-array.dds",
            dds_10([98, 3, 0, 0, 0], (4, 4), 16),
            "zero",
        ),
        (
            "dimension.dds",
            dds_10([98, 1, 0, 1, 0], (4, 4), 16),
            "dimension",
        ),
        ("flat.dds", with(12, 0), "no pixels"),
        ("levels.dds", with(28, 5), "mipmap levels"),
        ("many-levels.dds", with(28, u32::MAX), "mipmap levels"),
        ("missing-level.dds", with(28, 2), "truncated"),
        ("huge.dds", with(12, u32::MAX), "truncated"),
    ] {
        let error = error_of(&mut world, name, bytes).await;
        assert!(is_invalid(&error, part), "{name}: {error}");
    }
    for (name, bytes, part) in [
        ("code.dds", with(84, u32::from_le_bytes(*b"ABCD")), "ABCD"),
        ("luminance.dds", with(80, 0x2_0000), "colors"),
        (
            "masks.dds",
            dds_masks(16, [0xf800, 0x7e0, 0x1f, 0], (2, 2), &[8]),
            "16 bits",
        ),
        (
            "cube.dds",
            dds_10([98, 3, 4, 1, 0], (4, 4), 16 * 6),
            "cube maps",
        ),
        ("volume.dds", dds_10([98, 4, 0, 1, 0], (4, 4), 16), "3D"),
        ("array.dds", dds_10([98, 3, 0, 2, 0], (4, 4), 32), "arrays"),
        ("legacy-cube.dds", with(112, 0xfe00), "cube maps"),
        ("legacy-face.dds", with(112, 0x400), "cube maps"),
        ("legacy-volume.dds", with(112, 0x20_0000), "3D"),
        ("depth-flag.dds", with(8, 0x80_0000), "3D"),
        ("depth.dds", with(24, 2), "3D"),
        // Integers, which PixiJS hands to a shader that cannot read them.
        ("integer.dds", dds_10([11, 3, 0, 1, 0], (1, 1), 8), "11"),
    ] {
        let error = error_of(&mut world, name, bytes).await;
        assert!(is_unsupported(&error, part), "{name}: {error}");
    }
}

const BYTE: u32 = 0x1401;
const RGBA: u32 = 0x1908;

#[async_test]
async fn ktx_files_have_the_formats_of_opengl() {
    let mut world = ready(&ALL).await;
    for is_big_endian in [false, true] {
        for (gl, format, sizes) in [
            ([0, 0, 0x83f1], TextureFormat::Bc1RgbaUnorm, [32, 8, 8]),
            (
                [0, 0, 0x8c4f],
                TextureFormat::Bc3RgbaUnormSrgb,
                [64, 16, 16],
            ),
            ([0, 0, 0x8e8c], TextureFormat::Bc7RgbaUnorm, [64, 16, 16]),
            ([0, 0, 0x9272], TextureFormat::EacRg11Unorm, [64, 16, 16]),
            ([0, 0, 0x9273], TextureFormat::EacRg11Snorm, [64, 16, 16]),
            (
                [0, 0, 0x9279],
                TextureFormat::Etc2Rgba8UnormSrgb,
                [64, 16, 16],
            ),
            (
                [0, 0, 0x93b0],
                TextureFormat::Astc {
                    block: AstcBlock::B4x4,
                    srgb: false,
                },
                [64, 16, 16],
            ),
            ([BYTE, RGBA, RGBA], TextureFormat::Rgba8Unorm, [256, 64, 16]),
            // PixiJS does not know this one.
            (
                [BYTE, RGBA, 0x8058],
                TextureFormat::Rgba8Unorm,
                [256, 64, 16],
            ),
            (
                [BYTE, RGBA, 0x8c43],
                TextureFormat::Rgba8UnormSrgb,
                [256, 64, 16],
            ),
        ] {
            let name = format!("{:x}-{is_big_endian}.ktx", gl[2]);
            world
                .site
                .add(&name, ktx(gl, (8, 8), &sizes, is_big_endian));
            let texture: Texture = world.load(name.as_str()).await;
            let descriptor = world.describe(&texture);
            assert_eq!(descriptor.format, format, "{name}");
            assert_eq!(descriptor.alpha_mode, AlphaMode::Straight);
            let expected: Vec<_> = (1..).zip(sizes).map(|(i, size)| vec![i; size]).collect();
            assert_eq!(levels(&world, &texture), expected, "{name}");
        }
    }
}

#[async_test]
async fn ktx_levels_have_their_own_size() {
    let mut world = ready(&ALL).await;
    let srgb = [BYTE, RGBA, 0x8c43];
    for (name, size, sizes) in [
        ("4.ktx", (4, 4), &[64, 16, 4][..]),
        ("3.ktx", (3, 3), &[36, 4]),
    ] {
        world.site.add(name, ktx(srgb, size, sizes, false));
        let texture: Texture = world.load(name).await;
        let expected: Vec<_> = (1..).zip(sizes).map(|(i, size)| vec![i; *size]).collect();
        assert_eq!(levels(&world, &texture), expected);
    }
    // No levels means that the application has to generate them.
    let mut bytes = ktx(srgb, (2, 2), &[16], false);
    put(&mut bytes, 56, 0);
    world.site.add("none.ktx", bytes);
    let texture: Texture = world.load("none.ktx").await;
    assert_eq!(lengths(&world, &texture), [16]);
}

#[async_test]
async fn ktx_headers_are_checked() {
    let mut world = ready(&ALL).await;
    let with = |at: usize, value: u32| {
        let mut bytes = ktx([0, 0, 0x83f1], (8, 8), &[32, 8], false);
        put(&mut bytes, at, value);
        bytes
    };
    for (name, bytes, part) in [
        ("identifier.ktx", with(0, 0), "begin"),
        ("endianness.ktx", with(12, 0), "endianness"),
        ("flat.ktx", with(36, 0), "no pixels"),
        ("levels.ktx", with(56, 5), "mipmap levels"),
        ("metadata.ktx", with(60, u32::MAX), "truncated"),
        ("size.ktx", with(72, 31), "too short"),
        ("large-size.ktx", with(72, u32::MAX), "truncated"),
        ("last-large-size.ktx", with(108, 9), "truncated"),
        ("huge.ktx", with(36, u32::MAX), "too short"),
    ] {
        let error = error_of(&mut world, name, bytes).await;
        assert!(is_invalid(&error, part), "{name}: {error}");
    }
    for (name, bytes, part) in [
        ("volume.ktx", with(44, 2), "3D"),
        ("array.ktx", with(48, 2), "arrays"),
        ("cube.ktx", with(52, 6), "cube maps"),
        ("format.ktx", with(28, 0x1234), "0x1234"),
        (
            "integer.ktx",
            ktx([BYTE, 0x8d99, 0x8d7c], (1, 1), &[4], false),
            "0x8d7c",
        ),
    ] {
        let error = error_of(&mut world, name, bytes).await;
        assert!(is_unsupported(&error, part), "{name}: {error}");
    }
}

#[async_test]
async fn ktx2_files_have_the_formats_of_vulkan() {
    let mut world = ready(&ALL).await;
    for (number, format, sizes) in [
        (37, TextureFormat::Rgba8Unorm, [256, 64, 16]),
        (43, TextureFormat::Rgba8UnormSrgb, [256, 64, 16]),
        (9, TextureFormat::R8Unorm, [64, 16, 4]),
        (134, TextureFormat::Bc1RgbaUnormSrgb, [32, 8, 8]),
        (145, TextureFormat::Bc7RgbaUnorm, [64, 16, 16]),
        (152, TextureFormat::Etc2Rgba8UnormSrgb, [64, 16, 16]),
        (
            157,
            TextureFormat::Astc {
                block: AstcBlock::B4x4,
                srgb: false,
            },
            [64, 16, 16],
        ),
        (
            172,
            TextureFormat::Astc {
                block: AstcBlock::B8x8,
                srgb: true,
            },
            [16, 16, 16],
        ),
        (
            184,
            TextureFormat::Astc {
                block: AstcBlock::B12x12,
                srgb: true,
            },
            [16, 16, 16],
        ),
    ] {
        for is_premultiplied in [false, true] {
            let name = format!("{number}-{is_premultiplied}.ktx2");
            let file = ktx2(number, (8, 8), &sizes, is_premultiplied);
            world.site.add(&name, file);
            let texture: Texture = world.load(name.as_str()).await;
            let descriptor = world.describe(&texture);
            assert_eq!(descriptor.format, format, "{name}");
            let is_straight = descriptor.alpha_mode == AlphaMode::Straight;
            assert_eq!(is_straight, !is_premultiplied);
            let expected: Vec<_> = (1..).zip(sizes).map(|(i, size)| vec![i; size]).collect();
            assert_eq!(levels(&world, &texture), expected, "{name}");
        }
    }
    world
        .site
        .add("rgb.ktx2", ktx2(23, (2, 2), &[12, 3], false));
    let texture: Texture = world.load("rgb.ktx2").await;
    assert_eq!(world.describe(&texture).format, TextureFormat::Rgba8Unorm);
    let opaque = |value: u8, pixels: usize| [value, value, value, 255].repeat(pixels);
    assert_eq!(levels(&world, &texture), [opaque(1, 4), opaque(2, 1)]);
}

/// Includes what PixiJS checks with a transcoder that fails.
#[async_test]
async fn ktx2_headers_are_checked() {
    let mut world = ready(&ALL).await;
    let with = |at: usize, value: u32| {
        let mut bytes = ktx2(145, (8, 8), &[64, 16], false);
        put(&mut bytes, at, value);
        bytes
    };
    for (name, bytes, part) in [
        ("identifier.ktx2", with(0, 0), "begin"),
        ("flat.ktx2", with(20, 0), "no pixels"),
        ("levels.ktx2", with(40, 5), "mipmap levels"),
        ("offset.ktx2", with(80, u32::MAX), "truncated"),
        ("offset-high.ktx2", with(84, u32::MAX), "truncated"),
        ("header.ktx2", with(80, 0), "overlaps"),
        ("index.ktx2", with(80, 80), "overlaps"),
        ("metadata.ktx2", with(80, 128), "overlaps"),
        ("overlapping-levels.ktx2", with(80, 156), "overlaps"),
        ("length.ktx2", with(88, 63), "length"),
        ("uncompressed-length.ktx2", with(96, 63), "length"),
        ("descriptor.ktx2", with(48, u32::MAX), "truncated"),
        ("descriptor-start.ktx2", with(48, 80), "descriptor"),
        ("descriptor-length.ktx2", with(52, 12), "descriptor"),
        ("key-value.ktx2", with(60, 12), "key/value"),
        ("global-data.ktx2", with(72, 16), "global data"),
    ] {
        let error = error_of(&mut world, name, bytes).await;
        assert!(is_invalid(&error, part), "{name}: {error}");
    }
    for (name, bytes, part) in [
        ("volume.ktx2", with(28, 2), "3D"),
        ("array.ktx2", with(32, 2), "arrays"),
        ("cube.ktx2", with(36, 6), "cube maps"),
        ("uastc.ktx2", with(12, 0), "Basis Universal"),
        ("etc1s.ktx2", with(44, 1), "Basis Universal"),
        ("zstd.ktx2", with(44, 2), "supercompression 2"),
        ("format.ktx2", with(12, 1000), "1000"),
    ] {
        let error = error_of(&mut world, name, bytes).await;
        assert!(is_unsupported(&error, part), "{name}: {error}");
    }
}

/// Files that are cut off, and files with changed bytes. Nothing may panic or take more memory than the file has.
#[async_test]
async fn damaged_files_are_errors_or_textures() {
    let files = [
        ("astc", astc((6, 5), (20, 11))),
        ("dds", dds(*b"DXT5", (16, 8), &[128, 32, 16, 16, 16])),
        ("dds", dds_10([98, 3, 0, 1, 0], (8, 8), 64)),
        ("dds", dds_masks(8, [0xff, 0, 0, 0], (3, 2), &[6, 1])),
        ("ktx", ktx([0, 0, 0x93b4], (13, 7), &[96, 16, 16], false)),
        ("ktx", ktx([BYTE, RGBA, RGBA], (3, 3), &[36, 4], true)),
        ("ktx2", ktx2(165, (13, 7), &[96, 16, 16], true)),
        ("ktx2", ktx2(23, (2, 2), &[12, 3], false)),
    ];
    let rounds = option_env!("RPIXI_FUZZ_ROUNDS").and_then(|rounds| rounds.parse().ok());
    let rounds = rounds.unwrap_or(if cfg!(target_arch = "wasm32") {
        20
    } else {
        400
    });
    let mut world = ready(&ALL).await;
    let mut random = Random(0x5eed);
    for (index, (extension, bytes)) in files.into_iter().enumerate() {
        let name = format!("good-{index}.{extension}");
        world.site.add(&name, bytes.clone());
        world.load::<Texture>(name.as_str()).await;
        for length in 0..bytes.len() {
            // The last bytes can be padding, or belong to the smallest level of another order.
            let name = format!("cut-{index}-{length}.{extension}");
            world.site.add(&name, bytes[..length].to_vec());
            let result = world.try_load::<Texture>(name.as_str()).await;
            assert!(result.is_err(), "{name} of {} bytes", bytes.len());
        }
        for round in 0..rounds {
            let mut damaged = bytes.clone();
            for _ in 0..=random.below(3) {
                // Most of what matters is in the header.
                let most = if random.below(4) == 0 {
                    usize::MAX
                } else {
                    130
                };
                let at = random.below(damaged.len().min(most));
                damaged[at] = match random.below(4) {
                    0 => 0xff,
                    1 => 0,
                    2 => damaged[at] ^ 1 << random.below(8),
                    _ => random.below(256) as u8,
                };
            }
            let name = format!("changed-{index}-{round}.{extension}");
            world.site.add(&name, damaged);
            if let Ok(texture) = world.try_load::<Texture>(name.as_str()).await {
                let size: usize = lengths(&world, &texture).iter().sum();
                assert!(size < 1 << 20, "{name}");
                world.unload(&name).await;
            }
        }
    }
    take_warnings();
}

/// wgpu and WebGPU only create textures of whole blocks. Their smaller levels can need more blocks than the file has.
#[async_test]
async fn sizes_that_split_blocks_are_filled_up() {
    let mut world = ready(&ALL).await;
    // 66, 33, 16, 8, 4, 2 and 1 pixels, which are 17, 9, 4, 2, 1, 1 and 1 blocks.
    let sizes = [17, 9, 4, 2, 1, 1, 1].map(|blocks| blocks * blocks * 8);
    let mut file = ktx([0, 0, 0x83f1], (66, 66), &sizes, false);
    // The level of 16 pixels, each block with its number.
    let start = 72 + 4 + sizes[0] + 4 + sizes[1] + 4;
    for (number, block) in file[start..start + sizes[2]].chunks_mut(8).enumerate() {
        block.fill(number as u8);
    }
    world.site.add("odd@2x.ktx", file);
    let texture: Texture = world.load("odd@2x.ktx").await;
    let descriptor = world.describe(&texture);
    assert_eq!((descriptor.width, descriptor.height), (68, 68));
    assert_eq!(descriptor.mip_level_count, 7);
    assert_eq!(world.size(&texture), (33.0, 33.0));
    let frame = texture.frame().frame;
    assert_eq!(frame, Some(Rectangle::new(0.0, 0.0, 33.0, 33.0)));
    // 68, 34, 17, 8, 4, 2 and 1 pixels
    let filled = [17, 9, 5, 2, 1, 1, 1].map(|blocks| blocks * blocks * 8);
    assert_eq!(lengths(&world, &texture), filled);
    let blocks: Vec<u8> = levels(&world, &texture)[2]
        .chunks(8)
        .map(|block| block[0])
        .collect();
    let expected = [
        0, 1, 2, 3, 3, //
        4, 5, 6, 7, 7, //
        8, 9, 10, 11, 11, //
        12, 13, 14, 15, 15, //
        12, 13, 14, 15, 15,
    ];
    assert_eq!(blocks, expected);
}

#[async_test]
async fn resolutions_do_not_change_the_pixels() {
    let mut world = ready(&ALL).await;
    for (name, bytes) in [
        ("a@2x.astc", astc((4, 4), (16, 8))),
        ("a@2x.dds", dds(*b"DXT1", (16, 8), &[64])),
        ("a@2x.ktx", ktx([0, 0, 0x83f1], (16, 8), &[64], false)),
        ("a@2x.ktx2", ktx2(133, (16, 8), &[64], false)),
    ] {
        world.site.add(name, bytes);
        let texture: Texture = world.load(name).await;
        let descriptor = world.describe(&texture);
        assert_eq!((descriptor.width, descriptor.height), (16, 8), "{name}");
        assert_eq!(world.size(&texture), (8.0, 4.0), "{name}");
        assert_eq!(texture.frame().frame, None);
    }
    world.site.add("b@2x.dds", dds(*b"DXT1", (16, 8), &[64]));
    let data = AssetData::new()
        .with("resolution", 4)
        .with("scaleMode", "nearest")
        .with("autoGenerateMipmaps", true);
    let asset = rpixi::assets::UnresolvedAsset::from("b@2x.dds").with_data(data);
    let texture: Texture = world.load(asset).await;
    assert_eq!(world.size(&texture), (4.0, 2.0));
    let descriptor = world.describe(&texture);
    assert_eq!(descriptor.mip_level_count, 1);
    assert!(!descriptor.generate_mipmaps);
    let nearest = rpixi_core::interface::ScaleMode::Nearest;
    assert_eq!(descriptor.style.mag_filter, nearest);

    world.unload("b@2x.dds").await;
    assert!(!world.is_alive(&texture));
}

#[test]
fn urls_say_which_format_they_have() {
    let assets = World::new().assets;
    for (url, format, resolution) in [
        ("image.astc", "astc", 1.0),
        ("image.test.astc", "astc", 1.0),
        (
            "https://cdn.example.com/image.astc?v=1#texture",
            "astc",
            1.0,
        ),
        ("image.astc.ktx", "astc", 1.0),
        ("image.bc3.dds?v=1#texture", "bc3", 1.0),
        ("image.etc2.ktx2", "etc2", 1.0),
        ("image.ktx", "ktx", 1.0),
        // The parser of PixiJS leaves this open, and the resolver takes the extension.
        ("image.unknown.ktx", "ktx", 1.0),
        ("my-image@0.5x.bc3.ktx", "bc3", 0.5),
        ("image.test@2x.astc", "astc", 2.0),
    ] {
        assets.add(url);
        let resolved = assets.resolve(url);
        assert_eq!(resolved.src, url);
        assert_eq!(resolved.format.as_deref(), Some(format), "{url}");
        assert_eq!(resolved.resolution, Some(resolution), "{url}");
    }
}

#[test]
fn preferred_formats_are_chosen_by_the_name_of_the_file() {
    let assets = World::new().assets;
    let order = PreferOrder::new(&["bc3", "astc", "png", "webp"], &[1.0]);
    assets.prefer(order.with_priority(&["format"]));
    for (name, last) in [
        ("ktx", ["my-image.astc.ktx", "my-image.bc3.ktx"]),
        ("dds", ["my-image.astc.dds", "my-image.bc3.dds"]),
        ("both", ["my-image.astc.ktx", "my-image.bc3.dds"]),
    ] {
        let others = ["my-image.png", "my-image.webp", "my-image.s3tc.ktx"];
        let files: Vec<&str> = others.into_iter().chain(last).collect();
        assets.add((name, files));
        assert_eq!(assets.resolve(name).src, last[1]);
    }
}

const FILES: [&str; 5] = ["a.png", "a.bc3.dds", "a.bc7.dds", "a.astc", "a.etc2.ktx"];

#[async_test]
async fn files_that_the_gpu_supports_are_preferred() {
    use TextureCompression::{Astc, Bc, Etc2};
    for (supported, expected) in [
        (&[Bc, Etc2, Astc][..], "a.bc7.dds"),
        (&[Etc2, Astc], "a.astc"),
        (&[Etc2], "a.etc2.ktx"),
        (&[], "a.png"),
    ] {
        let world = ready(supported).await;
        world.assets.add(("a", FILES));
        let src = world.assets.resolve("a").src.clone();
        assert!(src.ends_with(expected), "{supported:?}: {src}");
    }
    // Nobody has told what the GPU supports.
    let world = World::ready().await;
    world.assets.add(("a", FILES));
    assert!(world.assets.resolve("a").src.ends_with("a.png"));
    // What the application prefers comes after that, as in PixiJS.
    let mut world = World::new();
    world.assets.set_texture_compressions(&[Etc2]);
    let options = AssetsOptions {
        texture_preference: TexturePreference {
            format: vec!["webp".to_owned()],
            ..TexturePreference::default()
        },
        ..AssetsOptions::default()
    };
    world.init(options).await.unwrap();
    world.assets.add(("a", ["a.png", "a.webp"]));
    assert!(world.assets.resolve("a").src.ends_with("a.webp"));
    world.assets.add(("b", ["b.webp", "b.etc2.ktx"]));
    assert!(world.assets.resolve("b").src.ends_with("b.etc2.ktx"));
}

#[async_test]
async fn another_gpu_changes_which_files_are_preferred() {
    let mut world = ready(&[TextureCompression::Bc]).await;
    world.site.add("b.bc3.dds", dds(*b"DXT5", (4, 4), &[16]));
    world.site.add("b.astc", astc((4, 4), (4, 4)));
    world.assets.add(("a", FILES));
    world.assets.add(("b", ["b.astc", "b.bc3.dds"]));
    let order = PreferOrder::new(&["webp"], &[2.0]);
    world.assets.prefer(order);
    assert!(world.assets.resolve("a").src.ends_with("a.bc7.dds"));

    world
        .assets
        .set_texture_compressions(&[TextureCompression::Astc]);
    // Loading waits for the new preferences.
    let texture: Texture = world.load("b").await;
    assert!(world.origin(&texture).ends_with("b.astc"));
    assert!(world.assets.resolve("a").src.ends_with("a.astc"));

    world.assets.set_texture_compressions(&[]);
    world.update();
    assert!(world.assets.resolve("a").src.ends_with("a.png"));
    assert_eq!(take_warnings(), [""; 0]);
}

#[async_test]
async fn unloading_uses_the_file_chosen_before_the_gpu_changed() {
    for bundle in [false, true] {
        let mut world = ready(&[TextureCompression::Bc]).await;
        world.site.add("b.bc3.dds", dds(*b"DXT5", (4, 4), &[16]));
        world.site.add("b.astc", astc((4, 4), (4, 4)));
        let files = ("b", ["b.astc", "b.bc3.dds"]);
        let texture: Texture = if bundle {
            world.assets.add_bundle("pack", [files]);
            let loading = world.assets.load_bundle("pack", Default::default());
            world.wait(loading).await.unwrap().get("b").unwrap()
        } else {
            world.assets.add(files);
            world.load("b").await
        };
        let old_src = world.origin(&texture);
        assert!(old_src.ends_with("b.bc3.dds"));
        world
            .assets
            .set_texture_compressions(&[TextureCompression::Astc]);
        world.update();
        assert!(world.assets.resolve("b").src.ends_with("b.astc"));
        // The new choice has been loaded independently, so it must stay alive.
        let other: Texture = world.load("b.astc").await;
        if bundle {
            let unloading = world.assets.unload_bundle("pack");
            world.wait(unloading).await.unwrap();
        } else {
            world.unload("b").await;
        }
        assert!(!world.is_alive(&texture));
        assert!(!world.assets.has(&old_src));
        assert!(!world.assets.has("b"));
        assert!(!world.assets.has("pack-b"));
        assert!(world.is_alive(&other));
        assert!(world.assets.has("b.astc"));
        assert!(world.load::<Texture>("b").await.same_as(&other));
        assert_eq!(take_warnings(), [""; 0]);
    }
}

#[async_test]
async fn unloading_waits_for_the_file_chosen_by_the_old_gpu() {
    let mut world = ready(&[TextureCompression::Bc]).await;
    world.site.add("b.bc3.dds", dds(*b"DXT5", (4, 4), &[16]));
    world.assets.add(("b", ["b.astc", "b.bc3.dds"]));
    world.site.pause();
    let loading = world.assets.load::<Texture>("b");
    world.update();
    // The new GPU prefers ASTC but can still finish decoding the pending BC file.
    world.assets.set_texture_compressions(&ALL);
    let unloading = world.assets.unload("b");
    world.update();
    assert!(world.assets.resolve("b").src.ends_with("b.astc"));
    assert!(!unloading.is_finished());
    world.site.resume();
    world.wait(unloading).await.unwrap();
    let texture = world.wait(loading).await.unwrap();
    assert!(!world.is_alive(&texture));
    assert!(!world.assets.has("b"));
    take_warnings();
}

#[async_test]
async fn unloading_releases_both_versions_if_the_alias_was_loaded_again() {
    let mut world = ready(&[TextureCompression::Bc]).await;
    world.site.add("b.bc3.dds", dds(*b"DXT5", (4, 4), &[16]));
    world.site.add("b.astc", astc((4, 4), (4, 4)));
    world.assets.add(("b", ["b.astc", "b.bc3.dds"]));
    let old: Texture = world.load("b").await;
    world
        .assets
        .set_texture_compressions(&[TextureCompression::Astc]);
    let new: Texture = world.load("b").await;
    assert_ne!(old.source(), new.source());
    world.unload("b").await;
    assert!(!world.is_alive(&old));
    assert!(!world.is_alive(&new));
    assert!(!world.assets.has("b"));
    assert!(world.textures.is_empty());
    take_warnings();
}

#[async_test]
async fn formats_that_the_gpu_lacks_are_errors() {
    let mut world = ready(&[TextureCompression::Bc]).await;
    for (name, bytes, format) in [
        ("a.astc", astc((5, 5), (66, 66)), "Astc"),
        ("a.ktx", ktx([0, 0, 0x9274], (4, 4), &[8], false), "Etc2"),
        ("a.ktx2", ktx2(157, (4, 4), &[16], false), "Astc"),
    ] {
        let error = error_of(&mut world, name, bytes).await;
        assert!(is_unsupported(&error, format), "{name}: {error}");
    }
    world.site.add("a.dds", dds(*b"DXT1", (4, 4), &[8]));
    world.load::<Texture>("a.dds").await;
    // Files in these containers are not always compressed.
    world.site.add("b.ktx2", ktx2(37, (1, 1), &[4], false));
    world.load::<Texture>("b.ktx2").await;

    world.assets.set_texture_compressions(&[]);
    let error = error_of(&mut world, "no-bc.dds", dds(*b"DXT1", (4, 4), &[8])).await;
    assert!(is_unsupported(&error, "Bc1"), "{error}");
}

/// The files of the upstream tests, which are only in the downloaded sources.
#[cfg(not(target_arch = "wasm32"))]
#[async_test]
async fn upstream_files_can_be_read() {
    use TextureFormat as F;
    let folder = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../reference/pixijs/src/compressed-textures/__tests__/textures"
    );
    if !std::path::Path::new(folder).exists() {
        println!("skipped, there are no sources of PixiJS in reference/");
        return;
    }
    let astc = |block| F::Astc { block, srgb: true };
    let mut world = ready(&ALL).await;
    for (name, size, format, count) in [
        ("test.dxt1.dds", 64, F::Bc1RgbaUnorm, 1),
        ("test.dxt1.mipmap.dds", 64, F::Bc1RgbaUnorm, 7),
        ("test.dxt3.dds", 64, F::Bc2RgbaUnorm, 1),
        ("test.dxt3.mipmap.dds", 64, F::Bc2RgbaUnorm, 7),
        ("test.dxt5.dds", 64, F::Bc3RgbaUnorm, 1),
        ("test.dxt5.mipmap.dds", 64, F::Bc3RgbaUnorm, 7),
        ("test.bc4.dds", 64, F::Bc4RUnorm, 1),
        ("test.bc4.mipmap.dds", 64, F::Bc4RUnorm, 7),
        ("test.bc5.dds", 64, F::Bc5RgUnorm, 1),
        ("test.bc5.mipmap.dds", 64, F::Bc5RgUnorm, 7),
        ("test.bc7.dds", 64, F::Bc7RgbaUnorm, 1),
        ("test.rgba8.dds", 64, F::Bgra8Unorm, 1),
        ("test.rgba8.mipmap.dds", 64, F::Bgra8Unorm, 7),
        (
            "test.astc.ktx",
            64,
            F::Astc {
                block: AstcBlock::B4x4,
                srgb: false,
            },
            1,
        ),
        ("test.astc.4x4.ktx", 66, astc(AstcBlock::B4x4), 1),
        ("test.astc.5x5.ktx", 66, astc(AstcBlock::B5x5), 1),
        ("test.astc.12x12.ktx", 66, astc(AstcBlock::B12x12), 1),
        ("test.bc1.ktx", 66, F::Bc1RgbaUnormSrgb, 1),
        ("test.bc3.ktx", 66, F::Bc3RgbaUnormSrgb, 1),
        ("test.etc2.ktx", 66, F::Etc2Rgba8UnormSrgb, 1),
        ("test.RGBA8.ktx", 66, F::Rgba8UnormSrgb, 1),
        ("test.bc3.mipmap.ktx", 128, F::Bc3RgbaUnorm, 8),
    ] {
        let bytes = std::fs::read(format!("{folder}/{name}")).unwrap();
        world.site.add(name, bytes);
        let texture: Texture = world.load(name).await;
        assert_eq!(world.size(&texture), (size as f32, size as f32), "{name}");
        let descriptor = world.describe(&texture);
        assert_eq!(descriptor.format, format, "{name}");
        assert_eq!(descriptor.mip_level_count, count, "{name}");
        assert_eq!(descriptor.alpha_mode, AlphaMode::Straight);
    }
}

#[cfg(not(feature = "basis"))]
#[async_test]
async fn basis_needs_the_opt_in_decoder() {
    let mut world = ready(&ALL).await;
    let error = error_of(&mut world, "demo.basis", vec![0; 100]).await;
    assert!(is_unsupported(&error, "feature `basis`"), "{error}");
}

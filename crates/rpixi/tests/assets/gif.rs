// Ported from PixiJS v8.24.0 src/gif/__tests__/{GifAsset,GifSource}.test.ts
// (MIT, see THIRD_PARTY_NOTICES.md).

use std::rc::Rc;

#[cfg(not(target_arch = "wasm32"))]
use pollster::test as async_test;
use rpixi::assets::{
    AssetData, AssetError, AssetLimits, GifSource, TextureOptions, UnresolvedAsset,
};
use rpixi_core::interface::{ScaleMode, TextureContent, TextureLibrary};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::{wasm_bindgen_test as async_test, wasm_bindgen_test as test};

use super::facade::base64;
use super::support::World;

use crate::gif_fixture::{PALETTE, patches};

fn assert_source(source: &GifSource, textures: &TextureLibrary) {
    assert_eq!(source.total_frames(), 5);
    assert_eq!(source.delays_ms(), [40., 20., 30., 100., 10.]);
    assert_eq!(source.duration_ms(), 200.);
    // Previous restores the red first frame. Background clears the
    // entire screen, including pixels outside the small blue patch.
    let expected = ["RRR..R", "RRG.GR", "RRRB.R", ".....G", "R....G"];
    assert_frames(source, textures, &expected);
}

fn assert_frames(source: &GifSource, textures: &TextureLibrary, expected: &[&str]) {
    assert_eq!(source.total_frames(), expected.len());
    for (texture, expected) in source.textures().iter().zip(expected) {
        let frame = textures.get(texture.source()).unwrap();
        let TextureContent::Pixels(levels) = frame.content() else {
            panic!()
        };
        let expected: Vec<u8> = expected
            .bytes()
            .flat_map(|pixel| match pixel {
                b'R' => [255, 0, 0, 255],
                b'G' => [0, 255, 0, 255],
                b'B' => [0, 0, 255, 255],
                _ => [0; 4],
            })
            .collect();
        assert_eq!(levels[0], expected);
    }
}

#[test]
fn source_composes_transparent_patches_and_restores_each_canvas() {
    let mut textures = TextureLibrary::default();
    let source = GifSource::from_bytes(&mut textures, &patches()).unwrap();
    assert_source(&source, &textures);
    assert_eq!((source.width(), source.height()), (3., 2.));
    for texture in source.textures() {
        let desc = textures.get(texture.source()).unwrap().descriptor();
        assert_eq!(desc.style.mag_filter, ScaleMode::Linear);
        assert_eq!(desc.resolution, 1.);
    }
    let ids = source.textures().to_vec();
    source.destroy(&mut textures);
    source.destroy(&mut textures);
    assert!(
        ids.iter()
            .all(|texture| !textures.contains(texture.source()))
    );
    assert!(source.frames().is_none());
    assert_eq!(
        (source.width(), source.height(), source.total_frames()),
        (0., 0., 0)
    );
    assert_eq!(source.duration_ms(), 0.);
}

#[test]
fn every_frame_inherits_the_source_options() {
    let mut textures = TextureLibrary::default();
    let options = TextureOptions::default()
        .with_resolution(2.)
        .with_scale_mode(ScaleMode::Nearest);
    let source = GifSource::with_options(
        &mut textures,
        &patches(),
        &options.into(),
        AssetLimits::default(),
    )
    .unwrap();
    assert_source(&source, &textures);
    assert_eq!((source.width(), source.height()), (1.5, 1.));
    for texture in source.textures() {
        let desc = textures.get(texture.source()).unwrap().descriptor();
        assert_eq!(desc.style.mag_filter, ScaleMode::Nearest);
        assert_eq!(desc.resolution, 2.);
    }
}

#[test]
fn empty_truncated_or_excessive_gifs_leave_no_partial_textures() {
    let mut textures = TextureLibrary::default();
    let bytes = patches();
    for length in 0..bytes.len() {
        assert!(GifSource::from_bytes(&mut textures, &bytes[..length]).is_err());
    }
    for limits in [
        AssetLimits {
            image_pixels: 29,
            ..AssetLimits::default()
        },
        AssetLimits {
            image_side: 2,
            ..AssetLimits::default()
        },
        AssetLimits {
            file_bytes: bytes.len() as u64 - 1,
            ..AssetLimits::default()
        },
    ] {
        assert!(matches!(
            GifSource::with_options(&mut textures, &bytes, &AssetData::new(), limits),
            Err(AssetError::TooLarge { .. })
        ));
    }
    let mut outside = bytes;
    // The first image starts after the header, global palette and first extension.
    let marker = 13 + PALETTE.len() + 8;
    assert_eq!(outside[marker], b',');
    outside[marker + 1] = 1;
    assert!(GifSource::from_bytes(&mut textures, &outside).is_err());
    assert_eq!(textures.len(), 0);
}

#[async_test]
async fn aliases_and_data_urls_release_every_texture_on_unload() {
    let mut world = World::ready().await;
    let bytes = patches();
    let urls = [
        "test.gif".to_owned(),
        format!("data:image/gif;base64,{}", base64(&bytes)),
    ];
    world.site.add("test.gif", bytes);
    for url in urls {
        let source: Rc<GifSource> = world
            .load(UnresolvedAsset::new(url).with_alias("test"))
            .await;
        assert_source(&source, &world.textures);
        assert!(Rc::ptr_eq(&source, &world.assets.get("test").unwrap()));
        let frames = source.textures().to_vec();
        world.unload("test").await;
        assert!(world.assets.get::<Rc<GifSource>>("test").is_none());
        assert!(frames.iter().all(|t| !world.textures.contains(t.source())));
        assert_eq!(source.total_frames(), 0);
    }
}

#[async_test]
async fn missing_control_uses_fps_but_an_explicit_zero_delay_uses_100_ms() {
    let mut bytes = patches();
    let at = 13 + PALETTE.len();
    assert_eq!(&bytes[at..at + 3], &[0x21, 0xf9, 4]);
    bytes.drain(at..at + 8);
    let mut world = World::ready().await;
    world.site.add("plain.gif", bytes);
    let asset = UnresolvedAsset::new("plain.gif").with_data(AssetData::new().with("fps", 15));
    let source: Rc<GifSource> = world.load(asset).await;
    assert_eq!(source.delays_ms(), [1000. / 15., 20., 30., 100., 10.]);
    let second = world.textures.get(source.textures()[1].source()).unwrap();
    let TextureContent::Pixels(levels) = second.content() else {
        panic!()
    };
    assert_eq!(&levels[0][..8], &[0; 8]);
    world.unload("plain.gif").await;
    assert_eq!(world.textures.len(), 0);
}

#[test]
fn missing_later_control_repeats_the_last_delay_transparency_and_disposal() {
    let mut bytes = patches();
    let at = bytes
        .windows(3)
        .enumerate()
        .filter(|(_, marker)| *marker == [0x21, 0xf9, 4])
        .nth(1)
        .unwrap()
        .0;
    bytes.drain(at..at + 8);
    let mut textures = TextureLibrary::default();
    let source = GifSource::from_bytes(&mut textures, &bytes).unwrap();
    // The second frame now keeps the first frame's 40 ms delay and Keep disposal.
    // Transparent indices leave the red pixels intact. Frame three keeps the green.
    assert_eq!(source.delays_ms(), [40., 40., 30., 100., 10.]);
    assert_frames(
        &source,
        &textures,
        &["RRR..R", "RRG.GR", "RRGBGR", ".....G", "R....G"],
    );
}

#[async_test]
async fn losing_one_frame_invalidates_the_asset_and_releases_its_other_frames() {
    let mut world = World::ready().await;
    world.site.add("test.gif", patches());
    let source: Rc<GifSource> = world.load("test.gif").await;
    world.textures.destroy(source.textures()[2].source());
    world.update();
    assert!(world.assets.get::<Rc<GifSource>>("test.gif").is_none());
    assert_eq!(source.total_frames(), 0);
    assert_eq!(world.textures.len(), 0);
    let again: Rc<GifSource> = world.load("test.gif").await;
    assert_source(&again, &world.textures);
    assert!(!Rc::ptr_eq(&source, &again));
}

#[test]
fn invalid_timing_rolls_back_frame_allocations() {
    let mut bytes = patches();
    let at = 13 + PALETTE.len();
    bytes.drain(at..at + 8);
    let mut textures = TextureLibrary::default();
    for fps in [0., -1., 1e-300] {
        let data = AssetData::new().with("fps", fps);
        assert!(
            GifSource::with_options(&mut textures, &bytes, &data, AssetLimits::default()).is_err()
        );
        assert_eq!(textures.len(), 0);
    }
}

#[test]
fn corrupt_headers_and_data_can_be_rejected_without_leaking_a_frame() {
    let mut textures = TextureLibrary::default();
    let limits = AssetLimits {
        image_pixels: 1000,
        ..AssetLimits::default()
    };
    let bytes = patches();
    for index in 0..bytes.len() {
        for mask in [1, 0x80, 0xff] {
            let mut damaged = bytes.clone();
            damaged[index] ^= mask;
            if let Ok(source) =
                GifSource::with_options(&mut textures, &damaged, &AssetData::new(), limits)
            {
                source.destroy(&mut textures);
            }
            assert_eq!(textures.len(), 0);
        }
    }
}

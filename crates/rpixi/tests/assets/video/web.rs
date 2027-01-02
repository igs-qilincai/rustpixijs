// Ported from PixiJS v8.24.0 src/assets/__tests__/loadVideo.test.ts and
// src/rendering/renderers/shared/texture/__tests__/VideoSource.test.ts
// (MIT, see THIRD_PARTY_NOTICES.md).

use std::rc::Rc;
use std::task::{Context, Poll, Waker};

use rpixi::assets::{
    AssetData, AssetError, AssetLimits, Assets, Platform, UnresolvedAsset, VideoSource, WebPlatform,
};
use rpixi_core::interface::{Texture, TextureContent, TextureLibrary};
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::JsFuture;
use wasm_bindgen_test::wasm_bindgen_test as test;
use web_sys::{Event, HtmlVideoElement};

use crate::facade::base64;
use crate::support::World;

const MP4: &[u8] = include_bytes!("../../fixtures/cards.mp4");
const WEBM: &[u8] = include_bytes!("../../fixtures/cards.webm");

fn paused() -> AssetData {
    AssetData::new().with("autoPlay", false)
}

fn element() -> HtmlVideoElement {
    web_sys::window()
        .unwrap()
        .document()
        .unwrap()
        .create_element("video")
        .unwrap()
        .dyn_into()
        .unwrap()
}

fn color(video: &VideoSource, textures: &TextureLibrary, expected: [u8; 4]) {
    let frame = textures.get(video.texture().source()).unwrap();
    let TextureContent::Pixels(levels) = frame.content() else {
        panic!()
    };
    assert_eq!(levels[0].len(), 16 * 16 * 4);
    for pixel in levels[0].as_chunks::<4>().0 {
        for (&actual, want) in pixel.iter().zip(expected) {
            assert!(
                actual.abs_diff(want) <= 4,
                "{pixel:?} expected {expected:?}"
            );
        }
    }
}

#[test]
async fn files_preload_seek_and_release_the_element_url_and_texture() {
    for (name, mime, bytes) in [
        ("cards.mp4", "video/mp4", MP4),
        ("cards.webm", "video/webm", WEBM),
        ("cards.mp4?some=param", "video/mp4", MP4),
    ] {
        assert!(WebPlatform::new().supports_video(mime));
        let mut world = World::ready().await;
        world.site.add(name.split('?').next().unwrap(), bytes);
        let asset = UnresolvedAsset::new(name)
            .with_data(paused().with("preload", true).with("updateFPS", 30));
        let loaded: Texture = world.load(asset).await;
        let source: Rc<VideoSource> = world.assets.get(name).unwrap();
        assert!(loaded.same_as(&source.texture()));
        assert!(source.auto_update());
        assert_eq!(source.update_fps(), 30.);
        source.set_update_fps(20.);
        assert_eq!(source.update_fps(), 20.);
        assert_eq!(source.mime_type(), Some(mime));
        assert!(source.is_ready() && source.is_valid());
        assert_eq!((source.width(), source.height()), (16., 16.));
        assert_eq!(source.duration(), 1.5);
        assert!(matches!(
            std::pin::pin!(source.load())
                .as_mut()
                .poll(&mut Context::from_waker(Waker::noop())),
            Poll::Ready(Ok(()))
        ));
        let element = source.element().unwrap().clone();
        let url = element.src();
        assert!(url.starts_with("blob:"));
        color(&source, &world.textures, [255, 0, 0, 255]);
        for (time, expected) in [
            (0.75, [0, 255, 0, 255]),
            (1.25, [0, 0, 255, 255]),
            (0.25, [255, 0, 0, 255]),
            (2., [0, 0, 255, 255]),
        ] {
            source.seek(time).await.unwrap();
            assert!(!element.seeking());
            source.refresh(&mut world.textures).unwrap();
            color(&source, &world.textures, expected);
        }
        world.unload(name).await;
        assert!(!world.textures.contains(loaded.source()));
        assert!(!source.is_ready() && !source.is_valid());
        assert!(element.paused());
        assert!(element.get_attribute("src").is_none());
        assert!(source.element().is_none());
        let fetch = web_sys::window().unwrap().fetch_with_str(&url);
        assert!(JsFuture::from(fetch).await.is_err());
        assert!(source.load().await.is_err());
    }
}

#[test]
async fn data_urls_use_the_same_decoding_path_and_cache_as_files() {
    for (mime, bytes) in [("video/mp4", MP4), ("video/webm", WEBM)] {
        let assets = Assets::new();
        let mut textures = TextureLibrary::default();
        let url = format!("data:{mime};base64,{}", base64(bytes));
        let asset = UnresolvedAsset::new(url.as_str()).with_data(paused());
        let loaded = assets.load::<Rc<VideoSource>>(asset);
        let video = assets.complete(&mut textures, loaded).await.unwrap();
        assert_eq!(video.mime_type(), Some(mime));
        assert!(
            assets
                .get::<Texture>(&url)
                .unwrap()
                .same_as(&video.texture())
        );
        video.load().await.unwrap();
        video.seek_and_refresh(&mut textures, 0.75).await.unwrap();
        color(&video, &textures, [0, 255, 0, 255]);
        assets
            .complete(&mut textures, assets.unload(&url))
            .await
            .unwrap();
        assert!(textures.is_empty());
    }
}

#[test]
async fn an_error_resolves_load_and_playing_without_dimensions_is_not_ready() {
    let video = element();
    video.set_src(&format!("data:video/webm;base64,{}", base64(b"invalid")));
    let mut textures = TextureLibrary::default();
    let source = VideoSource::from_element(
        &mut textures,
        video.clone(),
        &paused().with("autoLoad", false),
    )
    .unwrap();
    video.dispatch_event(&Event::new("play").unwrap()).unwrap();
    assert_eq!((source.width(), source.height()), (0., 0.));
    assert!(!source.is_ready() && !source.is_valid());
    assert!(source.refresh(&mut textures).is_err());
    assert!(matches!(
        source.load().await,
        Err(AssetError::Invalid { .. })
    ));
    assert!(video.error().is_some());
    source.destroy(&mut textures);
    assert!(textures.is_empty());
    assert!(video.get_attribute("src").is_some());
}

#[test]
async fn cancelling_a_seek_detaches_listeners_and_destroy_wakes_pending_work() {
    let mut world = World::ready().await;
    world.site.add("file.webm", WEBM);
    let video: Rc<VideoSource> = world
        .load(UnresolvedAsset::new("file.webm").with_data(paused()))
        .await;
    let mut cx = Context::from_waker(Waker::noop());
    {
        let mut seek = std::pin::pin!(video.seek(0.75));
        assert!(seek.as_mut().poll(&mut cx).is_pending());
    }
    video
        .seek_and_refresh(&mut world.textures, 1.25)
        .await
        .unwrap();
    color(&video, &world.textures, [0, 0, 255, 255]);
    let mut seek = std::pin::pin!(video.seek(0.25));
    assert!(seek.as_mut().poll(&mut cx).is_pending());
    video.destroy(&mut world.textures);
    assert!(matches!(seek.await, Err(AssetError::Cancelled)));
    world.update();
    assert!(world.assets.get::<Texture>("file.webm").is_none());
}

#[test]
async fn invalid_media_and_oversized_frames_leave_no_assets_or_textures() {
    let mut world = World::ready().await;
    world.site.add("invalid.mp4", b"not a video".as_slice());
    assert!(world.try_load::<Texture>("invalid.mp4").await.is_err());
    world.assets.set_limits(AssetLimits {
        image_side: 8,
        ..Default::default()
    });
    world.site.add("large.webm", WEBM);
    let error = world.try_load::<Texture>("large.webm").await.unwrap_err();
    assert!(matches!(error.cause(), AssetError::TooLarge { .. }));
    assert!(world.textures.is_empty());
}

#[test]
async fn destroying_after_canplay_or_seeked_before_the_next_poll_wins() {
    let mut textures = TextureLibrary::default();
    let element = element();
    element.set_src(&format!("data:video/webm;base64,{}", base64(WEBM)));
    let video = VideoSource::from_element(
        &mut textures,
        element.clone(),
        &paused().with("autoLoad", false),
    )
    .unwrap();
    let mut cx = Context::from_waker(Waker::noop());
    let mut load = std::pin::pin!(video.load());
    assert!(load.as_mut().poll(&mut cx).is_pending());
    // Playback starts after canplay. The load future is deliberately not
    // polled during that interval. The caller keeps the element alive.
    JsFuture::from(element.play().unwrap()).await.unwrap();
    element.pause().unwrap();
    assert!(video.is_ready());
    video.destroy(&mut textures);
    assert!(matches!(load.await, Err(AssetError::Cancelled)));
    assert!(!video.is_valid());
    assert_eq!((video.width(), video.height()), (0., 0.));

    let video = VideoSource::from_element(&mut textures, element.clone(), &paused()).unwrap();
    video.load().await.unwrap();
    let mut seek = std::pin::pin!(video.seek(0.75));
    assert!(seek.as_mut().poll(&mut cx).is_pending());
    element
        .dispatch_event(&Event::new("seeked").unwrap())
        .unwrap();
    video.destroy(&mut textures);
    assert!(matches!(seek.await, Err(AssetError::Cancelled)));
    assert!(textures.is_empty());
}

#[test]
fn external_frames_keep_their_id_and_reject_bad_sizes_and_targets() {
    use rpixi_core::interface::{Payload, TextureDescriptor, TextureError, TextureFormat};
    let mut textures = TextureLibrary::default();
    let image = Payload::new(1);
    let mut descriptor = TextureDescriptor::new(4, 2);
    descriptor.format = TextureFormat::R8Unorm;
    assert_eq!(
        textures.create_external_image(descriptor, image.clone()),
        Err(TextureError::ExternalImage)
    );
    let descriptor = TextureDescriptor::new(4, 2);
    let id = textures
        .create_external_image(descriptor.clone(), image.clone())
        .unwrap();
    let before = textures.get(id).unwrap().revision();
    assert!(
        textures
            .set_external_image(id, 0, 2, image.clone())
            .is_err()
    );
    assert!(textures.resize_target(id, 3, 1).is_err());
    assert_eq!(before, textures.get(id).unwrap().revision());
    textures
        .set_external_image(id, 4, 2, image.clone())
        .unwrap();
    assert_ne!(before, textures.get(id).unwrap().revision());
    textures.replace(id, 1, 1, vec![1; 4]).unwrap();
    assert!(matches!(
        textures.get(id).unwrap().content(),
        TextureContent::Pixels(_)
    ));
    textures
        .set_external_image(id, 4, 2, image.clone())
        .unwrap();
    assert_eq!(textures.get(id).unwrap().descriptor(), &descriptor);
    assert!(matches!(
        textures.get(id).unwrap().content(),
        TextureContent::External(_)
    ));
    let target = textures.create_target(descriptor).unwrap();
    assert!(textures.set_external_image(target, 4, 2, image).is_err());
    assert_eq!(
        textures.get(target).unwrap().content(),
        &TextureContent::Gpu
    );
}

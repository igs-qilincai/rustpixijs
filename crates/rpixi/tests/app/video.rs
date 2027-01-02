// Desktop video playback accepts frames decoded by the application.

use rpixi::app::App;
use rpixi::assets::VideoSource;
use rpixi_core::interface::CaptureOptions;
use rpixi_core::scene::Sprite;
use rpixi_render::wgpu::Backends;

use crate::drawing::{TIMEOUT, on_all_backends, options, rows};

async fn successive_uploads_change_every_sprite_using_the_texture(backends: Backends) {
    let mut app = App::open(options(backends)).await.unwrap();
    let mut cx = app.context();
    let video =
        VideoSource::from_rgba(&mut cx.scene.textures, 2, 1, [255, 0, 0, 255].repeat(2)).unwrap();
    let stage = cx.app.stage();
    for y in [0., 1.] {
        let node = cx.scene.create(Sprite::new(video.texture()));
        cx.scene.set_position(node, [0., y]).unwrap();
        cx.scene.add_child(stage, node).unwrap();
    }
    let capture = CaptureOptions {
        width: 2,
        height: 2,
        clear: [0.; 4],
        transform: None,
        antialias: false,
        timeout: TIMEOUT,
    };
    for (next, expected) in [
        (None, "RR"),
        (Some([0, 255, 0, 255]), "GG"),
        (Some([0, 0, 255, 255]), "BB"),
    ] {
        if let Some(color) = next {
            video
                .upload(&mut cx.scene.textures, 2, 1, color.repeat(2))
                .unwrap();
        }
        let image = cx.capture(stage, 1., &capture).await.unwrap();
        assert_eq!(rows(&image), [expected, expected]);
        assert!(cx.app.wgpu().unwrap().gpu().take_errors().is_empty());
    }
    video.destroy(&mut cx.scene.textures);
}

on_all_backends!(successive_uploads_change_every_sprite_using_the_texture);

#[cfg(target_arch = "wasm32")]
mod media {
    use std::rc::Rc;

    use rpixi::assets::{AssetData, UnresolvedAsset};
    use rpixi_core::interface::{Payload, Renderer, TextureContent};
    use rpixi_render::WgpuRenderer;
    use rpixi_render::registry::ManualClock;
    use rpixi_render::texture::WebVideo;
    use wasm_bindgen_futures::JsFuture;

    use super::*;

    async fn seek_then_capture_a_known_browser_video_frame(backends: Backends) {
        let clock = ManualClock::default();
        let mut settings = options(backends);
        // A screenless frame updates the scene but never uploads a texture.
        settings.renderer.screen = Some(crate::canvas::new_canvas().into());
        settings.renderer.clock = Rc::new(clock.clone());
        let mut app = App::open(settings).await.unwrap();
        let capture = CaptureOptions {
            width: 16,
            height: 16,
            clear: [0.; 4],
            transform: None,
            antialias: false,
            timeout: TIMEOUT,
        };
        for (name, bytes) in [
            (
                "cards.mp4",
                include_bytes!("../fixtures/cards.mp4").as_slice(),
            ),
            (
                "cards.webm",
                include_bytes!("../fixtures/cards.webm").as_slice(),
            ),
        ] {
            let mut cx = app.context();
            let assets = cx.app.assets.clone();
            assets.add_file(name, bytes);
            let data = AssetData::new()
                .with("autoPlay", false)
                .with("autoUpdate", false)
                .with("loop", true);
            let loading =
                assets.load::<Rc<VideoSource>>(UnresolvedAsset::new(name).with_data(data));
            let source = assets
                .complete(&mut cx.scene.textures, loading)
                .await
                .unwrap();
            let texture = source.texture();
            assert_eq!(
                matches!(
                    cx.scene.textures.get(texture.source()).unwrap().content(),
                    TextureContent::External(_)
                ),
                backends == Backends::BROWSER_WEBGPU
            );
            let node = cx.scene.create(Sprite::new(texture.clone()));
            let stage = cx.app.stage();
            cx.scene.add_child(stage, node).unwrap();
            for (time, expected) in [
                (0.75, [0u8, 255, 0, 255]),
                (1.25, [0, 0, 255, 255]),
                (0.25, [255, 0, 0, 255]),
            ] {
                source
                    .seek_and_refresh(&mut cx.scene.textures, time)
                    .await
                    .unwrap();
                let image = cx.capture(node, 1., &capture).await.unwrap();
                for pixel in image.pixels.as_chunks::<4>().0 {
                    for (&actual, want) in pixel.iter().zip(expected) {
                        assert!(actual.abs_diff(want) <= 4, "{name} at {time}s: {pixel:?}");
                    }
                }
            }
            let video = source.element().unwrap();
            assert!(!source.auto_update());
            JsFuture::from(video.play().unwrap()).await.unwrap();
            source.seek(0.75).await.unwrap();
            assert!(!video.paused());
            let before = cx.scene.textures.get(texture.source()).unwrap().revision();
            let renderer = cx.app.wgpu().unwrap();
            renderer.take_stats();
            let tick = |app: &mut App| {
                clock.advance(25.);
                let frame = app.frame().unwrap();
                assert!(frame.is_presented);
                let report = frame.report;
                assert!(report.errors.is_empty(), "{report:?}");
                let renderer = app.context().app.wgpu().unwrap();
                assert!(renderer.gpu().take_errors().is_empty());
                renderer.take_stats().texture_uploads
            };
            assert_eq!(tick(&mut app), 0);
            assert_eq!(
                app.context()
                    .scene
                    .textures
                    .get(texture.source())
                    .unwrap()
                    .revision(),
                before
            );
            source.set_auto_update(true);
            source.set_update_fps(20.);
            assert_eq!(tick(&mut app), 0);
            assert_eq!(tick(&mut app), 1);
            let cx = app.context();
            assert_ne!(
                cx.scene.textures.get(texture.source()).unwrap().revision(),
                before
            );
            cx.scene.destroy(node).unwrap();
            assets
                .complete(&mut cx.scene.textures, assets.unload(name))
                .await
                .unwrap();
            assert_eq!(tick(&mut app), 0);
            assert!(video.paused());
            assert!(!app.context().scene.textures.contains(texture.source()));
            assert_eq!(app.context().app.ticker.count(), 0);
        }
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    async fn one_webgpu_video_rebuilds_after_gc_and_also_draws_on_webgl2() {
        let clock = ManualClock::default();
        let mut settings = options(Backends::BROWSER_WEBGPU);
        settings.renderer.clock = Rc::new(clock.clone());
        settings.renderer.max_idle_ms = Some(5.);
        let mut app = App::open(settings).await.unwrap();
        let mut other = WgpuRenderer::new(options(Backends::GL).renderer)
            .await
            .unwrap();
        let mut cx = app.context();
        let assets = cx.app.assets.clone();
        assets.add_file(
            "copy.mp4",
            include_bytes!("../fixtures/cards.mp4").as_slice(),
        );
        let data = AssetData::new()
            .with("autoPlay", false)
            .with("autoGenerateMipmaps", true);
        let loading =
            assets.load::<Rc<VideoSource>>(UnresolvedAsset::new("copy.mp4").with_data(data));
        let source = assets
            .complete(&mut cx.scene.textures, loading)
            .await
            .unwrap();
        let id = source.texture().source();
        let sprite = cx.scene.create(Sprite::new(id));
        let capture = CaptureOptions {
            width: 16,
            height: 16,
            clear: [0.; 4],
            transform: None,
            antialias: false,
            timeout: TIMEOUT,
        };
        let renderer = cx.app.wgpu().unwrap();
        assert!(cx.scene.textures.render_color(id, 0, 0).is_err());
        renderer.take_stats();
        let before = cx.scene.textures.get(id).unwrap().revision();
        source.seek(0.75).await.unwrap();
        assert_eq!(before, cx.scene.textures.get(id).unwrap().revision());
        source.refresh(&mut cx.scene.textures).unwrap();
        assert_ne!(before, cx.scene.textures.get(id).unwrap().revision());
        assert_eq!(renderer.take_stats().texture_uploads, 0);
        let first = renderer.texture(&cx.scene.textures, id).unwrap();
        assert_eq!(first.mip_level_count(), 5);
        let stats = renderer.take_stats();
        assert_eq!(
            (stats.texture_uploads, stats.uploaded_bytes),
            (1, 16 * 16 * 4)
        );
        assert_eq!(renderer.texture(&cx.scene.textures, id).unwrap(), first);
        assert_eq!(renderer.take_stats().texture_uploads, 0);
        clock.advance(6.);
        renderer.collect_garbage();
        assert_ne!(renderer.texture(&cx.scene.textures, id).unwrap(), first);
        assert_eq!(renderer.take_stats().texture_uploads, 1);
        for (seconds, color) in [(0.75, [0, 255, 0, 255]), (1.25, [0, 0, 255, 255])] {
            source
                .seek_and_refresh(&mut cx.scene.textures, seconds)
                .await
                .unwrap();
            let webgpu = cx.capture(sprite, 1., &capture).await.unwrap();
            let mut frame = cx.scene.render_frame().unwrap();
            let gl = other.capture(&mut frame, &capture).await.unwrap();
            for image in [webgpu, gl] {
                for pixel in image.pixels.as_chunks::<4>().0 {
                    assert!(
                        pixel.iter().zip(color).all(|(v, w)| v.abs_diff(w) <= 4),
                        "{pixel:?}"
                    );
                }
            }
        }
        let renderer = cx.app.wgpu().unwrap();
        // A renderer must reject missing or malformed data without marking a copy as current.
        let unavailable = WebVideo::new(source.element().unwrap().clone(), || None);
        cx.scene
            .textures
            .set_external_image(id, 16, 16, Payload::new(unavailable))
            .unwrap();
        assert!(other.texture(&cx.scene.textures, id).is_none());
        source.refresh(&mut cx.scene.textures).unwrap();
        assert!(other.texture(&cx.scene.textures, id).is_some());
        cx.scene
            .textures
            .set_external_image(id, 16, 16, Payload::new(1))
            .unwrap();
        assert!(renderer.texture(&cx.scene.textures, id).is_none());
        source.refresh(&mut cx.scene.textures).unwrap();
        assert!(renderer.texture(&cx.scene.textures, id).is_some());
        assert!(renderer.gpu().take_errors().is_empty());
        assert!(other.gpu().take_errors().is_empty());
        assets
            .complete(&mut cx.scene.textures, assets.unload("copy.mp4"))
            .await
            .unwrap();
        assert!(renderer.texture(&cx.scene.textures, id).is_none());
        assert!(other.texture(&cx.scene.textures, id).is_none());
        assert!(source.refresh(&mut cx.scene.textures).is_err());
    }

    on_all_backends!(seek_then_capture_a_known_browser_video_frame);
}

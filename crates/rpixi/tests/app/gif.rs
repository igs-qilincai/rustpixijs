// Exercises the upload and unload behavior of PixiJS v8.24.0
// src/gif/__tests__/GifAsset.test.ts (MIT, see THIRD_PARTY_NOTICES.md).

use std::rc::Rc;

use rpixi::app::App;
use rpixi::assets::GifSource;
use rpixi_core::interface::{CaptureOptions, RenderError};
use rpixi_core::scene::Sprite;
use rpixi_render::wgpu::Backends;

use crate::drawing::{TIMEOUT, on_all_backends, options, rows};
use crate::gif_fixture::patches;

async fn uploaded_gif_frames_survive_until_unload(backends: Backends) {
    let mut app = App::open(options(backends)).await.unwrap();
    let mut cx = app.context();
    let assets = cx.app.assets.clone();
    assets.add_file("patches.gif", patches());
    let loading = assets.load::<Rc<GifSource>>("patches.gif");
    let source = assets
        .complete(&mut cx.scene.textures, loading)
        .await
        .unwrap();
    let first = source.textures()[0].source();
    let options = CaptureOptions {
        width: 3,
        height: 2,
        clear: [0.; 4],
        transform: None,
        antialias: false,
        timeout: TIMEOUT,
    };
    let stage = cx.app.stage();
    cx.capture(stage, 1., &options).await.unwrap();
    let before = cx.app.wgpu().unwrap().stats().live_textures;
    let expected = [
        ["RRR", "..R"],
        ["RRG", ".GR"],
        ["RRR", "B.R"],
        ["...", "..G"],
        ["R..", "..G"],
    ];
    for (texture, pixels) in source.textures().iter().zip(expected) {
        let node = cx.scene.create(Sprite::new(texture.clone()));
        let drawn = cx.capture(node, 1., &options).await.unwrap();
        assert_eq!(rows(&drawn), pixels);
        cx.scene.destroy(node).unwrap();
    }
    assert_eq!(cx.app.wgpu().unwrap().stats().live_textures, before + 5);
    assets
        .complete(&mut cx.scene.textures, assets.unload("patches.gif"))
        .await
        .unwrap();
    cx.capture(stage, 1., &options).await.unwrap();
    let renderer = cx.app.wgpu().unwrap();
    assert_eq!(renderer.stats().live_textures, before);
    let result = renderer
        .read_texture(&cx.scene.textures, first, None, TIMEOUT)
        .await;
    assert!(matches!(result, Err(RenderError::Gpu(_))));
    assert!(renderer.gpu().take_errors().is_empty());
}

async fn gif_preparation_uploads_the_whole_sequence_before_playback(backends: Backends) {
    use std::task::{Context, Poll, Waker};

    use rpixi_render::registry::ManualClock;

    let clock = ManualClock::default();
    let mut settings = options(backends);
    settings.renderer.clock = Rc::new(clock.clone());
    let mut app = App::open(settings).await.unwrap();
    let mut cx = app.context();
    let source = Rc::new(GifSource::from_bytes(&mut cx.scene.textures, &patches()).unwrap());
    let node = cx.gif_sprite(source, Default::default()).unwrap();
    let mut done = cx.prepare().add(node).upload();
    for uploads in [4, 1] {
        clock.advance(16.);
        let report = app.frame().unwrap().report;
        assert!(report.errors.is_empty(), "{report:?}");
        assert_eq!(
            app.context()
                .app
                .wgpu()
                .unwrap()
                .take_stats()
                .texture_uploads,
            uploads
        );
    }
    assert!(matches!(
        done.as_mut().poll(&mut Context::from_waker(Waker::noop())),
        Poll::Ready(Ok(()))
    ));
    let capture = CaptureOptions {
        width: 3,
        height: 2,
        clear: [0.; 4],
        transform: None,
        antialias: false,
        timeout: TIMEOUT,
    };
    app.context().app.animations.gif_mut(node).unwrap().play();
    // A partial first frame, then step through every boundary and wrap.
    for (ms, expected) in [
        (20., ["RRR", "..R"]),
        (20., ["RRG", ".GR"]),
        (20., ["RRR", "B.R"]),
        (30., ["...", "..G"]),
        (100., ["R..", "..G"]),
        (10., ["RRR", "..R"]),
    ] {
        clock.advance(ms);
        let report = app.frame().unwrap().report;
        assert!(report.errors.is_empty(), "{report:?}");
        let mut cx = app.context();
        let image = cx.capture(node, 1., &capture).await.unwrap();
        assert_eq!(rows(&image), expected);
        let renderer = cx.app.wgpu().unwrap();
        assert_eq!(renderer.take_stats().texture_uploads, 0);
        assert!(renderer.gpu().take_errors().is_empty());
    }
}

on_all_backends!(
    uploaded_gif_frames_survive_until_unload,
    gif_preparation_uploads_the_whole_sequence_before_playback
);

mod playback;

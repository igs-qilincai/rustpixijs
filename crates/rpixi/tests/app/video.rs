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

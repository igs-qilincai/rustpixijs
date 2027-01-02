// Ported from PixiJS v8.24.0 examples/sprite_video_texture.ts (MIT, see THIRD_PARTY_NOTICES.md).
use rpixi::app::Context;
use rpixi::assets::VideoSource;
use rpixi::events::{Cursor, EventType, SceneEvents};
use rpixi_core::graphics::Graphics;
use rpixi_core::interface::{EventMode, FillStyle, NodeId, Texture};
use rpixi_core::scene::Sprite;

use crate::demo::{Demo, DemoApp, DemoResult};

pub const DEMO: Demo = Demo::new("sprite_video_texture", start);

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    let screen = demo.screen();
    let g = Graphics::new();
    g.context()
        .round_rect(0., 0., 100., 100., 10.)
        .fill(FillStyle::new(0xffffff, 0.5))
        .begin_path()
        .move_to(36., 30.)
        .line_to(36., 70.)
        .line_to(70., 50.)
        .close_path()
        .fill(0xffffff);
    let button = cx.scene.create(g);
    cx.scene.set_position(
        button,
        [(screen.width - 100.) / 2., (screen.height - 100.) / 2.],
    )?;
    cx.scene.set_event_mode(button, EventMode::Static)?;
    cx.scene.set_cursor(button, Cursor::Pointer)?;
    cx.scene.add_child(demo.stage(), button)?;
    load(cx, demo, button);
    Ok(())
}

fn bind_button(cx: &mut Context<'_>, demo: &DemoApp, button: NodeId, video: Texture) -> DemoResult {
    // The video clock runs from startup. Tapping reveals the current frame.
    let screen = demo.screen();
    let stage = demo.stage();
    demo.on_event(cx, button, EventType::PointerTap, move |cx, _| {
        cx.scene.destroy(button)?;
        let sprite = cx.scene.create(Sprite::new(video.clone()));
        cx.scene.set_size(sprite, [screen.width, screen.height])?;
        cx.scene.add_child(stage, sprite)?;
        Ok(())
    })?;
    Ok(())
}

#[cfg(target_arch = "wasm32")]
fn load(cx: &mut Context<'_>, demo: &DemoApp, button: NodeId) {
    use rpixi::assets::{AssetData, UnresolvedAsset};
    use std::rc::Rc;

    let url = DemoApp::reference("rpixi-local/video-picture-only.mp4");
    let source = UnresolvedAsset::new(url).with_data(
        AssetData::new()
            .with("autoPlay", false)
            .with("autoUpdate", false),
    );
    let video = cx.app.assets.load::<Rc<VideoSource>>(source);
    let app = demo.clone();
    demo.wait_for(cx, video, move |cx, source| {
        bind_button(cx, &app, button, source.texture())?;
        let video = source.clone();
        app.on_video_seek(move |seconds| {
            let video = video.clone();
            async move { video.seek(seconds).await }
        });
        app.on_tick(cx, move |cx, _| {
            source.refresh(&mut cx.scene.textures)?;
            Ok(())
        });
        Ok(())
    });
}

#[cfg(not(target_arch = "wasm32"))]
use desktop::load;

#[cfg(not(target_arch = "wasm32"))]
mod desktop {
    use super::*;
    use std::cell::Cell;
    use std::rc::Rc;

    const WIDTH: u32 = 416;
    const HEIGHT: u32 = 240;

    fn url(i: u32) -> String {
        DemoApp::reference(&format!("rpixi-local/video-gpu/{i:04}.rgba"))
    }

    // The local movie has 901 frames. Presentation timestamps are 100 units
    // apart on a clock of 2997 units per second. Playback stops on the last.
    fn index(seconds: f64) -> u32 {
        ((seconds * 2997. / 100.).floor() as u32).min(900)
    }

    pub(super) fn load(cx: &mut Context<'_>, demo: &DemoApp, button: NodeId) {
        let files = cx.app.assets.context();
        let first = files.fetch(&url(0));
        let app = demo.clone();
        demo.wait_for(cx, first, move |cx, bytes| {
            let source =
                VideoSource::from_rgba(&mut cx.scene.textures, WIDTH, HEIGHT, bytes.into_vec())?;
            bind_button(cx, &app, button, source.texture())?;
            let pending = Rc::new(Cell::new(None));
            let next = pending.clone();
            let last = Rc::new(Cell::new(0));
            app.on_video_seek(move |seconds| {
                let files = files.clone();
                let next = next.clone();
                let last = last.clone();
                async move {
                    let frame = index(seconds);
                    if frame != last.get() {
                        let bytes = files.fetch(&url(frame)).await?;
                        next.set(Some(bytes));
                        last.set(frame);
                    }
                    Ok(())
                }
            });
            app.on_tick(cx, move |cx, _| {
                if let Some(bytes) = pending.take() {
                    source.upload(&mut cx.scene.textures, WIDTH, HEIGHT, bytes.into_vec())?;
                }
                Ok(())
            });
            Ok(())
        });
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use crate::player::input::InputKind;
        use crate::player::tests::{event, open};
        use rpixi_core::interface::TextureContent;
        use rpixi_core::math::Point;

        #[test]
        fn timestamps_select_the_preceding_frame_and_stop_at_the_end() {
            for (step, frame) in [
                (0, 0),
                (2, 0),
                (3, 1),
                (10, 4),
                (60, 29),
                (120, 59),
                (1800, 899),
                (1802, 900),
                (3600, 900),
            ] {
                assert_eq!(index(f64::from(step) / 60.), frame);
            }
        }

        #[test]
        fn a_tap_reveals_the_current_frame_and_uploads_stay_in_the_tick() {
            let setup = |cx: &mut Context<'_>, demo: &DemoApp| {
                for n in 0..5 {
                    let pixels = vec![n as u8; (WIDTH * HEIGHT * 4) as usize];
                    cx.app.assets.add_file(&url(n), pixels);
                }
                start(cx, demo).unwrap();
                let stage = demo.stage();
                let button = cx.scene.children(stage)[0];
                let mut count = 0;
                demo.on_tick(cx, move |cx, _| {
                    count += 1;
                    assert_eq!(cx.scene.children(stage).len(), 1);
                    assert_eq!(cx.scene.contains(button), count < 10);
                    if count >= 10 {
                        let sprite = cx.scene.children(stage)[0];
                        assert!(cx.scene.view::<Sprite>(sprite).is_some());
                        assert_eq!(cx.scene.size(sprite).unwrap(), Point::new(800., 600.));
                    }
                    Ok(())
                });
                Ok(())
            };
            let tap = event(10, InputKind::Tap, Some([400., 300.]));
            let mut player = open(setup, 1, vec![tap]);
            let key = player
                .app()
                .context()
                .scene
                .textures
                .iter()
                .next()
                .unwrap()
                .0;
            let current = |cx: Context<'_>| {
                let texture = cx.scene.textures.get(key).unwrap();
                let TextureContent::Pixels(levels) = texture.content() else {
                    panic!()
                };
                levels[0][0]
            };
            let mut previous = 0;
            for step in 1..=10 {
                pollster::block_on(player.prepare(step)).unwrap();
                assert_eq!(current(player.app().context()), previous);
                player.frame().unwrap();
                previous = ((step - 1) / 2) as u8;
                assert_eq!(current(player.app().context()), previous);
                player
                    .app()
                    .context()
                    .app
                    .assets
                    .remove_file(&url(previous.into()));
            }
            assert!(pollster::block_on(player.prepare(11)).is_err());
        }
    }
}

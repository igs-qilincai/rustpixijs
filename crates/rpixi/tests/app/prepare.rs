//! Ported from PixiJS v8.24.0 src/prepare/__tests__/PrepareSystem.test.ts
//! (MIT, see THIRD_PARTY_NOTICES.md).

use std::task::{Context as TaskContext, Poll, Waker};

use rpixi::app::{AnimationFrames, Context, PrepareError, PrepareItem};
use rpixi_core::graphics::{Graphics, GraphicsContext};
use rpixi_core::interface::{LocalFuture, NodeId, NodeKind, Texture, TextureDescriptor, TextureId};
use rpixi_core::objects::{Mesh, plane_geometry};
use rpixi_core::scene::{Scene, Sprite};

fn source(scene: &mut Scene, red: u8) -> TextureId {
    scene
        .textures
        .create(TextureDescriptor::new(1, 1), vec![red, 0, 0, 255])
        .unwrap()
}

fn animation(cx: &mut Context<'_>, sources: &[TextureId]) -> NodeId {
    let frames = sources
        .iter()
        .copied()
        .map(Texture::from)
        .collect::<Vec<_>>();
    cx.animated_sprite(AnimationFrames::new(frames).unwrap(), Default::default())
}

fn poll(
    done: &mut LocalFuture<'static, Result<(), PrepareError>>,
) -> Poll<Result<(), PrepareError>> {
    done.as_mut()
        .poll(&mut TaskContext::from_waker(Waker::noop()))
}

mod logic {
    use std::num::NonZeroUsize;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::task::Wake;

    use rpixi::app::DestroyOptions;
    use rpixi::app::testing::Opening;
    use rpixi_core::interface::{RenderError, Shader, ShaderSource};
    use rpixi_core::math::Point;
    use rpixi_core::objects::{
        MeshPlane, MeshRope, NineSliceSprite, PerspectiveMesh, TilingSprite,
    };
    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test as test;

    use super::*;
    use crate::support::Stand;

    #[test]
    fn sources_textures_drawings_and_children_in_tree_order() {
        let mut stand = Stand::new();
        let mut cx = stand.app.context();
        let a = source(cx.scene, 1);
        let b = source(cx.scene, 2);
        let root = cx.scene.create(NodeKind::Container);
        let sprite = cx.scene.create(Sprite::new(a));
        let context = GraphicsContext::new();
        let drawing = cx.scene.create(Graphics::from_context(context.clone()));
        cx.scene.add_child(root, sprite).unwrap();
        cx.scene.add_child(root, drawing).unwrap();
        cx.scene.set_visible(root, false).unwrap();
        let mut prepare = cx.prepare();
        prepare.add(root).add(Texture::from(b)).add(a).add(&context);
        assert_eq!(prepare.queue().len(), 5);
        prepare.dedupe();
        let items = prepare.queue();
        assert_eq!(items.len(), 3);
        assert!(matches!(items[0],PrepareItem::Texture(id) if id == a));
        assert!(
            matches!(&items[1], PrepareItem::Graphics(weak) if weak.upgrade().unwrap().same_as(&context))
        );
        assert!(matches!(items[2],PrepareItem::Texture(id) if id == b));
    }

    #[test]
    fn adjacent_sources_and_animated_frames_share_one_upload() {
        let mut stand = Stand::new();
        let mut cx = stand.app.context();
        let [a, b, c] = [1, 2, 3].map(|n| source(cx.scene, n));
        let sprite = animation(&mut cx, &[a, a, b, c, b]);
        let tiles = cx.scene.create_view(TilingSprite::new(a, 16., 16.));
        let slice = cx.scene.create_view(NineSliceSprite::new(c, 16., 16.));
        let mut prepare = cx.prepare();
        prepare.add(sprite).add(tiles).add(slice);
        assert_eq!(prepare.queue().len(), 7);
        let mut done = prepare.upload();
        assert_eq!(prepare.queue().len(), 3);
        for (item, expected) in prepare.queue().iter().zip([a, b, c]) {
            assert!(matches!(item, PrepareItem::Texture(id) if *id == expected));
        }
        assert!(poll(&mut done).is_pending());
        stand.step(16.);
        assert!(matches!(poll(&mut done), Poll::Ready(Ok(()))));
        assert_eq!(
            stand
                .app
                .context()
                .app
                .animations
                .get(sprite)
                .unwrap()
                .current_frame(),
            0
        );
    }

    #[test]
    fn textured_meshes_share_a_source_but_custom_shaders_keep_their_view() {
        let mut stand = Stand::new();
        let mut cx = stand.app.context();
        let a = source(cx.scene, 1);
        let sprite = cx.scene.create(Sprite::new(a));
        let geometry = plane_geometry([1., 1.], [2, 2]).unwrap();
        let mesh = cx.scene.create_view(Mesh::new(geometry.clone(), a));
        let plane = MeshPlane::new(a, &cx.scene.textures).unwrap();
        let plane = cx.scene.create_view(plane);
        let points = vec![Point::ZERO, Point::new(1., 0.)];
        let rope = MeshRope::new(a, &cx.scene.textures, points).unwrap();
        let rope = cx.scene.create_view(rope);
        let perspective = cx.scene.create_view(PerspectiveMesh::new(a));
        let mut custom = PerspectiveMesh::new(a);
        custom.mesh.shader = Some(Shader::new(ShaderSource::new("custom", "")));
        let custom = cx.scene.create_view(custom);
        let mut empty = Mesh::new(geometry, a);
        empty.texture = None;
        let empty = cx.scene.create_view(empty);
        let mut prepare = cx.prepare();
        for node in [mesh, plane, rope, perspective, sprite, custom, empty] {
            prepare.add(node);
        }
        assert_eq!(prepare.queue().len(), 7);
        prepare.dedupe();
        let items = prepare.queue();
        assert_eq!(items.len(), 3);
        assert!(matches!(items[0], PrepareItem::Texture(id) if id == a));
        assert!(matches!(items[1], PrepareItem::View(id) if id == custom));
        assert!(matches!(items[2], PrepareItem::View(id) if id == empty));
    }

    #[test]
    fn twelve_sources_need_three_actual_ticks() {
        let mut stand = Stand::new();
        let mut cx = stand.app.context();
        let sources: Vec<_> = (0..12).map(|i| source(cx.scene, i)).collect();
        assert!(matches!(
            poll(&mut cx.prepare().upload()),
            Poll::Ready(Ok(()))
        ));
        for id in sources {
            cx.prepare().add(id);
        }
        stand.step(16.);
        let mut cx = stand.app.context();
        assert_eq!(cx.prepare().queue().len(), 12);
        assert_eq!(cx.prepare().uploads_per_frame().get(), 4);
        let mut done = cx.prepare().upload();
        cx.app.ticker.stop();
        stand.step(16.);
        stand.app.context().app.ticker.start();
        stand.step(0.);
        for waiting in [12, 8, 4] {
            assert_eq!(stand.app.context().prepare().queue().len(), waiting);
            assert!(poll(&mut done).is_pending());
            stand.step(16.);
        }
        assert!(stand.app.context().prepare().queue().is_empty());
        assert!(matches!(poll(&mut done), Poll::Ready(Ok(()))));
    }

    #[derive(Default)]
    struct Signal(AtomicUsize);

    impl Wake for Signal {
        fn wake(self: Arc<Self>) {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }

    #[test]
    fn later_additions_delay_every_waiter_and_wake_them_once() {
        let mut stand = Stand::new();
        let mut uploads = Vec::new();
        let signal = Arc::new(Signal::default());
        let waker = Waker::from(signal.clone());
        for n in 0..10 {
            let mut cx = stand.app.context();
            let texture = source(cx.scene, n);
            let mut prepare = cx.prepare();
            prepare.set_uploads_per_frame(NonZeroUsize::new(2).unwrap());
            let mut done = prepare.add(texture).upload();
            assert!(
                done.as_mut()
                    .poll(&mut TaskContext::from_waker(&waker))
                    .is_pending()
            );
            uploads.push(done);
        }
        for remaining in [8, 6, 4, 2] {
            stand.step(16.);
            assert_eq!(stand.app.context().prepare().queue().len(), remaining);
            assert_eq!(signal.0.load(Ordering::SeqCst), 0);
        }
        let mut cx = stand.app.context();
        let extra = source(cx.scene, 255);
        cx.prepare().add(extra).add(extra);
        stand.step(16.);
        assert_eq!(stand.app.context().prepare().queue().len(), 1);
        assert_eq!(signal.0.load(Ordering::SeqCst), 0);
        stand.step(16.);
        assert_eq!(signal.0.load(Ordering::SeqCst), 10);
        for mut done in uploads {
            assert!(matches!(poll(&mut done), Poll::Ready(Ok(()))));
        }
    }

    #[test]
    fn deleting_queued_graphics_or_a_source_does_not_strand_the_batch() {
        let mut stand = Stand::new();
        let mut cx = stand.app.context();
        let root = cx.scene.create(NodeKind::Container);
        let graphics = Graphics::new();
        graphics.rect(0., 0., 10., 10.).fill(0xff0000);
        let weak = graphics.context().downgrade();
        let drawing = cx.scene.create(graphics);
        cx.scene.add_child(root, drawing).unwrap();
        let removed = source(cx.scene, 1);
        let kept = source(cx.scene, 2);
        let mut done = cx.prepare().add(root).add(removed).add(kept).upload();
        cx.scene.destroy(root).unwrap();
        cx.scene.textures.destroy(removed);
        assert!(!weak.is_alive());
        stand.step(16.);
        assert!(matches!(poll(&mut done), Poll::Ready(Ok(()))));
        assert!(stand.app.context().prepare().queue().is_empty());
    }

    #[test]
    fn cancelling_or_destroying_the_app_wakes_every_pending_upload() {
        for end in 0..4 {
            let mut stand = Stand::new();
            let mut cx = stand.app.context();
            let context = GraphicsContext::new();
            let weak = context.downgrade();
            let mut first = cx.prepare().add(context).upload();
            let mut second = cx.prepare().upload();
            assert!(weak.is_alive());
            match end {
                0 => cx.prepare().cancel(),
                1 => drop(stand.app.destroy(&DestroyOptions::default())),
                2 => drop(stand.app),
                _ => {
                    cx.app.exit();
                    stand.step(16.);
                }
            }
            assert!(!weak.is_alive());
            for done in [&mut first, &mut second] {
                assert!(matches!(
                    poll(done),
                    Poll::Ready(Err(PrepareError::Cancelled))
                ));
            }
        }
    }

    #[test]
    fn device_loss_reaches_all_waiters_and_stops_the_queue() {
        let mut stand = Stand::new();
        let mut cx = stand.app.context();
        let id = source(cx.scene, 1);
        let mut first = cx.prepare().add(id).upload();
        let mut second = cx.prepare().upload();
        stand.devices.set_opening(Opening::Waits);
        stand.devices.lose("during upload");
        stand.step(16.);
        for done in [&mut first, &mut second] {
            assert!(matches!(
                poll(done),
                Poll::Ready(Err(PrepareError::Render(RenderError::Lost(_))))
            ));
        }
        assert!(stand.app.context().prepare().queue().is_empty());
        stand.devices.set_opening(Opening::Works);
        stand.app.run_tasks();
        let mut retry = stand.app.context().prepare().add(id).upload();
        stand.step(16.);
        assert!(matches!(poll(&mut retry), Poll::Ready(Ok(()))));
    }

    #[test]
    fn a_view_error_stops_the_batch_and_leaves_the_scene_reusable() {
        use rpixi_core::bounds::Bounds;
        use rpixi_core::interface::{EmitContext, Structure, UpdateContext, ValidateContext, View};

        struct Broken;
        impl View for Broken {
            fn bounds(&self) -> Bounds {
                Bounds::default()
            }
            fn validate(&mut self, ctx: &mut ValidateContext<'_>) -> Structure {
                ctx.report("view failed to load");
                Structure::Unchanged
            }
            fn emit(&self, _: &mut EmitContext<'_>) {}
            fn update(&self, _: &mut UpdateContext<'_>) {}
        }
        let mut stand = Stand::new();
        let mut cx = stand.app.context();
        let broken = cx.scene.create_view(Broken);
        let pending = GraphicsContext::new();
        let weak = pending.downgrade();
        let mut first = cx.prepare().add(broken).add(pending).upload();
        let mut second = cx.prepare().upload();
        stand.step(16.);
        for done in [&mut first, &mut second] {
            let Poll::Ready(Err(PrepareError::View(error))) = poll(done) else {
                panic!("expected a failed view")
            };
            assert_eq!(error.node, Some(broken));
            assert!(error.to_string().contains("view failed to load"));
        }
        assert!(!weak.is_alive());
        let mut cx = stand.app.context();
        cx.scene.destroy(broken).unwrap();
        assert!(cx.prepare().queue().is_empty());
        let drawing = GraphicsContext::new();
        drawing.rect(0., 0., 10., 10.).fill(0);
        let mut retry = cx.prepare().add(&drawing).upload();
        stand.step(16.);
        assert!(matches!(poll(&mut retry), Poll::Ready(Ok(()))));
        let cx = stand.app.context();
        let node = cx.scene.create(Graphics::from_context(drawing));
        cx.scene.add_child(cx.app.stage(), node).unwrap();
        assert_eq!(stand.step(16.).report.counters.triangulations, 0);
    }
}

mod gpu {
    use std::rc::Rc;

    use rpixi::app::App;
    use rpixi_core::interface::CaptureOptions;
    use rpixi_render::registry::ManualClock;
    use rpixi_render::stats::RenderStats;
    use rpixi_render::wgpu::Backends;

    use super::*;
    use crate::drawing::{TIMEOUT, on_all_backends, options};

    async fn open(backends: Backends) -> (App, ManualClock) {
        let clock = ManualClock::default();
        let mut options = options(backends);
        options.renderer.clock = Rc::new(clock.clone());
        options.renderer.resolution = 2.;
        (App::open(options).await.unwrap(), clock)
    }

    fn stats(app: &mut App) -> RenderStats {
        let renderer = app.context().app.wgpu().unwrap();
        assert!(renderer.gpu().take_errors().is_empty());
        renderer.take_stats()
    }

    fn tick(app: &mut App, clock: &ManualClock) -> RenderStats {
        clock.advance(16.);
        let report = app.frame().unwrap().report;
        assert!(report.errors.is_empty(), "{report:?}");
        stats(app)
    }

    const fn image(width: u32, height: u32) -> CaptureOptions {
        CaptureOptions {
            width,
            height,
            clear: [0.; 4],
            transform: None,
            antialias: false,
            timeout: TIMEOUT,
        }
    }

    async fn all_frames_are_uploaded_in_three_ticks(backends: Backends) {
        let (mut app, clock) = open(backends).await;
        let mut cx = app.context();
        let ids: Vec<_> = (1..=12).map(|i| source(cx.scene, i * 16)).collect();
        let node = animation(&mut cx, &ids);
        let mut done = cx.prepare().add(node).add(ids[4]).upload();
        for remaining in [8, 4, 0] {
            assert!(poll(&mut done).is_pending());
            let stats = tick(&mut app, &clock);
            assert_eq!(stats.texture_uploads, 4, "{stats:?}");
            assert_eq!(app.context().prepare().queue().len(), remaining);
        }
        assert!(matches!(poll(&mut done), Poll::Ready(Ok(()))));
        for frame in 0..12 {
            let mut cx = app.context();
            let animated = cx.app.animations.get_mut(node).unwrap();
            animated.goto_and_stop(cx.scene, frame).unwrap();
            let data = cx.capture(node, 2., &image(2, 2)).await.unwrap();
            assert_eq!(data.pixels, [16 * (frame as u8 + 1), 0, 0, 255].repeat(4));
            assert_eq!(stats(&mut app).texture_uploads, 0);
        }
    }

    // Safe to describe on the CPU. The renderer must reject the allocation
    // before issuing an invalid command on this device.
    fn oversized_target(cx: &mut Context<'_>) -> TextureId {
        let width = cx.app.wgpu().unwrap().gpu().max_texture_size() + 1;
        cx.scene
            .textures
            .create_target(TextureDescriptor::new(width, 1))
            .unwrap()
    }

    async fn an_unbatched_mesh_reports_a_failed_upload_and_can_retry(backends: Backends) {
        use rpixi_core::objects::MeshBatchMode;

        let (mut app, clock) = open(backends).await;
        let mut cx = app.context();
        let oversized = oversized_target(&mut cx);
        let mut mesh = Mesh::new(plane_geometry([1., 1.], [2, 2]).unwrap(), oversized);
        mesh.batch_mode = MeshBatchMode::NoBatch;
        let node = cx.scene.create_view(mesh);
        let mut done = cx.prepare().add(node).upload();
        tick(&mut app, &clock);
        assert!(
            matches!(poll(&mut done), Poll::Ready(Err(PrepareError::Texture(id))) if id == oversized)
        );

        let mut cx = app.context();
        let valid = source(cx.scene, 137);
        cx.scene.view_mut::<Mesh>(node).unwrap().texture = Some(valid.into());
        let mut retry = cx.prepare().add(node).upload();
        assert_eq!(tick(&mut app, &clock).texture_uploads, 1);
        assert!(matches!(poll(&mut retry), Poll::Ready(Ok(()))));
        let data = app.context().capture(node, 2., &image(2, 2)).await.unwrap();
        assert_eq!(data.pixels, [137, 0, 0, 255].repeat(4));
        assert_eq!(stats(&mut app).texture_uploads, 0);
    }

    async fn source_uploads_do_not_require_sprite_sampling(backends: Backends) {
        use rpixi_core::graphics::BatchMode;
        use rpixi_core::interface::{RenderError, TextureFormat, TextureShape};

        let (mut app, clock) = open(backends).await;
        let mut cx = app.context();
        // R32Float can be uploaded even on devices where it cannot use linear sampling.
        let float = TextureDescriptor {
            format: TextureFormat::R32Float,
            ..TextureDescriptor::new(1, 1)
        };
        let array = TextureDescriptor {
            shape: TextureShape::D2Array { layers: 2 },
            ..TextureDescriptor::new(1, 1)
        };
        let a = cx
            .scene
            .textures
            .create(float, 1_f32.to_ne_bytes().to_vec())
            .unwrap();
        let b = cx.scene.textures.create(array, vec![255; 8]).unwrap();
        let mut done = cx.prepare().add(a).add(b).upload();
        let stats = tick(&mut app, &clock);
        assert!(matches!(poll(&mut done), Poll::Ready(Ok(()))));
        assert_eq!(stats.texture_uploads, 2, "{stats:?}");
        let mut done = app.context().prepare().add(a).add(b).upload();
        let stats = tick(&mut app, &clock);
        assert!(matches!(poll(&mut done), Poll::Ready(Ok(()))));
        assert_eq!(stats.texture_uploads, 0, "{stats:?}");

        let mut cx = app.context();
        let oversized = oversized_target(&mut cx);
        let mut done = cx.prepare().add(oversized).upload();
        tick(&mut app, &clock);
        assert!(
            matches!(poll(&mut done), Poll::Ready(Err(PrepareError::Texture(id))) if id == oversized)
        );

        let cx = app.context();
        let direct = PrepareItem::Texture(oversized).upload(cx.app.renderer(), cx.scene, 2.);
        assert!(matches!(
            direct,
            Err(PrepareError::Render(RenderError::Gpu(_)))
        ));
        for mode in [BatchMode::Batch, BatchMode::NoBatch] {
            let drawing = GraphicsContext::new();
            drawing.set_batch_mode(mode).texture(
                &Texture::from(oversized),
                0xffffff,
                0.,
                0.,
                Some(1.),
                Some(1.),
            );
            let mut done = app.context().prepare().add(drawing).upload();
            tick(&mut app, &clock);
            assert!(
                matches!(
                    poll(&mut done),
                    Poll::Ready(Err(PrepareError::Render(RenderError::Gpu(_))))
                ),
                "{mode:?}"
            );
        }
        let mut retry = app.context().prepare().add(a).add(b).upload();
        tick(&mut app, &clock);
        assert!(matches!(poll(&mut retry), Poll::Ready(Ok(()))));
    }

    on_all_backends!(
        all_frames_are_uploaded_in_three_ticks,
        an_unbatched_mesh_reports_a_failed_upload_and_can_retry,
        source_uploads_do_not_require_sprite_sampling
    );

    #[cfg(feature = "text")]
    mod text {
        use rpixi_text::font::FontDescriptor;
        use rpixi_text::style::TextStyle;
        use rpixi_text::text::Text;

        use super::*;

        fn label(value: &str) -> Text {
            Text::new(
                value,
                TextStyle {
                    font_family: vec!["Rpixi Test Sans".into()],
                    font_size: 22.,
                    ..Default::default()
                },
            )
        }

        async fn first_draw_reuses_geometry_textures_and_glyphs(backends: Backends) {
            let (mut app, clock) = open(backends).await;
            let mut cx = app.context();
            let font = include_bytes!("../../../rpixi-text/tests/fonts/RpixiTestSans.ttf");
            cx.with_fonts(|fonts| {
                fonts
                    .add(font.to_vec(), &FontDescriptor::default())
                    .unwrap()
            });
            let root = cx.scene.create(NodeKind::Container);
            let draw = Graphics::new();
            let id = source(cx.scene, 192);
            draw.rect(0., 0., 10., 10.).fill(0x00ff00).texture(
                &Texture::from(id),
                0xffffff,
                14.,
                0.,
                Some(6.),
                Some(8.),
            );
            let graphics = cx.scene.create(draw);
            cx.scene.add_child(root, graphics).unwrap();
            let text = cx.scene.create_view(label("HI"));
            cx.scene.add_child(root, text).unwrap();
            cx.scene.set_position(text, (26., 0.)).unwrap();
            let another = cx.scene.create_view(label("lo"));
            let mut prepare = cx.prepare();
            prepare.add(root).add(another);
            assert!(matches!(prepare.queue()[1],PrepareItem::View(n) if n == text));
            let mut done = prepare.upload();
            let work = tick(&mut app, &clock);
            assert!(matches!(poll(&mut done), Poll::Ready(Ok(()))));
            assert!(work.texture_uploads >= 2, "{work:?}");
            assert!(work.triangulations > 0, "{work:?}");
            assert!(work.glyph_rasterizations > 0, "{work:?}");
            // A prepared text can also be discarded without drawing it.
            let mut cx = app.context();
            cx.scene.destroy(another).unwrap();
            let first = cx.capture(root, 2., &image(160, 80)).await.unwrap();
            let drawn = stats(&mut app);
            assert_eq!(drawn.triangulations, 0, "{drawn:?}");
            assert_eq!(drawn.glyph_rasterizations, 0, "{drawn:?}");
            assert_eq!(drawn.texture_uploads, 0, "{drawn:?}");
            let pixels = first.pixels.as_chunks::<4>().0;
            assert_eq!(pixels[4], [0, 255, 0, 255]);
            assert_eq!(pixels[30], [192, 0, 0, 255]);
            assert!(
                pixels
                    .chunks(160)
                    .any(|row| row[52..].iter().any(|p| p[3] > 128))
            );
        }

        on_all_backends!(first_draw_reuses_geometry_textures_and_glyphs);
    }
}

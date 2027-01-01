//! What happens in a frame, in which order, and drawing in between.

use rpixi::app::testing::TestRenderer;
use rpixi::app::{Context, UpdatePriority};
use rpixi_core::color::Color;
use rpixi_core::interface::{
    FrameErrorKind, NodeId, NodeKind, RenderError, RenderOptions, RenderTarget, SceneError,
    TextureDescriptor, TextureId,
};
use rpixi_core::scene::{Scene, Sprite};
use rpixi_core::shapes::Rectangle;
use rpixi_render::GenerateTextureOptions;
use rpixi_render::texture::PoolRequest;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

use crate::support::{Log, Stand, square, texts};

/// Writes down how often and with what the scene is updated.
fn watch(scene: &mut Scene, node: NodeId, name: &'static str) -> Log<(&'static str, f32, f32)> {
    let log = Log::default();
    let entries = log.clone();
    let callback = move |_: &mut Scene, ctx: &rpixi_core::interface::OnRenderContext| {
        entries.add((name, ctx.delta_ms, ctx.resolution));
    };
    scene.set_on_render(node, Some(Box::new(callback))).unwrap();
    log
}

fn target(scene: &mut Scene, resolution: f32) -> TextureId {
    let descriptor = TextureDescriptor {
        resolution,
        ..TextureDescriptor::new(16, 16)
    };
    scene.textures.create_target(descriptor).unwrap()
}

fn into(id: TextureId) -> RenderOptions {
    RenderOptions {
        target: RenderTarget::texture(id),
        ..RenderOptions::default()
    }
}

/// The nodes that were drawn last.
fn drawn(cx: &mut Context<'_>) -> Vec<NodeId> {
    let renderer: &mut dyn std::any::Any = cx.app.renderer();
    let renderer: &mut TestRenderer = renderer.downcast_mut().unwrap();
    let order = renderer.inner.recording().order();
    order.into_iter().map(|(node, _)| node).collect()
}

#[test]
fn attachment_sets_choose_the_frame_resolution_before_callbacks() {
    use rpixi_core::interface::{
        AttachmentSet, ColorAttachment, DepthStencilAttachment, TextureFormat,
    };
    let mut stand = Stand::new();
    stand.app.with(|cx| {
        let root = cx.app.stage();
        let log = watch(cx.scene, root, "stage");
        let color = target(cx.scene, 2.);
        let depth = cx
            .scene
            .textures
            .create_target(TextureDescriptor {
                format: TextureFormat::Depth24PlusStencil8,
                resolution: 3.,
                ..TextureDescriptor::new(16, 16)
            })
            .unwrap();
        let id = cx.scene.textures.create_attachment_set(AttachmentSet {
            colors: vec![ColorAttachment::new(color)],
            depth_stencil: None,
        });
        let options = RenderOptions {
            target: RenderTarget::attachments(id),
            ..Default::default()
        };
        assert!(cx.render(root, &into(depth)).is_err());
        cx.render(root, &options).unwrap();
        cx.scene
            .textures
            .attachment_set_mut(id)
            .unwrap()
            .depth_stencil = Some(DepthStencilAttachment::new(depth));
        assert!(cx.render(root, &options).is_err());
        cx.scene
            .textures
            .attachment_set_mut(id)
            .unwrap()
            .colors
            .clear();
        cx.render(root, &options).unwrap();
        cx.scene.textures.destroy(depth);
        assert!(cx.render(root, &options).is_err());
        assert_eq!(log.take(), [("stage", 0., 2.), ("stage", 0., 3.)]);
    });
}

#[test]
fn the_stage_is_drawn_after_the_callbacks() {
    let mut stand = Stand::new();
    let log = Log::default();
    let sprite = stand.app.with(|cx| {
        let sprite = square(cx.scene, cx.app.stage(), 4, [255; 4]);
        for (name, priority) in [
            ("normal", UpdatePriority::NORMAL),
            ("low", UpdatePriority::LOW),
            ("utility", UpdatePriority::UTILITY),
        ] {
            let log = log.clone();
            cx.app.ticker.add_with(priority, move |cx, _| {
                log.add((name, drawn(cx)));
            });
        }
        sprite
    });
    assert!(stand.step(16.0).is_presented);
    let expected = [
        ("normal", vec![]),
        ("low", vec![sprite]),
        ("utility", vec![sprite]),
    ];
    assert_eq!(log.take(), expected);
}

#[test]
fn the_stage_is_told_the_same_time_as_the_callbacks() {
    let mut stand = Stand::new();
    let log = stand.app.with(|cx| {
        cx.app.ticker.set_speed(2.0);
        watch(cx.scene, cx.app.stage(), "stage")
    });
    stand.step(16.0);
    // Only 100 ms of it count.
    stand.step(250.0);
    assert_eq!(log.take(), [("stage", 32.0, 1.0), ("stage", 200.0, 1.0)]);
}

#[test]
fn a_callback_can_draw_into_a_texture() {
    let mut stand = Stand::new();
    let (stage, group, inner) = stand.app.with(|cx| {
        let stage = cx.app.stage();
        let group = cx.scene.create(NodeKind::Container);
        let node = square(cx.scene, group, 4, [255; 4]);
        cx.scene.add_child(stage, group).unwrap();
        let texture = target(cx.scene, 2.0);
        // It shows the texture itself in the same frame.
        let sprite = cx.scene.create(Sprite::new(texture));
        cx.scene.add_child(stage, sprite).unwrap();
        cx.app
            .ticker
            .add_once(UpdatePriority::NORMAL, move |cx, _| {
                cx.render(group, &into(texture)).unwrap();
                assert_eq!(drawn(cx), [node]);
                assert!(cx.scene.render_group(group).is_some());
            });
        let logs = (
            watch(cx.scene, stage, "stage"),
            watch(cx.scene, group, "group"),
        );
        (logs.0, logs.1, [node, sprite])
    });
    assert!(stand.step(16.0).is_presented);
    assert_eq!(stand.app.with(drawn), inner);
    assert_eq!(stage.take(), [("stage", 16.0, 1.0)]);
    assert_eq!(group.take(), [("group", 0.0, 2.0), ("group", 16.0, 1.0)]);
    assert_eq!(stand.frames.get(), 1);
}

#[test]
fn errors_of_drawing_in_between_come_with_the_next_frame() {
    let mut stand = Stand::new();
    let gone = stand.app.with(|cx| {
        let gone = cx.scene.create(NodeKind::Container);
        cx.scene.destroy(gone).unwrap();
        let texture = target(cx.scene, 1.0);
        // Like upstream, there is nothing to draw, and that is no error of the renderer.
        cx.render(gone, &into(texture)).unwrap();
        cx.render(gone, &into(texture)).unwrap();
        cx.scene.textures.destroy(texture);
        let unknown = cx.render(cx.app.stage(), &into(texture));
        assert_eq!(unknown, Err(RenderError::Target(texture)));
        gone
    });
    stand.clock.advance(16.0);
    let frame = stand.app.frame().unwrap();
    assert_eq!(frame.report.errors.len(), 2);
    for error in &frame.report.errors {
        let kind = &error.kind;
        assert!(
            matches!(kind, FrameErrorKind::Scene(SceneError::UnknownNode(node)) if *node == gone)
        );
    }
    assert_eq!(texts(&stand.step(16.0).report.errors), Vec::<String>::new());

    // Whoever draws without frames can ask for it.
    let mut cx = stand.app.context();
    cx.render(gone, &RenderOptions::default()).unwrap();
    assert_eq!(cx.app.take_report().errors.len(), 1);
    assert_eq!(cx.app.take_report().errors.len(), 0);
    assert_eq!(stand.step(16.0).report.errors.len(), 0);
}

#[test]
fn a_frame_without_the_stage_leaves_the_report_to_the_next_one() {
    let mut stand = Stand::new();
    stand.app.with(|cx| {
        let gone = cx.scene.create(NodeKind::Container);
        cx.scene.destroy(gone).unwrap();
        _ = cx.render(gone, &RenderOptions::default());
        cx.app.ticker.stop();
    });
    stand.step(16.0);
    stand.app.with(|cx| cx.app.ticker.start());
    stand.clock.advance(16.0);
    assert_eq!(stand.app.frame().unwrap().report.errors.len(), 1);
}

#[test]
fn a_failed_frame_keeps_its_report() {
    let mut stand = Stand::new();
    stand.app.with(|cx| {
        let gone = cx.scene.create(NodeKind::Container);
        cx.scene.destroy(gone).unwrap();
        _ = cx.render(gone, &RenderOptions::default());
        cx.app.renderer().destroy();
    });
    stand.clock.advance(16.0);
    assert_eq!(stand.app.frame().unwrap_err(), RenderError::Destroyed);
    assert_eq!(stand.frames.get(), 0);
}

#[test]
fn hidden_nodes_leave_the_target_as_it_is() {
    let mut stand = Stand::new();
    stand.app.with(|cx| {
        let stage = cx.app.stage();
        cx.scene.set_visible(stage, false).unwrap();
        cx.render_stage().unwrap();
        // Where there has to be a result, it is transparent.
        let region = Rectangle::new(0.0, 0.0, 4.0, 4.0);
        let options = GenerateTextureOptions {
            clear: [1.0; 4],
            ..GenerateTextureOptions::new(region)
        };
        let texture = cx.generate_texture(stage, &options).unwrap();
        assert_eq!(cx.scene.textures.size(texture).unwrap().x, 4.0);
        assert_eq!(drawn(cx), []);
        let gone = cx.scene.create(NodeKind::Container);
        cx.scene.destroy(gone).unwrap();
        let texture = cx.generate_texture(gone, &options);
        assert_eq!(texture, Err(RenderError::Hidden));
        assert_eq!(cx.app.take_report().errors.len(), 1);
    });
    assert!(!stand.step(16.0).is_presented);
    assert_eq!(stand.frames.get(), 0);
}

#[test]
fn drawing_outside_of_frames_is_shown_once() {
    let mut stand = Stand::new();
    stand.app.with(|cx| {
        cx.render_stage().unwrap();
        cx.render_stage().unwrap();
    });
    assert_eq!(stand.frames.get(), 1);
    // Textures are not shown.
    stand.app.with(|cx| {
        let texture = target(cx.scene, 1.0);
        cx.render(cx.app.stage(), &into(texture)).unwrap();
    });
    assert_eq!(stand.frames.get(), 1);
    // The ticker draws on top of what a callback has drawn before.
    stand.app.with(|cx| {
        cx.app.ticker.add(|cx, _| cx.render_stage().unwrap());
    });
    stand.step(16.0);
    assert_eq!(stand.frames.get(), 2);
}

#[test]
fn another_node_can_become_the_stage() {
    let mut stand = Stand::new();
    let sprite = stand.app.with(|cx| {
        square(cx.scene, cx.app.stage(), 4, [255; 4]);
        let stage = cx.scene.create(NodeKind::Container);
        cx.app.set_stage(stage);
        cx.app.background = Color::new("red").unwrap();
        assert_eq!(cx.app.screen_options().clear, Some([1.0, 0.0, 0.0, 1.0]));
        cx.app.clear_before_render = false;
        assert_eq!(cx.app.screen_options().clear, None);
        square(cx.scene, stage, 4, [255; 4])
    });
    stand.step(16.0);
    assert_eq!(stand.app.with(drawn), [sprite]);
}

#[test]
fn the_size_of_the_screen_is_known_everywhere() {
    let mut stand = Stand::new();
    stand.app.with(|cx| {
        assert_eq!(cx.app.screen(), Rectangle::new(0.0, 0.0, 800.0, 600.0));
        assert_eq!(cx.app.resolution(), 1.0);
        assert_eq!(cx.app.pool.optimal_size(790.0, 590.0, 1.0), (800, 600));
        cx.resize(300.0, 200.0, 2.0);
        assert_eq!(cx.app.screen(), Rectangle::new(0.0, 0.0, 300.0, 200.0));
        assert_eq!(cx.app.pool.optimal_size(290.0, 190.0, 2.0), (600, 400));
        let request = PoolRequest {
            resolution: 2.0,
            ..PoolRequest::new(300.0, 200.0)
        };
        let lent = cx
            .app
            .pool
            .optimal_texture(&mut cx.scene.textures, &request);
        assert_eq!(
            cx.scene.textures.size(lent.unwrap().source()).unwrap().x,
            300.0
        );
        let stage = cx.app.stage();
        let log = watch(cx.scene, stage, "stage");
        cx.render_stage().unwrap();
        assert_eq!(log.take(), [("stage", 0.0, 2.0)]);

        // As many pixels as before, but a texture of the same size now has fewer.
        cx.resize(393.0, 852.0, 3.0);
        assert_eq!(cx.app.pool.optimal_size(393.0, 852.0, 3.0), (1179, 2556));
        assert_eq!(cx.app.pool.optimal_size(393.0, 852.0, 1.0), (393, 852));
        cx.resize(1179.0, 2556.0, 1.0);
        assert_eq!(cx.app.pool.optimal_size(393.0, 852.0, 1.0), (512, 1024));
    });
}

#[test]
fn ending_is_up_to_whoever_runs_the_application() {
    let mut stand = Stand::new();
    assert!(!stand.app.has_ended());
    stand.app.with(|cx| cx.app.exit());
    assert!(stand.app.has_ended());
}

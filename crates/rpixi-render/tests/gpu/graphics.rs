//! Graphics, drawn by the batcher and by their own pipe.
//!
//! Partly ported from PixiJS v8.24.0 src/scene/graphics/shared/__tests__/GraphicsContextSystem.test.ts,
//! src/scene/graphics/__tests__/Graphics.Destroy.test.ts, Graphics.Canvas.test.ts and Graphics.test.ts, and
//! src/scene/graphics-smooth/__tests__/SmoothGraphics.test.ts (MIT, see THIRD_PARTY_NOTICES.md). What is private there
//! is observed through pixels and statistics.

use std::rc::Rc;

use rpixi_core::graphics::{
    BatchMode, DashLineShader, GradientTextures, Graphics, GraphicsContext, SmoothGraphics,
};
use rpixi_core::interface::{
    BlendMode, CaptureOptions, CapturedImage, ColorStop, CompareFunction, Effects, ElementKey,
    FillStyle, FrameInput, FrameReport, Gradient, GradientKind, GradientOptions, LineCap, LineJoin,
    NodeId, NodeKind, Paint, Payload, RenderOptions, Renderer, SamplerStyle, StrokeStyle, Texture,
    TextureDescriptor, TextureFrame, TextureSpace, View,
};
use rpixi_core::math::{Matrix, Point};
use rpixi_core::scene::Scene;
use rpixi_core::shapes::Rectangle;
use rpixi_render::registry::ManualClock;
use rpixi_render::stats::RenderStats;
use rpixi_render::wgpu::Backends;
use rpixi_render::{GenerateTextureOptions, RendererOptions, WgpuRenderer};

use crate::harness::{
    self, BLUE, GREEN, RED, WHITE, assert_near, image, on_all_backends, open, options, pixel,
};

/// A scene and a renderer.
pub struct Play {
    pub scene: Scene,
    pub root: NodeId,
    pub renderer: WgpuRenderer,
}

pub fn new_scene() -> (Scene, NodeId) {
    let mut scene = Scene::new();
    let root = scene.create(NodeKind::Container);
    (scene, root)
}

impl Play {
    pub async fn new(backends: Backends) -> Self {
        Self::with(open(backends).await)
    }

    pub fn with(renderer: WgpuRenderer) -> Self {
        let (scene, root) = new_scene();
        Self {
            scene,
            root,
            renderer,
        }
    }

    pub fn add(&mut self, view: impl View) -> NodeId {
        let node = self.scene.create_view(view);
        self.scene.add_child(self.root, node).unwrap();
        node
    }

    pub fn update(&mut self) -> FrameReport {
        let report = self.scene.update(&FrameInput {
            root: self.root,
            resolution: 1.0,
            delta_ms: 16.0,
        });
        assert!(report.errors.is_empty(), "{:?}", report.errors);
        report
    }

    pub async fn capture_with(&mut self, options: &CaptureOptions) -> CapturedImage {
        self.update();
        let mut frame = self.scene.render_frame().unwrap();
        self.renderer.capture(&mut frame, options).await.unwrap()
    }

    /// 100 by 100 pixels without antialiasing.
    pub async fn capture(&mut self) -> CapturedImage {
        self.capture_with(&harness::image(100, 100)).await
    }

    pub async fn stats(&mut self) -> RenderStats {
        self.capture().await;
        *self.renderer.stats()
    }

    pub async fn pixel(&mut self, x: u32, y: u32) -> [u8; 4] {
        pixel(&self.capture().await, x, y)
    }

    fn texture(&mut self, color: [u8; 4]) -> Texture {
        harness::texture(&mut self.scene.textures, 1, &[color]).into()
    }
}

fn rect(mode: BatchMode, area: [f32; 4], color: u32) -> GraphicsContext {
    let context = GraphicsContext::new();
    let [x, y, width, height] = area;
    context.rect(x, y, width, height).fill(color);
    context.set_batch_mode(mode);
    context
}

fn gradient(colors: [[f32; 4]; 2], is_radial: bool) -> Rc<Gradient> {
    let kind = if is_radial {
        GradientKind::Radial {
            center: Point::new(0.5, 0.5),
            inner_radius: 0.0,
            outer_center: Point::new(0.5, 0.5),
            outer_radius: 0.5,
            scale: 1.0,
            rotation: 0.0,
        }
    } else {
        GradientKind::Linear {
            start: Point::ZERO,
            end: Point::new(0.0, 1.0),
        }
    };
    let stops = [(0.0, colors[0]), (1.0, colors[1])];
    let stops = stops.map(|(offset, color)| ColorStop { offset, color });
    Rc::new(Gradient::new(
        kind,
        stops.to_vec(),
        GradientOptions::default(),
    ))
}

fn paint(paint: Paint) -> FillStyle {
    FillStyle {
        paint,
        ..FillStyle::default()
    }
}

/// Everything that a context can contain.
fn draw_all(context: &GraphicsContext, texture: &Texture) {
    context.rect(3.0, 4.0, 30.0, 20.0).fill(0xff8040);
    context
        .circle(60.0, 20.0, 15.0)
        .fill(FillStyle {
            color: [0.25, 0.5, 1.0],
            alpha: 0.5,
            paint: Paint::Solid,
        })
        .stroke(StrokeStyle::new(3.0, 0xffffff));
    let colors = [[1.0, 0.0, 0.0, 1.0], [0.0, 0.5, 1.0, 0.5]];
    context
        .star(20.0, 50.0, 5, 15.0, 7.0, 0.0)
        .fill(paint(Paint::Gradient(gradient(colors, false))));
    context
        .ellipse(60.0, 55.0, 20.0, 12.0)
        .fill(paint(Paint::Gradient(gradient(colors, true))));
    context.round_rect(5.0, 70.0, 40.0, 20.0, 6.0).fill(texture);
    context.texture(texture, 0x80ff80, 50.0, 72.0, Some(20.0), Some(15.0));
    context
        .move_to(75.0, 70.0)
        .bezier_curve_to(95.0, 70.0, 75.0, 90.0, 95.0, 90.0, None)
        .stroke(StrokeStyle {
            pixel_line: true,
            ..StrokeStyle::new(1.0, 0xffff00)
        });
}

fn different(a: &CapturedImage, b: &CapturedImage, tolerance: u8) -> usize {
    let pixels = a
        .pixels
        .as_chunks::<4>()
        .0
        .iter()
        .zip(b.pixels.as_chunks::<4>().0);
    let differs =
        |(a, b): &(&[u8; 4], &[u8; 4])| a.iter().zip(*b).any(|(a, b)| a.abs_diff(*b) > tolerance);
    pixels.filter(differs).count()
}

async fn both_ways_look_the_same(backends: Backends) {
    let mut play = Play::new(backends).await;
    let pixels = [[255, 0, 0, 255], [0, 0, 255, 255], [0, 255, 0, 255], WHITE];
    let texture = harness::texture(&mut play.scene.textures, 2, &pixels).into();
    let plain = Graphics::new();
    let smooth = SmoothGraphics::new();
    let contexts = [plain.context().clone(), smooth.context().clone()];
    for context in &contexts {
        draw_all(context, &texture);
    }
    let nodes = [play.add(plain), play.add(smooth)];
    // PixiJS calculates the width of smooth lines in two ways, which only agree if nothing is stretched.
    let poses = [
        [
            Matrix::IDENTITY,
            Matrix::new(0.9, 0.2, -0.1, 0.8, 10.0, 3.0),
            Matrix::new(-1.5, 0.0, 0.0, 0.5, 110.0, 30.0),
        ],
        [
            Matrix::IDENTITY,
            Matrix::new(0.8, 0.3, -0.3, 0.8, 30.0, 3.0),
            Matrix::new(-0.9, 0.0, 0.0, 0.9, 95.0, 5.0),
        ],
    ];
    for (index, node) in nodes.into_iter().enumerate() {
        play.scene.set_visible(nodes[1 - index], false).unwrap();
        play.scene.set_visible(node, true).unwrap();
        for (pose, transform) in poses[index].into_iter().enumerate() {
            play.scene.set_transform(node, transform).unwrap();
            for (tint, alpha, blend) in [
                ([255; 3], 1.0, BlendMode::Normal),
                ([255, 128, 64], 0.6, BlendMode::Normal),
                ([255; 3], 0.5, BlendMode::Add),
                ([255; 3], 1.0, BlendMode::Multiply),
            ] {
                play.scene.set_tint(node, tint).unwrap();
                play.scene.set_alpha(node, alpha).unwrap();
                play.scene.set_blend(node, blend).unwrap();
                for antialias in [false, true] {
                    let options = CaptureOptions {
                        antialias,
                        clear: [0.2, 0.3, 0.4, 1.0],
                        ..harness::image(100, 100)
                    };
                    contexts[index].set_batch_mode(BatchMode::Batch);
                    let batched = play.capture_with(&options).await;
                    contexts[index].set_batch_mode(BatchMode::NoBatch);
                    let own = play.capture_with(&options).await;
                    // Edges through the middle of a pixel can go either way.
                    let count = different(&batched, &own, 2);
                    let case = format!(
                        "smooth {index}, pose {pose}, tint {tint:?}, {blend:?}, antialias {antialias}"
                    );
                    assert!(count <= 12, "{count} pixels differ: {case}");
                }
            }
        }
    }
}

async fn graphics_that_stay_the_same_cost_nothing(backends: Backends) {
    for is_smooth in [false, true] {
        let mut play = Play::new(backends).await;
        let texture = play.texture(GREEN);
        let context = GraphicsContext::new();
        draw_all(&context, &texture);
        context.set_batch_mode(BatchMode::NoBatch);
        let nodes = [(); 5].map(|()| {
            if is_smooth {
                play.add(SmoothGraphics::from_context(context.clone()))
            } else {
                play.add(Graphics::from_context(context.clone()))
            }
        });
        let first = play.stats().await;
        assert!(first.triangulations > 0);
        assert!(first.buffer_uploads >= 3, "{first:?}");

        let still = play.stats().await;
        assert_eq!((still.triangulations, still.uploaded_bytes), (0, 0));
        assert_eq!(still.draw_calls, first.draw_calls);
        assert_eq!(still.draw_calls % 5, 0);

        // Moving, tinting and fading only changes uniforms.
        for (index, node) in nodes.into_iter().enumerate() {
            let transform = Matrix::new(1.0, 0.1, 0.0, 1.0, index as f32, 2.0);
            play.scene.set_transform(node, transform).unwrap();
            play.scene.set_tint(node, [100, 255, 30]).unwrap();
            play.scene.set_alpha(node, 0.5).unwrap();
        }
        let moved = play.stats().await;
        assert_eq!(moved.triangulations, 0);
        assert!((1..=5 * 256).contains(&moved.uploaded_bytes), "{moved:?}");

        // One change for all nodes uploads vertices, indices and nothing else.
        context.rect(1.0, 2.0, 3.0, 4.0).fill("red");
        let changed = play.stats().await;
        assert_eq!(changed.triangulations, first.triangulations + 1);
        assert_eq!(changed.buffer_uploads, 2, "{changed:?}");
    }
}

async fn graphics_drawn_again_keep_their_buffers(backends: Backends) {
    for (is_smooth, mode) in [
        (false, BatchMode::Batch),
        (false, BatchMode::NoBatch),
        (true, BatchMode::Batch),
        (true, BatchMode::NoBatch),
    ] {
        let mut play = Play::new(backends).await;
        let contexts = [(); 20].map(|()| GraphicsContext::new());
        let draw = |context: &GraphicsContext, step: usize| {
            context.clear();
            for index in 0..10 {
                let at = (step + index * 10) as f32;
                context.rect(at, at, 5.0, 5.0).fill("red");
            }
        };
        for context in &contexts {
            context.set_batch_mode(mode);
            draw(context, 0);
            if is_smooth {
                play.add(SmoothGraphics::from_context(context.clone()));
            } else {
                play.add(Graphics::from_context(context.clone()));
            }
        }
        // Geometries are replaced in turn, so that there are two of each.
        for step in 0..3 {
            contexts.iter().for_each(|context| draw(context, step));
            play.stats().await;
        }
        let before = play.stats().await;
        assert_eq!((before.triangulations, before.uploaded_bytes), (0, 0));
        let mut uploaded_bytes = 0;
        for step in 3..8 {
            contexts.iter().for_each(|context| draw(context, step));
            let stats = play.stats().await;
            assert_eq!(stats.triangulations, 200);
            assert_eq!(stats.live_buffers, before.live_buffers);
            assert_eq!(stats.draw_calls, before.draw_calls);
            uploaded_bytes = stats.uploaded_bytes;
        }
        draw(&contexts[7], 0);
        let one = play.stats().await;
        assert_eq!(one.triangulations, 10);
        assert!(one.uploaded_bytes * 10 < uploaded_bytes, "{one:?}");
    }
}

/// Nodes in other render groups, and several calls in one frame, use the same copy.
async fn contexts_are_uploaded_once(backends: Backends) {
    let mut play = Play::new(backends).await;
    let context = rect(BatchMode::NoBatch, [0.0, 0.0, 10.0, 10.0], 0xff0000);
    let plain = [(); 3].map(|()| play.add(Graphics::from_context(context.clone())));
    play.add(SmoothGraphics::from_context(context.clone()));
    play.scene.set_render_group(plain[1], true).unwrap();
    for (index, node) in plain.into_iter().enumerate() {
        play.scene
            .set_position(node, [20.0 * index as f32, 20.0])
            .unwrap();
    }
    play.update();
    let target = TextureDescriptor::new(100, 100);
    let target = play.scene.textures.create_target(target).unwrap();
    let render = |play: &mut Play| {
        let options = RenderOptions {
            target: harness::target(target),
            clear: Some([0.0; 4]),
            transform: None,
        };
        let mut frame = play.scene.render_frame().unwrap();
        play.renderer.render(&mut frame, &options).unwrap();
        *play.renderer.stats()
    };
    let first = render(&mut play);
    // Two for the plain copy, two for the smooth one, and the uniforms.
    assert_eq!((first.triangulations, first.buffer_uploads), (2, 5));
    assert_eq!((first.elements, first.draw_calls), (4, 4));
    let second = render(&mut play);
    assert_eq!(second.uploaded_bytes, 0);
    let image = play.capture().await;
    for (x, y) in [(5, 5), (5, 25), (25, 25), (45, 25)] {
        assert_eq!(pixel(&image, x, y), RED);
    }
    assert_eq!(pixel(&image, 15, 25), [0; 4]);
}

async fn copies_are_freed_with_their_context(backends: Backends) {
    let clock = ManualClock::default();
    let options = RendererOptions {
        clock: Rc::new(clock.clone()),
        max_idle_ms: Some(60_000.0),
        ..options(backends)
    };
    let mut play = Play::with(WgpuRenderer::new(options).await.unwrap());
    // Something has to be left.
    let other = rect(BatchMode::NoBatch, [0.0, 0.0, 10.0, 10.0], 0x00ff00);
    let last = play.add(Graphics::from_context(other));
    let live = play.stats().await.live_buffers;

    // A gradient belongs to the context as well.
    let colors = [[1.0, 0.0, 0.0, 1.0]; 2];
    let gradient = gradient(colors, false);
    let context = GraphicsContext::new();
    context.rect(0.0, 0.0, 10.0, 10.0).fill(&gradient);
    context.set_batch_mode(BatchMode::NoBatch);
    drop(gradient);
    let parent = play.scene.create(NodeKind::Container);
    play.scene.add_child(play.root, parent).unwrap();
    let node = play
        .scene
        .create_view(Graphics::from_context(context.clone()));
    play.scene.add_child(parent, node).unwrap();
    assert_eq!(play.pixel(5, 5).await, RED);
    assert_eq!(play.renderer.stats().live_buffers, live + 2);
    let live_textures = play.renderer.stats().live_textures;
    play.scene.destroy(parent).unwrap();
    for _ in 0..3 {
        let stats = play.stats().await;
        assert_eq!(stats.live_buffers, live + 2);
        assert_eq!(stats.live_textures, live_textures);
    }
    drop(context);
    assert_eq!(play.stats().await.live_buffers, live);
    assert_eq!(play.stats().await.live_textures, live_textures - 1);

    // What is hidden for a long time comes back.
    let context = rect(BatchMode::NoBatch, [0.0, 0.0, 10.0, 10.0], 0xff0000);
    let node = play.add(Graphics::from_context(context));
    assert_eq!(play.stats().await.live_buffers, live + 2);
    play.scene.set_visible(node, false).unwrap();
    for _ in 0..3 {
        clock.advance(31_000.0);
        assert_eq!(play.pixel(5, 5).await, GREEN);
    }
    assert_eq!(play.renderer.stats().live_buffers, live);
    play.scene.set_visible(node, true).unwrap();
    let report = play.update();
    assert_eq!(report.counters.triangulations, 0);
    assert_eq!(play.pixel(5, 5).await, RED);

    // Also if nothing is drawn any more.
    for node in [node, last] {
        play.scene.destroy(node).unwrap();
    }
    assert_eq!(play.stats().await.live_buffers, live - 2);
}

/// From "should ignore inactive batches when pooled graphics data is reused".
async fn more_textures_than_a_draw_call_has(backends: Backends) {
    let mut play = Play::new(backends).await;
    let colors: Vec<[u8; 4]> = (0..33)
        .map(|index| [index * 7, 255 - index, 9, 255])
        .collect();
    let textures: Vec<Texture> = colors.iter().map(|color| play.texture(*color)).collect();
    for is_smooth in [false, true] {
        let new = |count: usize| {
            let context = GraphicsContext::new();
            context.set_batch_mode(BatchMode::NoBatch);
            for (index, texture) in textures.iter().enumerate().take(count) {
                let x = 3.0 * index as f32;
                context.texture(texture, 0xffffff, x, 0.0, Some(3.0), Some(3.0));
            }
            context
        };
        let add = |play: &mut Play, context| {
            if is_smooth {
                play.add(SmoothGraphics::from_context(context))
            } else {
                play.add(Graphics::from_context(context))
            }
        };
        let large = add(&mut play, new(33));
        let image = play.capture().await;
        assert_eq!(play.renderer.stats().draw_calls, 3);
        for (index, color) in colors.iter().enumerate() {
            assert_eq!(pixel(&image, index as u32 * 3 + 1, 1), *color);
        }
        play.scene.destroy(large).unwrap();

        let small = add(&mut play, new(1));
        assert_eq!(play.pixel(1, 1).await, colors[0]);
        play.scene.destroy(small).unwrap();
    }
}

/// The others are still drawn, as with batches.
async fn missing_textures_only_hide_their_shapes(backends: Backends) {
    for is_smooth in [false, true] {
        let mut play = Play::new(backends).await;
        let [green, blue] = [GREEN, BLUE].map(|color| play.texture(color));
        let context = rect(BatchMode::NoBatch, [0.0, 0.0, 10.0, 10.0], 0xff0000);
        context.texture(&green, 0xffffff, 10.0, 0.0, Some(10.0), Some(10.0));
        context.texture(&blue, 0xffffff, 20.0, 0.0, Some(10.0), Some(10.0));
        context.rect(30.0, 0.0, 10.0, 10.0).fill("red");
        if is_smooth {
            play.add(SmoothGraphics::from_context(context));
        } else {
            play.add(Graphics::from_context(context));
        }
        let show = async |play: &mut Play| {
            let image = play.capture().await;
            [5, 15, 25, 35].map(|x| pixel(&image, x, 5))
        };
        assert_eq!(show(&mut play).await, [RED, GREEN, BLUE, RED]);
        play.scene.textures.destroy(green.source());
        assert_eq!(show(&mut play).await, [RED, [0; 4], BLUE, RED]);
        play.scene.textures.destroy(blue.source());
        assert_eq!(show(&mut play).await, [RED, [0; 4], [0; 4], RED]);
    }
}

async fn corners_snap_to_whole_pixels(backends: Backends) {
    let options = RendererOptions {
        round_pixels: true,
        ..options(backends)
    };
    let rounded = WgpuRenderer::new(options).await.unwrap();
    for (renderer, is_forced) in [(open(backends).await, false), (rounded, true)] {
        let mut play = Play::with(renderer);
        for mode in [BatchMode::Batch, BatchMode::NoBatch, BatchMode::Batch] {
            let context = rect(mode, [0.0, 0.0, 10.0, 10.0], 0xff0000);
            let node = play.add(Graphics::from_context(context));
            play.scene.set_position(node, [0.45, 0.0]).unwrap();
            let moved = CaptureOptions {
                antialias: true,
                ..harness::image(20, 20)
            };
            for round in [false, true] {
                play.scene.set_round_pixels(node, round).unwrap();
                let image = play.capture_with(&moved).await;
                let alpha = pixel(&image, 0, 5)[3];
                assert_eq!(alpha == 255, round || is_forced, "{mode:?} {alpha}");
            }
            play.scene.destroy(node).unwrap();
            // Another device does the same.
            play.renderer.destroy();
            play.renderer.reopen(None).await.unwrap();
        }
    }
}

async fn payloads_of_others_are_errors(backends: Backends) {
    let mut stage = harness::Stage::new(backends).await;
    let nodes = [(); 2].map(|()| stage.builder.node());
    stage.write(|writer| {
        writer.begin_node(nodes[0]);
        let pipe = rpixi_core::graphics::GraphicsDrawing::PIPE;
        writer.custom(ElementKey(0), pipe, BlendMode::Normal, Payload::new(5))?;
        harness::draw(
            writer,
            nodes[1],
            &[harness::colored(0, [0.0, 0.0, 1.0, 1.0], [1.0; 4])],
        )
    });
    let mut frame = stage.builder.frame();
    let target = TextureDescriptor::new(1, 1);
    let target = frame.textures.create_target(target).unwrap();
    let options = RenderOptions {
        target: harness::target(target),
        clear: None,
        transform: None,
    };
    let error = stage.renderer.render(&mut frame, &options).unwrap_err();
    assert!(error.to_string().contains("another payload"), "{error}");
    assert_eq!(pixel(&stage.read(target).await, 0, 0), WHITE);
}

async fn mirrored_fills_are_smooth(backends: Backends) {
    let mut play = Play::new(backends).await;
    for scale in [[1.0, 1.0], [-1.0, 1.0], [1.0, -1.0], [-1.0, -1.0]] {
        let context = rect(BatchMode::NoBatch, [-10.0, -10.0, 20.0, 20.0], 0xff0000);
        let node = play.add(SmoothGraphics::from_context(context));
        play.scene.set_position(node, [50.5, 50.5]).unwrap();
        play.scene.set_scale(node, scale).unwrap();
        let image = play.capture().await;
        for (x, y) in [(50, 50), (42, 58), (58, 42)] {
            assert_eq!(pixel(&image, x, y), RED, "{scale:?}");
        }
        for (x, y) in [(40, 50), (60, 50), (50, 40), (50, 60)] {
            let alpha = pixel(&image, x, y)[3];
            assert!((120..136).contains(&alpha), "{scale:?} {x} {y} {alpha}");
        }
        play.scene.destroy(node).unwrap();
    }
}

async fn fills_and_strokes_are_smooth(backends: Backends) {
    for mode in [BatchMode::Batch, BatchMode::NoBatch] {
        let mut play = Play::new(backends).await;
        let graphics = SmoothGraphics::new();
        graphics.set_batch_mode(mode);
        graphics.rect(10.0, 10.0, 30.0, 30.0).fill(0xff0000);
        let line = graphics.move_to(60.0, 20.0).line_to(90.0, 20.0);
        line.stroke(StrokeStyle::new(6.0, 0x00ff00));
        play.add(graphics);
        let image = play.capture_black().await;
        assert_eq!(pixel(&image, 25, 25), RED);
        assert_eq!(pixel(&image, 75, 20), GREEN);
    }
}

impl Play {
    async fn capture_black(&mut self) -> CapturedImage {
        let options = CaptureOptions {
            clear: [0.0, 0.0, 0.0, 1.0],
            ..harness::image(100, 100)
        };
        self.capture_with(&options).await
    }
}

async fn edges_are_antialiased_without_multisampling(backends: Backends) {
    for mode in [BatchMode::Batch, BatchMode::NoBatch] {
        let mut partial = [0; 2];
        for (index, partial) in partial.iter_mut().enumerate() {
            let mut play = Play::new(backends).await;
            let context = GraphicsContext::new();
            context.set_batch_mode(mode);
            context.circle(50.3, 50.3, 30.0).fill(0xffffff);
            if index == 0 {
                play.add(Graphics::from_context(context));
            } else {
                play.add(SmoothGraphics::from_context(context));
            }
            let image = play.capture_black().await;
            let reds = image.pixels.iter().step_by(4);
            *partial = reds.filter(|red| (11..245).contains(*red)).count();
        }
        assert_eq!(partial[0], 0);
        assert!(partial[1] > 50);
    }
}

async fn alpha_is_applied_once(backends: Backends) {
    for mode in [BatchMode::Batch, BatchMode::NoBatch] {
        let mut play = Play::new(backends).await;
        let context = rect(mode, [0.0, 0.0, 100.0, 100.0], 0xffffff);
        let node = play.add(SmoothGraphics::from_context(context));
        play.scene.set_alpha(node, 0.5).unwrap();
        let image = play.capture_black().await;
        assert_near(pixel(&image, 50, 50), [128, 128, 128, 255], 1);
    }
}

/// Both show one context, so the plain copy is there first.
async fn plain_and_smooth_views_share_a_context(backends: Backends) {
    for mode in [BatchMode::Batch, BatchMode::NoBatch] {
        let mut play = Play::new(backends).await;
        let context = rect(mode, [0.0, 0.0, 40.0, 40.0], 0xff0000);
        let node = play.add(Graphics::from_context(context.clone()));
        assert_eq!(play.pixel(20, 20).await, RED);
        play.scene.set_visible(node, false).unwrap();
        play.add(SmoothGraphics::from_context(context));
        assert_eq!(play.pixel(20, 20).await, RED);
    }
}

async fn textured_fills_next_to_plain_ones(backends: Backends) {
    for mode in [BatchMode::Batch, BatchMode::NoBatch] {
        let mut play = Play::new(backends).await;
        let white = play.texture(WHITE);
        let graphics = SmoothGraphics::new();
        graphics.set_batch_mode(mode);
        graphics.rect(10.0, 10.0, 30.0, 30.0).fill(0x0000ff);
        graphics.rect(60.0, 10.0, 30.0, 30.0).fill(FillStyle {
            color: [0.0, 1.0, 0.0],
            ..paint(Paint::Texture {
                texture: white.clone(),
                matrix: None,
                space: TextureSpace::Local,
            })
        });
        graphics.texture(&white, 0xff0000, 10.0, 60.0, Some(30.0), Some(30.0));
        play.add(graphics);
        let image = play.capture_black().await;
        assert_eq!(pixel(&image, 25, 25), BLUE);
        assert_eq!(pixel(&image, 75, 25), GREEN);
        assert_eq!(pixel(&image, 25, 75), RED);
    }
}

async fn gaps_of_dashed_strokes_are_hidden(backends: Backends) {
    let mut play = Play::new(backends).await;
    let graphics = SmoothGraphics::new();
    let dashes = DashLineShader::new(10.0, 10.0);
    graphics.set_dash_line(Some(&dashes));
    let line = graphics.move_to(0.0, 50.0).line_to(100.0, 50.0);
    line.stroke(StrokeStyle::new(6.0, 0xffffff));
    graphics.rect(0.0, 0.0, 20.0, 20.0).fill(0xffffff);
    let context = graphics.context().clone();
    play.add(graphics);
    let image = play.capture_black().await;
    let red = |image: &CapturedImage, x, y| pixel(image, x, y)[0];
    assert_eq!(red(&image, 5, 50), 255);
    assert_eq!(red(&image, 15, 50), 0);
    // Fills are not drawn.
    assert_eq!(red(&image, 10, 10), 0);

    // Other lengths are only other uniforms.
    dashes.set_dash(20.0);
    let image = play.capture_black().await;
    let stats = play.renderer.stats();
    assert_eq!((stats.triangulations, stats.buffer_uploads), (0, 1));
    assert!(stats.uploaded_bytes <= 256);
    assert_eq!(red(&image, 15, 50), 255);
    assert_eq!(red(&image, 25, 50), 0);
    // Batches never have dashes, so this one is not batched whatever the mode says.
    context.set_batch_mode(BatchMode::Batch);
    assert_eq!(play.capture_black().await, image);

    // The dashes go on after a corner, and grow with the line.
    let graphics = SmoothGraphics::new();
    graphics.set_dash_line(Some(&DashLineShader::new(10.0, 10.0)));
    let line = graphics.move_to(5.0, 40.0).line_to(5.0, 20.0);
    line.line_to(45.0, 20.0)
        .stroke(StrokeStyle::new(3.0, 0xffffff));
    let node = play.add(graphics);
    play.scene.set_scale(node, [2.0; 2]).unwrap();
    let image = play.capture_black().await;
    let along = [20, 40, 60, 80].map(|x| red(&image, x, 40));
    assert_eq!(along, [255, 0, 255, 0]);
}

/// Plain strokes are drawn four times as large, so that whole pixels can be compared. Pixels at edges are left out.
async fn smooth_strokes_cover_what_plain_ones_do(backends: Backends) {
    // The tip of the first one is longer than 4 times its width, but not 10 times. Where a line goes straight back, and
    // at the inner side of short ones, both are only the same with some alignments. That is so in PixiJS, too.
    let strokes: [(&[[f32; 2]], &[f32]); 5] = [
        (
            &[[20.0, 20.0], [80.0, 30.0], [20.0, 40.0]],
            &[0.0, 0.5, 1.0],
        ),
        (&[[20.0, 50.0], [70.0, 50.0], [30.0, 50.0]], &[0.5]),
        (&[[30.0, 60.0], [34.0, 60.0], [31.0, 85.0]], &[0.0, 0.5]),
        (&[[30.0, 65.0], [60.0, 75.0]], &[0.0, 0.5, 1.0]),
        (&[[70.0, 60.0], [72.0, 60.0]], &[0.5]),
    ];
    let caps = [LineCap::Butt, LineCap::Round, LineCap::Square];
    let joins = [LineJoin::Miter, LineJoin::Round, LineJoin::Bevel];
    let mut play = Play::new(backends).await;
    for (index, (points, alignments)) in strokes.into_iter().enumerate() {
        for style in 0..9 * alignments.len() {
            let style = StrokeStyle {
                cap: caps[style % 3],
                join: joins[style / 3 % 3],
                alignment: alignments[style / 9],
                ..StrokeStyle::new(6.0, 0xffffff)
            };
            let name = format!("{index}: {style:?}");
            let context = GraphicsContext::new();
            context.move_to(points[0][0], points[0][1]);
            for [x, y] in &points[1..] {
                context.line_to(*x, *y);
            }
            context.stroke(style);
            let node = play.add(SmoothGraphics::from_context(context.clone()));
            let smooth = play.capture().await;
            play.scene.destroy(node).unwrap();
            let node = play.add(Graphics::from_context(context));
            play.scene.set_scale(node, [4.0; 2]).unwrap();
            let options = CaptureOptions {
                antialias: false,
                ..image(400, 400)
            };
            let plain = play.capture_with(&options).await;
            play.scene.destroy(node).unwrap();

            for (x, y) in (1..99).flat_map(|y| (1..99).map(move |x| (x, y))) {
                // With one more sample on each side.
                let samples = (0..36).map(|index| (x * 4 - 1 + index % 6, y * 4 - 1 + index / 6));
                let covered = samples.filter(|(x, y)| pixel(&plain, *x, *y)[3] > 0);
                let expected = match covered.count() {
                    0 => 0..=40,
                    36 => 215..=255,
                    _ => continue,
                };
                let alpha = pixel(&smooth, x, y)[3];
                assert!(expected.contains(&alpha), "{name} {x} {y} {alpha}");
            }
        }
    }
}

async fn dashed_strokes_show_their_texture(backends: Backends) {
    let mut play = Play::new(backends).await;
    let image = play.texture([0, 200, 100, 255]);
    let colors = [[1.0, 0.0, 0.0, 1.0], [0.0, 0.0, 1.0, 1.0]];
    let paints = [
        Paint::Gradient(gradient(colors, false)),
        Paint::Texture {
            texture: image,
            matrix: None,
            space: TextureSpace::Local,
        },
    ];
    for (index, fill) in paints.into_iter().enumerate() {
        let graphics = SmoothGraphics::new();
        let context = graphics.context().clone();
        graphics.rect(10.0, 10.0, 80.0, 80.0).stroke(StrokeStyle {
            fill: paint(fill),
            ..StrokeStyle::new(6.0, 0xffffff)
        });
        let node = play.add(graphics);
        let expected = play.capture_black().await;
        // The first dash ends in the middle of the lower side.
        context.set_dash_line(Some(&DashLineShader::new(200.0, 1000.0)));
        let image = play.capture_black().await;
        for (x, y) in [(30, 10), (90, 20), (90, 60), (70, 90)] {
            let [now, expected] = [&image, &expected].map(|image| pixel(image, x, y));
            assert_eq!(now, expected, "{index} {x} {y}");
        }
        assert_eq!(pixel(&image, 10, 50), [0, 0, 0, 255]);
        if index == 0 {
            assert_ne!(pixel(&image, 90, 20), pixel(&image, 90, 60));
        }
        play.scene.destroy(node).unwrap();
    }
}

async fn contexts_can_be_replaced(backends: Backends) {
    for mode in [BatchMode::Batch, BatchMode::NoBatch] {
        let mut play = Play::new(backends).await;
        let [red, green] =
            [0xff0000, 0x00ff00].map(|color| rect(mode, [0.0, 0.0, 40.0, 40.0], color));
        let node = play.add(SmoothGraphics::from_context(red));
        assert_eq!(play.pixel(20, 20).await, RED);
        let view = play.scene.view_mut::<SmoothGraphics>(node).unwrap();
        view.set_context(green);
        play.scene.mark_changed(node).unwrap();
        assert_eq!(play.pixel(20, 20).await, GREEN);
    }
}

async fn svg_export_round_trip_preserves_gradients_strokes_and_holes(backends: Backends) {
    let mut play = Play::new(backends).await;
    let original = Graphics::new();
    let colors = [[1.0, 0.0, 0.0, 1.0], [0.0, 0.0, 1.0, 1.0]];
    original
        .rect(4.0, 4.0, 40.0, 40.0)
        .fill(gradient(colors, false))
        .rect(14.0, 14.0, 20.0, 20.0)
        .cut();
    original
        .rect(54.0, 4.0, 40.0, 40.0)
        .fill(gradient(colors, true))
        .stroke(StrokeStyle {
            width: 4.0,
            ..Default::default()
        });
    original.rect(6.0, 60.0, 84.0, 24.0).stroke(StrokeStyle {
        fill: paint(Paint::Gradient(gradient(colors, false))),
        width: 8.0,
        ..Default::default()
    });
    let copy = Graphics::new();
    copy.svg(&original.to_svg().unwrap()).unwrap();
    let node = play.add(original);
    let before = play.capture().await;
    assert_eq!(pixel(&before, 24, 24), [0; 4]);
    assert!(pixel(&before, 8, 8)[0] > pixel(&before, 8, 39)[0]);
    assert!(pixel(&before, 74, 24)[0] > pixel(&before, 74, 40)[0]);
    assert_eq!(pixel(&before, 54, 20), WHITE);
    assert_eq!(pixel(&before, 48, 60)[3], 255);
    assert!(pixel(&before, 48, 60)[0] > pixel(&before, 48, 84)[0]);
    play.scene.destroy(node).unwrap();
    play.add(copy);
    assert_eq!(play.capture().await, before);
}

async fn translucent_gradients_keep_their_colors(backends: Backends) {
    for mode in [BatchMode::Batch, BatchMode::NoBatch] {
        for is_radial in [false, true] {
            let mut play = Play::new(backends).await;
            let color = |alpha| [32.0 / 255.0, 64.0 / 255.0, 96.0 / 255.0, alpha];
            let stops = [(0.0, 0.5), (0.8, 0.5), (1.0, 0.0)];
            let stops = stops.map(|(offset, alpha)| ColorStop {
                offset,
                color: color(alpha),
            });
            let kind = *gradient([[0.0; 4]; 2], is_radial).kind();
            let options = GradientOptions::default();
            let gradient = Gradient::new(kind, stops.to_vec(), options);
            let context = GraphicsContext::new();
            context.set_batch_mode(mode);
            context.rect(0.0, 0.0, 4.0, 4.0).fill(gradient);
            play.add(Graphics::from_context(context));
            let shown = play.pixel(2, 2).await;
            assert_near(shown, [32, 64, 96, 128], 2);
            assert_eq!(shown[3], 128);
        }
    }
}

/// The copy of the context fits both scenes, but not its division into draw calls.
async fn gradients_have_other_textures_in_every_scene(backends: Backends) {
    let mut play = Play::new(backends).await;
    let context = GraphicsContext::new();
    context.set_batch_mode(BatchMode::NoBatch);
    let red = gradient([[1.0, 0.0, 0.0, 1.0]; 2], false);
    let blue = gradient([[0.0, 0.0, 1.0, 1.0]; 2], false);
    context.rect(0.0, 0.0, 10.0, 10.0).fill(&red);
    context.rect(20.0, 0.0, 10.0, 10.0).fill(&blue);

    // Without any, both gradients only have the color of the fill.
    let (mut other, root) = new_scene();
    other.resources.remove::<GradientTextures>();
    let node = other.create_view(Graphics::from_context(context.clone()));
    other.add_child(root, node).unwrap();
    let report = other.update(&FrameInput {
        root,
        resolution: 1.0,
        delta_ms: 16.0,
    });
    assert!(!report.errors.is_empty());
    let mut frame = other.render_frame().unwrap();
    let options = harness::image(100, 100);
    let image = play.renderer.capture(&mut frame, &options).await.unwrap();
    assert_eq!([5, 25].map(|x| pixel(&image, x, 5)), [WHITE; 2]);

    play.add(Graphics::from_context(context));
    let image = play.capture().await;
    assert_eq!([5, 25].map(|x| pixel(&image, x, 5)), [RED, BLUE]);
}

async fn translucent_textures_keep_their_colors(backends: Backends) {
    let mut play = Play::new(backends).await;
    let pixels = [RED, [32, 64, 96, 128], RED];
    let source = harness::texture(&mut play.scene.textures, 3, &pixels);
    let texture = Texture::new(
        source,
        TextureFrame {
            frame: Some(Rectangle::new(1.0, 0.0, 1.0, 1.0)),
            ..TextureFrame::default()
        },
    );
    let graphics = Graphics::new();
    // In local space, PixiJS only cuts out the frame on its canvas renderer.
    graphics
        .rect(0.0, 0.0, 2.0, 2.0)
        .fill(paint(Paint::Texture {
            texture,
            matrix: Some(Matrix::new(2.0, 0.0, 0.0, 2.0, 0.0, 0.0)),
            space: TextureSpace::Global,
        }));
    play.add(graphics);
    // Premultiplied pixels have lost a little.
    assert_near(play.pixel(1, 1).await, [32, 64, 96, 128], 1);
}

async fn three_large_rectangles_have_twelve_vertices(backends: Backends) {
    let mut play = Play::new(backends).await;
    let graphics = Graphics::new();
    for at in [0.0, 1000.0, 2000.0] {
        graphics.rect(at, at, 1000.0, 1000.0);
    }
    graphics.fill("red");
    graphics.set_batch_mode(BatchMode::NoBatch);
    play.add(graphics);
    let stats = play.stats().await;
    let uniforms = 128;
    assert_eq!(stats.uploaded_bytes, 18 * 4 + 12 * 24 + uniforms);
}

async fn a_new_device_gets_all_drawings_again(backends: Backends) {
    let mut play = Play::new(backends).await;
    let texture = play.texture(GREEN);
    for mode in [BatchMode::Batch, BatchMode::NoBatch] {
        let context = GraphicsContext::new();
        context.set_batch_mode(mode);
        draw_all(&context, &texture);
        play.add(Graphics::from_context(context.clone()));
        play.add(SmoothGraphics::from_context(context));
    }
    let dashed = SmoothGraphics::new();
    dashed.set_dash_line(Some(&DashLineShader::new(4.0, 3.0)));
    dashed.move_to(0.0, 95.0).line_to(100.0, 95.0);
    dashed.stroke(StrokeStyle::new(4.0, 0xff00ff));
    play.add(dashed);
    let first = play.capture().await;
    let before = *play.renderer.stats();
    for _ in 0..2 {
        play.renderer.destroy();
        play.renderer.reopen(None).await.unwrap();
        assert_eq!(play.capture().await, first);
        let after = play.renderer.stats();
        assert_eq!(after.triangulations, 0);
        assert_eq!(after.uploaded_bytes, before.uploaded_bytes);
        assert_eq!(after.live_buffers, before.live_buffers);
        assert_eq!(after.live_textures, before.live_textures);
        assert_eq!(play.stats().await.uploaded_bytes, 0);
    }
}

/// PixiJS fails with more than 2046 of them on WebGPU.
async fn many_large_graphics_are_drawn(backends: Backends) {
    let mut play = Play::new(backends).await;
    let context = rect(BatchMode::NoBatch, [0.0, 0.0, 1.0, 1.0], 0xff0000);
    for index in 0..3000 {
        let node = play.add(Graphics::from_context(context.clone()));
        let position = [(index % 60) as f32, (index / 60) as f32];
        play.scene.set_position(node, position).unwrap();
    }
    let image = play.capture().await;
    let stats = play.renderer.stats();
    assert_eq!((stats.draw_calls, stats.buffer_uploads), (3000, 3));
    for (x, y) in [(0, 0), (59, 0), (7, 34), (59, 49)] {
        assert_eq!(pixel(&image, x, y), RED);
    }
}

async fn another_renderer_draws_the_same(backends: Backends) {
    for mode in [BatchMode::Batch, BatchMode::NoBatch] {
        let mut play = Play::new(backends).await;
        let context = rect(mode, [0.0, 0.0, 16.0, 16.0], 0xff0000);
        let node = play.add(Graphics::from_context(context));
        let first = play.capture().await;
        assert_eq!(pixel(&first, 8, 8), RED);
        play.renderer = open(backends).await;
        assert_eq!(play.capture().await, first);
        // The first one is destroyed before the second one has drawn anything.
        play.renderer.destroy();
        play.renderer = open(backends).await;
        assert_eq!(play.capture().await, first);

        // Nothing is left to draw, or to draw with.
        let view = play.scene.view::<Graphics>(node).unwrap();
        view.clear();
        assert_eq!(play.pixel(8, 8).await, [0; 4]);
        play.renderer.destroy();
        play.scene.destroy(node).unwrap();
        play.update();
    }
}

/// PixiJS cuts off the fraction of alpha.
async fn alpha_is_not_rounded(backends: Backends) {
    let mut play = Play::new(backends).await;
    let context = GraphicsContext::new();
    context
        .rect(0.0, 0.0, 10.0, 10.0)
        .fill(FillStyle::new(0xffffff, 0.5));
    play.add(Graphics::from_context(context.clone()));
    let smooth = play.add(SmoothGraphics::from_context(context.clone()));
    play.scene.set_position(smooth, [20.0, 0.0]).unwrap();
    for mode in [BatchMode::Batch, BatchMode::NoBatch] {
        context.set_batch_mode(mode);
        let image = play.capture().await;
        for x in [5, 25] {
            assert_eq!(pixel(&image, x, 5), [255, 255, 255, 127], "{mode:?}");
        }
    }
}

async fn smooth_graphics_do_not_snap(backends: Backends) {
    let options = RendererOptions {
        round_pixels: true,
        ..options(backends)
    };
    let rounded = WgpuRenderer::new(options).await.unwrap();
    for renderer in [open(backends).await, rounded] {
        let mut play = Play::with(renderer);
        for mode in [BatchMode::Batch, BatchMode::NoBatch] {
            let context = rect(mode, [0.0, 0.0, 10.0, 10.0], 0xff0000);
            let node = play.add(SmoothGraphics::from_context(context));
            play.scene.set_position(node, [0.45, 0.0]).unwrap();
            for round in [false, true] {
                play.scene.set_round_pixels(node, round).unwrap();
                let alpha = play.pixel(0, 5).await[3];
                assert!((130..150).contains(&alpha), "{mode:?} {alpha}");
            }
            play.scene.destroy(node).unwrap();
        }
    }
}

async fn color_masks_apply_to_large_graphics(backends: Backends) {
    let mut play = Play::new(backends).await;
    let context = GraphicsContext::new();
    context.rect(0.0, 0.0, 10.0, 10.0).fill(0xffffff);
    let nodes = [
        play.add(Graphics::from_context(context.clone())),
        play.add(SmoothGraphics::from_context(context.clone())),
    ];
    play.scene.set_position(nodes[1], [20.0, 0.0]).unwrap();
    for node in nodes {
        let effects = Effects {
            color_mask: Some([true, false, true, true]),
            ..Effects::default()
        };
        play.scene.set_effects(node, effects).unwrap();
    }
    for mode in [BatchMode::Batch, BatchMode::NoBatch] {
        context.set_batch_mode(mode);
        let image = play.capture().await;
        for x in [5, 25] {
            assert_eq!(pixel(&image, x, 5), [255, 0, 255, 255], "{mode:?}");
        }
    }
}

/// One fill of several shapes has different texture coordinates for each, in the same element.
async fn shapes_of_one_fill_have_their_own_coordinates(backends: Backends) {
    let mut play = Play::new(backends).await;
    let texture: Texture =
        harness::texture(&mut play.scene.textures, 2, &[RED, GREEN, BLUE, WHITE]).into();
    let context = GraphicsContext::new();
    context
        .rect(0.0, 0.0, 20.0, 20.0)
        .rect(40.0, 30.0, 40.0, 20.0)
        .fill(paint(Paint::Texture {
            texture,
            matrix: None,
            space: TextureSpace::Local,
        }));
    for is_smooth in [false, true] {
        let node = if is_smooth {
            play.add(SmoothGraphics::from_context(context.clone()))
        } else {
            play.add(Graphics::from_context(context.clone()))
        };
        for mode in [BatchMode::Batch, BatchMode::NoBatch] {
            context.set_batch_mode(mode);
            let image = play.capture().await;
            for (x, y, width, height) in [(0, 0, 20, 20), (40, 30, 40, 20)] {
                for (column, row, color) in
                    [(1, 1, RED), (3, 1, GREEN), (1, 3, BLUE), (3, 3, WHITE)]
                {
                    let at = (x + column * width / 4, y + row * height / 4);
                    assert_eq!(
                        pixel(&image, at.0, at.1),
                        color,
                        "{is_smooth} {mode:?} {at:?}"
                    );
                }
            }
        }
        play.scene.destroy(node).unwrap();
    }
}

/// Textures that the shader cannot read hide their shapes, like those that are missing.
async fn unusable_textures_hide_their_shapes(backends: Backends) {
    let mut play = Play::new(backends).await;
    let descriptor = TextureDescriptor {
        style: SamplerStyle {
            compare: Some(CompareFunction::Less),
            ..SamplerStyle::default()
        },
        ..TextureDescriptor::new(1, 1)
    };
    let texture = play.scene.textures.create(descriptor, RED.to_vec());
    let texture: Texture = texture.unwrap().into();
    let context = rect(BatchMode::Batch, [0.0, 0.0, 10.0, 10.0], 0x00ff00);
    context.rect(0.0, 0.0, 10.0, 10.0).fill(&texture);
    for mode in [BatchMode::Batch, BatchMode::NoBatch] {
        context.set_batch_mode(mode);
        let nodes = [
            play.add(Graphics::from_context(context.clone())),
            play.add(SmoothGraphics::from_context(context.clone())),
        ];
        play.scene.set_position(nodes[1], [20.0, 0.0]).unwrap();
        let image = play.capture().await;
        for x in [5, 25] {
            assert_eq!(pixel(&image, x, 5), GREEN, "{mode:?}");
        }
        for node in nodes {
            play.scene.destroy(node).unwrap();
        }
    }
}

/// Every call draws the context as it is at that time, and a target that a graphic shows is not drawn into itself.
async fn contexts_can_change_between_calls(backends: Backends) {
    for mode in [BatchMode::Batch, BatchMode::NoBatch] {
        let mut play = Play::new(backends).await;
        let descriptor = TextureDescriptor::new(20, 20);
        let targets = [(); 2].map(|()| {
            let library = &mut play.scene.textures;
            library.create_target(descriptor.clone()).unwrap()
        });
        let context = rect(mode, [0.0, 0.0, 20.0, 20.0], 0xff0000);
        let nodes = [
            play.add(Graphics::from_context(context.clone())),
            play.add(SmoothGraphics::from_context(context.clone())),
        ];
        let shows_itself = GraphicsContext::new();
        let texture: Texture = targets[1].into();
        shows_itself.rect(0.0, 0.0, 9.0, 20.0).fill(&texture);
        shows_itself.set_batch_mode(mode);
        for (target, color) in targets.into_iter().zip([0xff0000, 0x0000ff]) {
            context.clear().rect(0.0, 0.0, 20.0, 20.0).fill(color);
            play.update();
            let options = RenderOptions {
                target: harness::target(target),
                clear: Some([0.0; 4]),
                transform: None,
            };
            let mut frame = play.scene.render_frame().unwrap();
            play.renderer.render(&mut frame, &options).unwrap();
            let shown = [
                play.add(Graphics::from_context(shows_itself.clone())),
                play.add(SmoothGraphics::from_context(shows_itself.clone())),
            ];
            play.update();
            let mut frame = play.scene.render_frame().unwrap();
            let keep = RenderOptions {
                clear: None,
                ..options
            };
            play.renderer.render(&mut frame, &keep).unwrap();
            for node in shown {
                play.scene.destroy(node).unwrap();
            }
        }
        for (target, color) in targets.into_iter().zip([RED, BLUE]) {
            let library = &play.scene.textures;
            let image = play
                .renderer
                .read_texture(library, target, None, harness::TIMEOUT);
            let image = image.await.unwrap();
            assert_eq!(pixel(&image, 15, 10), color, "{mode:?}");
        }
        for node in nodes {
            play.scene.destroy(node).unwrap();
        }
    }
}

/// Pictures of large graphics that large graphics show in turn. Nothing of them is left.
async fn generated_textures_leave_nothing(backends: Backends) {
    let mut play = Play::new(backends).await;
    let context = rect(BatchMode::NoBatch, [0.0, 0.0, 10.0, 10.0], 0xff0000);
    play.add(Graphics::from_context(context));
    let mut live = Vec::new();
    for step in 0..12 {
        let drawn = rect(BatchMode::NoBatch, [0.0, 0.0, 8.0, 8.0], 0x0000ff);
        let node = play.add(SmoothGraphics::from_context(drawn));
        play.update();
        let mut frame = play.scene.render_frame().unwrap();
        let region = Rectangle::new(0.0, 0.0, 10.0, 10.0);
        let options = GenerateTextureOptions::new(region);
        let id = play
            .renderer
            .generate_texture(&mut frame, &options)
            .unwrap();
        play.scene.destroy(node).unwrap();
        let texture: Texture = id.into();
        let shown = GraphicsContext::new();
        shown.rect(20.0, 0.0, 10.0, 10.0).fill(&texture);
        shown.set_batch_mode(BatchMode::NoBatch);
        let node = play.add(Graphics::from_context(shown));
        let image = play.capture().await;
        let colors = [(5, 5, RED), (24, 4, BLUE), (29, 9, RED)];
        for (x, y, color) in colors {
            assert_eq!(pixel(&image, x, y), color, "step {step}");
        }
        play.scene.destroy(node).unwrap();
        play.scene.textures.destroy(id);
        let stats = play.stats().await;
        live.push((stats.live_buffers, stats.live_textures));
    }
    assert!(live[2..].iter().all(|now| *now == live[2]), "{live:?}");
}

/// Every level of these images has a color of its own, which shows wrong derivatives. Squares of different sizes touch
/// in the middle of the blocks of 2 by 2 pixels that derivatives are taken from.
async fn mipmaps_are_right_up_to_the_edges(backends: Backends) {
    let mut play = Play::new(backends).await;
    let color = |image: usize, level: usize| [15 * image as u8 + 15, 36 * level as u8, 200, 255];
    let images: Vec<Texture> = (0..16)
        .map(|image| {
            let descriptor = TextureDescriptor {
                mip_level_count: 7,
                style: harness::NEAREST,
                ..TextureDescriptor::new(64, 64)
            };
            let levels = (0..7).map(|level| color(image, level).repeat(1 << (12 - 2 * level)));
            let library = &mut play.scene.textures;
            let id = library.create_with_mipmaps(descriptor, levels.collect());
            id.unwrap().into()
        })
        .collect();

    // Left, top, size and number of each square.
    let mut squares = Vec::new();
    let mut top = -40.0;
    for row in 0..12 {
        let size = [32.0, 8.0, 16.0, 4.0][row % 4];
        for column in 0..(180.0_f32 / size).ceil() as usize {
            squares.push((column as f32 * size - 40.0, top, size, row + column));
        }
        top += size;
    }
    let (sin, cos) = 0.5_f32.sin_cos();
    let poses = [
        Matrix::new(1.0, 0.0, 0.0, 1.0, 0.3, 0.7),
        Matrix::new(cos, sin, -sin, cos, 30.3, -17.6),
        Matrix::new(-0.5, 0.0, 0.0, 0.5, 75.3, 25.7),
    ];
    for (pose, transform) in poses.into_iter().enumerate() {
        let scale = transform.a.hypot(transform.b);
        // For each pixel, the number of its square, the level, and how far away the closest edge is.
        let expected: Vec<_> = (0..10_000)
            .map(|index| {
                let [x, y] = [index % 100, index / 100].map(|place| place as f32 + 0.5);
                let place = transform.apply_inverse(Point::new(x, y));
                squares.iter().find_map(|(left, top, size, number)| {
                    let [x, y] = [place.x - left, place.y - top];
                    let distance = x.min(y).min(size - x).min(size - y) * scale;
                    let level = (64.0 / (size * scale)).log2().round() as usize;
                    (distance >= 0.0).then_some((*number, level, distance))
                })
            })
            .collect();
        for (used, is_smooth) in [1, 4, 16]
            .into_iter()
            .flat_map(|used| [(used, false), (used, true)])
        {
            let context = GraphicsContext::new();
            for (left, top, size, number) in &squares {
                let shape = context.rect(*left, *top, *size, *size);
                shape.fill(&images[number % used]);
            }
            let node = if is_smooth {
                play.add(SmoothGraphics::from_context(context.clone()))
            } else {
                play.add(Graphics::from_context(context.clone()))
            };
            play.scene.set_transform(node, transform).unwrap();
            for mode in [BatchMode::Batch, BatchMode::NoBatch] {
                context.set_batch_mode(mode);
                for antialias in [false, true] {
                    let options = CaptureOptions {
                        antialias,
                        ..image(100, 100)
                    };
                    let shown = play.capture_with(&options).await;
                    // Closer to an edge, colors are mixed, or it is not certain who gets the pixel.
                    let margin = if is_smooth || antialias { 1.0 } else { 0.01 };
                    let mut compared = 0;
                    for (index, expected) in (0..).zip(&expected) {
                        let Some((number, level, distance)) = expected else {
                            continue;
                        };
                        if *distance < margin {
                            continue;
                        }
                        let (x, y) = (index % 100, index / 100);
                        assert_eq!(
                            pixel(&shown, x, y),
                            color(number % used, *level),
                            "{x} {y}, pose {pose}, {used} images, smooth {is_smooth}, {mode:?}, antialias {antialias}"
                        );
                        compared += 1;
                    }
                    assert!(compared > 2_000, "{compared}");
                }
            }
            play.scene.destroy(node).unwrap();
        }
    }
}

/// Without this, drawing is slower, but looks the same.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen_test::wasm_bindgen_test]
async fn webgl_shaders_leave_derivatives_to_the_sampler() {
    #[wasm_bindgen::prelude::wasm_bindgen(module = "/tests/gpu/webgl.js")]
    extern "C" {
        #[wasm_bindgen(js_name = shaderSources)]
        fn shader_sources(canvas: &web_sys::OffscreenCanvas) -> js_sys::Array;
    }
    let canvas = web_sys::OffscreenCanvas::new(4, 4).unwrap();
    let sources = shader_sources(&canvas);
    let options = RendererOptions {
        screen: Some(rpixi_render::gpu::Screen::OffscreenCanvas(canvas)),
        width: 4.0,
        height: 4.0,
        ..options(Backends::GL)
    };
    let mut play = Play::with(WgpuRenderer::new(options).await.unwrap());
    let image = play.texture(RED);
    for mode in [BatchMode::Batch, BatchMode::NoBatch] {
        let context = GraphicsContext::new();
        context.rect(0.0, 0.0, 10.0, 10.0).fill(0xffffff);
        context.rect(0.0, 0.0, 10.0, 10.0).fill(&image);
        context.set_batch_mode(mode);
        play.add(Graphics::from_context(context.clone()));
        play.add(SmoothGraphics::from_context(context));
    }
    play.capture().await;

    let sources = sources.iter().filter_map(|source| source.as_string());
    let functions: Vec<_> = sources
        .filter_map(|source| {
            let (_, function) = source.split_once("vec4 sampleTextureImplicit(")?;
            Some(function.split_once("\n}")?.0.to_owned())
        })
        .collect();
    // At least one for plain and one for smooth graphics, each with the batcher and without.
    assert!(functions.len() >= 4, "{}", functions.len());
    for function in functions {
        assert!(function.contains(" texture("), "{function}");
        assert!(!function.contains("textureGrad"), "{function}");
        assert!(!function.contains("do {"), "{function}");
    }
}

on_all_backends!(
    a_new_device_gets_all_drawings_again,
    alpha_is_applied_once,
    alpha_is_not_rounded,
    another_renderer_draws_the_same,
    both_ways_look_the_same,
    color_masks_apply_to_large_graphics,
    contexts_are_uploaded_once,
    contexts_can_be_replaced,
    contexts_can_change_between_calls,
    copies_are_freed_with_their_context,
    corners_snap_to_whole_pixels,
    dashed_strokes_show_their_texture,
    edges_are_antialiased_without_multisampling,
    fills_and_strokes_are_smooth,
    gaps_of_dashed_strokes_are_hidden,
    generated_textures_leave_nothing,
    gradients_have_other_textures_in_every_scene,
    graphics_drawn_again_keep_their_buffers,
    graphics_that_stay_the_same_cost_nothing,
    many_large_graphics_are_drawn,
    mipmaps_are_right_up_to_the_edges,
    mirrored_fills_are_smooth,
    missing_textures_only_hide_their_shapes,
    more_textures_than_a_draw_call_has,
    payloads_of_others_are_errors,
    plain_and_smooth_views_share_a_context,
    shapes_of_one_fill_have_their_own_coordinates,
    smooth_graphics_do_not_snap,
    smooth_strokes_cover_what_plain_ones_do,
    textured_fills_next_to_plain_ones,
    three_large_rectangles_have_twelve_vertices,
    translucent_gradients_keep_their_colors,
    svg_export_round_trip_preserves_gradients_strokes_and_holes,
    translucent_textures_keep_their_colors,
    unusable_textures_hide_their_shapes,
);

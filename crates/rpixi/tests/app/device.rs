//! Applications whose device gets lost.

use std::cell::Cell;
use std::collections::VecDeque;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::task::{Wake, Waker};

use rpixi::app::testing::Opening;
use rpixi::app::{App, Context, DestroyOptions, DeviceEvent};
use rpixi::assets::AssetsOptions;
use rpixi::events::{EventPhase, EventType, FederatedEvent, SceneEvents, notify_listeners};
use rpixi_core::graphics::{BatchMode, DashLineShader, Graphics, GraphicsContext, SmoothGraphics};
use rpixi_core::interface::{
    CacheOptions, CaptureOptions, CapturedImage, ColorStop, Gradient, GradientKind,
    GradientOptions, NodeId, NodeKind, RenderError, RenderOptions, RenderTarget, StrokeStyle,
    Texture, TextureCompression, TextureDescriptor,
};
use rpixi_core::math::Point;
use rpixi_core::scene::Sprite;
use rpixi_core::shapes::Rectangle;
use rpixi_render::GenerateTextureOptions;
use rpixi_render::registry::ManualClock;
use rpixi_render::wgpu::Backends;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

use crate::drawing::{TIMEOUT, on_all_backends, options, rows};
use crate::support::{Log, Stand, square};

/// Writes down what the application is told.
fn listen(app: &mut App) -> Log<String> {
    let log = Log::default();
    let events = log.clone();
    app.with(|cx| {
        cx.app.on_device(move |_, event| {
            events.add(match event {
                DeviceEvent::Lost(reason) => format!("lost: {reason}"),
                DeviceEvent::Failed(_) => "failed".to_owned(),
                DeviceEvent::Restored => "restored".to_owned(),
                _ => unreachable!(),
            });
        });
    });
    log
}

const fn image(width: u32, height: u32) -> CaptureOptions {
    CaptureOptions {
        width,
        height,
        clear: [0.0; 4],
        transform: None,
        antialias: false,
        timeout: TIMEOUT,
    }
}

#[test]
fn everything_but_drawing_goes_on_without_a_device() {
    let mut stand = Stand::new();
    let log = listen(&mut stand.app);
    let calls = Log::default();
    let sprite = stand.app.with(|cx| {
        cx.app.ticker.add(calls.entry("tick"));
        let entries = calls.clone();
        cx.app.on_resize(move |_| entries.add("resize"));
        let sprite = square(cx.scene, cx.app.stage(), 1, [255; 4]);
        let entries = calls.clone();
        cx.scene
            .on(sprite, EventType::Click, move |_, _| entries.add("click"))
            .unwrap();
        sprite
    });
    assert!(stand.step(16.0).is_presented);
    assert_eq!(calls.take(), ["tick"]);

    stand.devices.set_opening(Opening::Waits);
    stand.devices.lose("gone");
    for _ in 0..3 {
        assert!(!stand.step(16.0).is_presented);
    }
    assert_eq!(calls.take(), ["tick"; 3]);
    assert_eq!(log.take(), ["lost: gone"]);
    stand.app.with(|cx| {
        cx.resize(20.0, 10.0, 2.0);
        assert_eq!(cx.app.renderer().size(), (40, 20));
        let mut event = FederatedEvent::new(EventType::Click);
        event.phase = EventPhase::AtTarget;
        notify_listeners(cx, sprite, &mut event);
        let entries = calls.clone();
        cx.spawn(async {}, move |_, ()| entries.add("task"));

        // Nothing waits for the new device.
        let lost = || RenderError::Lost("gone".to_owned());
        assert_eq!(cx.render_stage(), Err(lost()));
        let region = GenerateTextureOptions::new(Rectangle::new(0.0, 0.0, 1.0, 1.0));
        assert_eq!(cx.generate_texture(sprite, &region), Err(lost()));
        let captured = cx.capture(sprite, 1.0, &image(1, 1));
        cx.spawn(captured, move |_, image| assert_eq!(image, Err(lost())));
        assert!(!cx.app.recover());
    });
    settle(&mut stand.app);
    assert_eq!(calls.take(), ["resize", "click", "task"]);
    assert_eq!(stand.devices.openings(), 1);

    stand.devices.set_opening(Opening::Works);
    assert!(stand.step(16.0).is_presented);
    assert_eq!(log.take(), ["restored"]);
    stand.app.with(|cx| {
        assert_eq!(cx.app.renderer().lost(), None);
        assert!(!cx.app.recover());
        cx.render_stage().unwrap();
    });
    assert_eq!(stand.devices.openings(), 1);
}

/// Tasks end without frames, and nobody waits for the device.
fn settle(app: &mut App) {
    let mut context = std::task::Context::from_waker(Waker::noop());
    assert!(app.poll_settled(&mut context).is_ready());
}

#[test]
fn nothing_is_tried_after_a_failure_until_the_application_wants_it() {
    let mut stand = Stand::new();
    let log = listen(&mut stand.app);
    stand.step(16.0);
    stand.devices.set_opening(Opening::Fails);
    stand.devices.lose("gone");
    for _ in 0..100 {
        assert!(!stand.step(1000.0).is_presented);
    }
    assert_eq!(log.take(), ["lost: gone", "failed"]);
    assert_eq!(stand.devices.openings(), 1);

    assert!(stand.app.with(|cx| cx.app.recover()));
    assert!(!stand.app.with(|cx| cx.app.recover()));
    stand.step(16.0);
    assert_eq!(log.take(), ["failed"]);
    assert_eq!(stand.devices.openings(), 2);

    // A listener can do it, too. It could go on forever, but never keeps a frame from ending.
    let id = stand.app.with(|cx| {
        cx.app.on_device(|cx, event| {
            if matches!(event, DeviceEvent::Failed(_)) {
                assert!(cx.app.recover());
            }
        })
    });
    assert!(stand.app.with(|cx| cx.app.recover()));
    stand.step(16.0);
    let tries = stand.devices.openings();
    assert!((4..20).contains(&tries), "{tries}");
    stand.devices.set_opening(Opening::Works);
    assert!(stand.step(16.0).is_presented);
    assert_eq!(log.take().last().unwrap(), "restored");
    assert!(stand.app.with(|cx| cx.app.off_device(id)));
    assert!(!stand.app.with(|cx| cx.app.off_device(id)));
}

/// That its device goes away is no loss.
#[test]
fn an_application_that_ends_wants_no_other_device() {
    for has_exited in [false, true] {
        let mut stand = Stand::new();
        let log = listen(&mut stand.app);
        stand.step(16.0);
        if has_exited {
            stand.app.with(|cx| cx.app.exit());
            stand.step(16.0);
        }
        let devices = Rc::clone(&stand.devices);
        stand.app.destroy(&DestroyOptions::default());
        assert_eq!(log.take(), [""; 0]);
        assert_eq!(devices.openings(), 0);
    }
}

#[test]
fn the_application_can_end_without_a_device() {
    // In the callback that hears of it.
    let mut stand = Stand::new();
    stand.app.with(|cx| {
        cx.app.on_device(|cx, _| cx.app.exit());
        cx.app.on_device(|_, _| panic!("the application has ended"));
    });
    stand.devices.lose("gone");
    stand.step(16.0);
    assert!(stand.app.has_ended());
    assert_eq!(stand.devices.openings(), 0);

    // While there will be a new one soon.
    let mut stand = Stand::new();
    let unused = Rc::strong_count(&stand.devices);
    stand.devices.set_opening(Opening::Waits);
    stand.devices.lose("gone");
    stand.step(16.0);
    assert_eq!(Rc::strong_count(&stand.devices), unused + 1);
    stand.app.destroy(&DestroyOptions::default());
    assert_eq!(Rc::strong_count(&stand.devices), 1);
}

struct Count(AtomicU32);

impl Wake for Count {
    fn wake(self: Arc<Self>) {
        self.0.fetch_add(1, Ordering::Relaxed);
    }
}

/// Whoever runs the application hears of a loss and of a new device even if there are no frames.
#[test]
fn a_stopped_ticker_does_not_hide_a_loss() {
    for (has_drawn, draws_itself) in [(true, false), (true, true), (false, false)] {
        let mut stand = Stand::new();
        let log = listen(&mut stand.app);
        stand.app.with(|cx| {
            cx.app.ticker.stop();
            if has_drawn {
                cx.render_stage().unwrap();
            }
            if draws_itself {
                cx.app.on_device(|cx, event| {
                    if matches!(event, DeviceEvent::Restored) {
                        cx.render_stage().unwrap();
                    }
                });
            }
        });
        let shown = stand.frames.get();
        let count = Arc::new(Count(AtomicU32::new(0)));
        let waker = Waker::from(Arc::clone(&count));
        stand.app.run_tasks();
        stand.app.wake_by(&waker);
        assert_eq!(count.0.load(Ordering::Relaxed), 0);

        stand.devices.set_opening(Opening::Waits);
        stand.devices.lose("gone");
        assert_eq!(count.0.load(Ordering::Relaxed), 1);
        stand.app.run_tasks();
        assert_eq!(log.take(), ["lost: gone"]);
        stand.app.wake_by(&waker);
        assert_eq!(count.0.load(Ordering::Relaxed), 1);

        stand.devices.set_opening(Opening::Works);
        assert_eq!(count.0.load(Ordering::Relaxed), 2);
        stand.app.run_tasks();
        assert_eq!(log.take(), ["restored"]);
        // The picture comes back once, unless the application has already taken care of it.
        let frame = stand.app.frame().unwrap();
        assert_eq!(frame.is_presented, has_drawn && !draws_itself);
        assert!(!stand.app.frame().unwrap().is_presented);
        assert_eq!(stand.frames.get(), shown + u32::from(has_drawn));

        // The new one can get lost, too.
        stand.app.wake_by(&waker);
        let wakes = count.0.load(Ordering::Relaxed);
        stand.devices.lose("again");
        assert_eq!(count.0.load(Ordering::Relaxed), wakes + 1);
        stand.app.run_tasks();
        assert_eq!(log.take()[0], "lost: again");
    }
}

/// An application on each backend, and how its device gets lost.
pub struct Device {
    pub app: App,
    clock: ManualClock,
    log: Log<String>,
    events: VecDeque<String>,
    #[cfg(target_arch = "wasm32")]
    canvas: web_sys::HtmlCanvasElement,
    #[cfg(target_arch = "wasm32")]
    extension: Option<web_sys::WebglLoseContext>,
}

/// Takes the device away. Only with WebGPU, this is noticed a little later.
fn steal(cx: &mut Context<'_>, #[cfg(target_arch = "wasm32")] canvas: &web_sys::HtmlCanvasElement) {
    let renderer = cx.app.wgpu().unwrap();
    #[cfg(target_arch = "wasm32")]
    if renderer.gpu().info().backend == rpixi_core::interface::Backend::WebGl2 {
        crate::canvas::lose_context_extension(canvas).lose_context();
        return;
    }
    renderer.gpu().device().destroy();
    // Otherwise it is only noticed when something is drawn.
    #[cfg(not(target_arch = "wasm32"))]
    {
        let wait = rpixi_render::wgpu::PollType::wait_indefinitely();
        _ = renderer.gpu().device().poll(wait);
    }
}

impl Device {
    pub async fn new(backends: Backends) -> Self {
        let clock = ManualClock::default();
        let mut options = options(backends);
        options.renderer.clock = Rc::new(clock.clone());
        #[cfg(target_arch = "wasm32")]
        let canvas = crate::canvas::new_canvas();
        #[cfg(target_arch = "wasm32")]
        {
            options.renderer.screen = Some(canvas.clone().into());
        }
        let mut app = App::open(options).await.unwrap();
        let log = listen(&mut app);
        #[cfg(target_arch = "wasm32")]
        let extension =
            (backends == Backends::GL).then(|| crate::canvas::lose_context_extension(&canvas));
        Self {
            app,
            clock,
            log,
            events: VecDeque::new(),
            #[cfg(target_arch = "wasm32")]
            canvas,
            #[cfg(target_arch = "wasm32")]
            extension,
        }
    }

    fn steal(&self) -> impl Fn(&mut Context<'_>) + 'static {
        #[cfg(target_arch = "wasm32")]
        let canvas = self.canvas.clone();
        move |cx| {
            steal(
                cx,
                #[cfg(target_arch = "wasm32")]
                &canvas,
            );
        }
    }

    pub fn lose(&mut self) {
        let steal = self.steal();
        self.app.with(|cx| steal(cx));
    }

    /// Draws one frame after the other until something has happened.
    async fn next_event(&mut self) -> String {
        for _ in 0..2000 {
            self.events.extend(self.log.take());
            if let Some(event) = self.events.pop_front() {
                return event;
            }
            self.clock.advance(16.0);
            self.app.frame().unwrap();
            #[cfg(target_arch = "wasm32")]
            crate::canvas::sleep(1).await;
        }
        panic!("nothing has happened");
    }

    pub async fn notice_loss(&mut self) {
        let event = self.next_event().await;
        assert!(event.starts_with("lost: "), "{event}");
    }

    /// Goes on until the application has a new device.
    pub async fn recover(&mut self) {
        #[cfg(target_arch = "wasm32")]
        if let Some(extension) = &self.extension {
            crate::canvas::sleep(20).await;
            self.app.frame().unwrap();
            assert_eq!(self.log.take(), [""; 0]);
            extension.restore_context();
        }
        assert_eq!(self.next_event().await, "restored");
    }

    async fn capture(&mut self, node: NodeId) -> Result<Vec<String>, RenderError> {
        let image = self.picture(node, 4, 2).await;
        image.map(|image| rows(&image))
    }

    pub async fn picture(
        &mut self,
        node: NodeId,
        width: u32,
        height: u32,
    ) -> Result<CapturedImage, RenderError> {
        let options = image(width, height);
        let capture = self.app.with(|cx| cx.capture(node, 1.0, &options));
        capture.await
    }
}

/// With everything that the renderer keeps for the next frame: textures, a cached group, and a texture that only exists
/// on the GPU, which the application has to draw again.
async fn the_picture_is_the_same_on_a_new_device(backends: Backends) {
    let mut device = Device::new(backends).await;
    let (stage, red) = device.app.with(|cx| {
        let stage = cx.app.stage();
        let red = square(cx.scene, stage, 1, [255, 0, 0, 255]);
        let cached = cx.scene.create(NodeKind::Container);
        cx.scene.add_child(stage, cached).unwrap();
        cx.scene
            .set_cache(cached, Some(CacheOptions::default()))
            .unwrap();
        let green = square(cx.scene, cached, 1, [0, 255, 0, 255]);
        cx.scene.set_position(green, (1.0, 0.0)).unwrap();

        let hidden = cx.scene.create(NodeKind::Container);
        square(cx.scene, hidden, 1, [0, 0, 255, 255]);
        let target = cx
            .scene
            .textures
            .create_target(TextureDescriptor::new(1, 1))
            .unwrap();
        let drawn = cx.scene.create(Sprite::new(target));
        cx.scene.set_position(drawn, (3.0, 1.0)).unwrap();
        cx.scene.add_child(stage, drawn).unwrap();
        let options = RenderOptions {
            target: RenderTarget::texture(target),
            ..RenderOptions::default()
        };
        cx.render(hidden, &options).unwrap();
        cx.app.on_device(move |cx, event| {
            if matches!(event, DeviceEvent::Restored) {
                cx.render(hidden, &options).unwrap();
            }
        });
        (stage, red)
    });
    for round in 0..4_u8 {
        let x = f32::from(round % 2) * 2.0;
        let expected = if round % 2 == 0 { "RG.." } else { ".GR." };
        let change = |cx: &mut Context<'_>| cx.scene.set_position(red, (x, 0.0)).unwrap();
        // In one half of the rounds, nodes change while there is no device.
        let is_late = round >= 2;
        if !is_late {
            device.app.with(change);
        }
        device.lose();
        device.notice_loss().await;
        if is_late {
            device.app.with(change);
        }
        device.recover().await;
        device.clock.advance(16.0);
        assert!(device.app.frame().unwrap().report.errors.is_empty());
        let shown = device.capture(stage).await.unwrap();
        assert_eq!(shown, [expected, "...B"], "{round}");
        device.app.with(|cx| {
            let renderer = cx.app.wgpu().unwrap();
            assert_eq!(renderer.gpu().take_errors(), [""; 0]);
        });
    }
}

const RED_IMAGE: &str = "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='1' height='1'%3E\
    %3Crect width='1' height='1' fill='red'/%3E%3C/svg%3E";

/// Everything that needs something else from the device: plain shapes, a texture, a gradient and lines.
fn draw_shapes(context: &GraphicsContext, texture: &Texture, color: u32) {
    let stops = [(0.0, [1.0, 1.0, 0.0, 1.0]), (1.0, [0.0, 0.5, 1.0, 1.0])];
    let gradient = Rc::new(Gradient::new(
        GradientKind::Linear {
            start: Point::ZERO,
            end: Point::new(0.0, 1.0),
        },
        stops
            .map(|(offset, color)| ColorStop { offset, color })
            .to_vec(),
        GradientOptions::default(),
    ));
    context.clear().rect(0.0, 0.0, 14.0, 14.0).fill(color);
    context.circle(24.0, 8.0, 7.0).fill(&gradient);
    context.rect(0.0, 16.0, 14.0, 14.0).fill(texture);
    context
        .move_to(17.0, 18.0)
        .line_to(30.0, 29.0)
        .stroke(StrokeStyle::new(3.0, color));
}

/// Graphics that are batched, that are large enough for a pipe of their own, smooth, dashed and in a cached group. Their
/// contexts change while there is no device.
async fn graphics_are_the_same_on_a_new_device(backends: Backends) {
    const COLORS: [u32; 2] = [0xff0000, 0x00ff00];
    let mut device = Device::new(backends).await;
    let (stage, cached, texture, contexts) = device.app.with(|cx| {
        let pixels = [
            [255, 0, 0, 255],
            [0, 255, 0, 255],
            [0, 0, 255, 255],
            [255; 4],
        ];
        let descriptor = TextureDescriptor::new(2, 2);
        let pixels = pixels.as_flattened().to_vec();
        let texture = cx.scene.textures.create(descriptor, pixels).unwrap();
        let contexts = [(); 4].map(|()| GraphicsContext::new());
        let [batched, large, smooth, dashed] = &contexts;
        batched.set_batch_mode(BatchMode::Batch);
        large.set_batch_mode(BatchMode::NoBatch);
        dashed.set_dash_line(Some(&DashLineShader::new(3.0, 2.0)));
        let nodes = [
            cx.scene
                .create_view(Graphics::from_context(batched.clone())),
            cx.scene.create_view(Graphics::from_context(large.clone())),
            cx.scene
                .create_view(SmoothGraphics::from_context(smooth.clone())),
            cx.scene
                .create_view(SmoothGraphics::from_context(dashed.clone())),
            cx.scene.create_view(Graphics::from_context(large.clone())),
        ];
        let stage = cx.app.stage();
        let cached = cx.scene.create(NodeKind::Container);
        cx.scene.add_child(stage, cached).unwrap();
        cx.scene
            .set_cache(cached, Some(CacheOptions::default()))
            .unwrap();
        for (index, node) in nodes.into_iter().enumerate() {
            let place = ((index % 3) as f32 * 32.0, (index / 3) as f32 * 32.0);
            cx.scene.set_position(node, place).unwrap();
            let parent = if index == 4 { cached } else { stage };
            cx.scene.add_child(parent, node).unwrap();
        }
        (stage, cached, Texture::from(texture), contexts)
    });
    let mut expected = Vec::new();
    for round in 0..6 {
        for context in &contexts {
            draw_shapes(context, &texture, COLORS[round % 2]);
        }
        // It does not follow its content.
        let update = |cx: &mut Context<'_>| cx.scene.update_cache(cached).unwrap();
        device.app.with(update);
        if round >= 2 {
            device.recover().await;
        }
        device.clock.advance(16.0);
        assert!(device.app.frame().unwrap().report.errors.is_empty());
        let shown = device.picture(stage, 96, 64).await.unwrap();
        let cx = device.app.context();
        let renderer = cx.app.wgpu().unwrap();
        assert_eq!(renderer.gpu().take_errors(), [""; 0], "{round}");
        let stats = *renderer.stats();
        if round < 2 {
            // None of them is empty. Dashes hide the fills, and the last cell has no graphics.
            for cell in 0..6 {
                let pixel = |x: usize, y: usize| {
                    let (x, y) = (cell % 3 * 32 + x, cell / 3 * 32 + y);
                    &shown.pixels[4 * (y * 96 + x)..][..4]
                };
                let color = [[255, 0, 0, 255], [0, 255, 0, 255]][round];
                let filled = if [3, 5].contains(&cell) {
                    [0; 4]
                } else {
                    color
                };
                assert_eq!(pixel(7, 1), filled, "{round}, {cell}");
                assert_eq!(pixel(18, 18)[3] > 200, cell != 5, "{round}, {cell}");
            }
            expected.push((shown, None));
        } else {
            let (picture, live) = &mut expected[round % 2];
            assert!(shown == *picture, "{round}");
            let now = (stats.live_textures, stats.live_buffers);
            assert_eq!(*live.get_or_insert(now), now, "{round}");
        }
        if round >= 1 {
            device.lose();
            device.notice_loss().await;
        }
    }
}

/// The application can be busy with anything when it happens.
async fn a_device_can_be_lost_at_any_time(backends: Backends) {
    for moment in [
        "ticker", "event", "task", "image", "listener", "capture", "recovery",
    ] {
        let mut device = Device::new(backends).await;
        let steal = device.steal();
        let has_stolen = Rc::new(Cell::new(false));
        let is_over = Rc::clone(&has_stolen);
        let steal = move |cx: &mut Context<'_>| {
            if !is_over.replace(true) {
                steal(cx);
            }
        };
        let red = device.app.with(|cx| {
            let red = square(cx.scene, cx.app.stage(), 1, [255, 0, 0, 255]);
            // There is only a screen on the web.
            _ = cx.render_stage();
            red
        });
        match moment {
            "ticker" => device.app.with(|cx| {
                cx.app.ticker.add(move |cx, _| steal(cx));
            }),
            "event" => device.app.with(|cx| {
                cx.scene
                    .on(red, EventType::Click, move |cx, _| steal(cx))
                    .unwrap();
                let mut event = FederatedEvent::new(EventType::Click);
                event.phase = EventPhase::AtTarget;
                notify_listeners(cx, red, &mut event);
                _ = cx.render_stage();
            }),
            "task" => device.app.with(|cx| {
                cx.spawn(async {}, move |cx, ()| steal(cx));
            }),
            // It is ready some time before the new device or after it.
            "image" => device.app.with(|cx| {
                let image = cx.app.assets.load::<Texture>(RED_IMAGE);
                cx.spawn(image, |cx, image| {
                    let sprite = cx.scene.create(Sprite::new(image.unwrap()));
                    cx.scene.set_position(sprite, (2.0, 0.0)).unwrap();
                    cx.scene.add_child(cx.app.stage(), sprite).unwrap();
                });
                steal(cx);
            }),
            // The new device gets lost as well.
            "listener" => {
                device.app.with(|cx| {
                    cx.app.on_device(move |cx, event| {
                        if matches!(event, DeviceEvent::Restored) {
                            steal(cx);
                        }
                    });
                });
                device.lose();
                device.notice_loss().await;
                device.recover().await;
            }
            "capture" => {
                let capture = device.app.with(|cx| {
                    let capture = cx.capture(red, 1.0, &image(4, 2));
                    steal(cx);
                    capture
                });
                let image = capture.await;
                assert!(matches!(image, Err(RenderError::Lost(_))), "{image:?}");
            }
            _ => {
                device.lose();
                // The context is back, and lost again before the application uses it.
                #[cfg(target_arch = "wasm32")]
                if let Some(extension) = &device.extension {
                    device.app.frame().unwrap();
                    crate::canvas::sleep(20).await;
                    extension.restore_context();
                    crate::canvas::sleep(20).await;
                    extension.lose_context();
                }
            }
        }
        device.notice_loss().await;
        device.recover().await;
        device.app.settled().await;
        let first = if moment == "image" { "R.R." } else { "R..." };
        let stage = device.app.context().app.stage();
        let shown = device.capture(stage).await.unwrap();
        assert_eq!(shown, [first, "...."], "{moment}");
    }
}

async fn losses_leave_nothing_behind(backends: Backends) {
    let mut device = Device::new(backends).await;
    let stage = device.app.with(|cx| {
        square(cx.scene, cx.app.stage(), 1, [255, 0, 0, 255]);
        cx.app.stage()
    });
    let mut live = None;
    for round in 0..20 {
        device.clock.advance(16.0);
        device.app.frame().unwrap();
        assert_eq!(device.capture(stage).await.unwrap(), ["R...", "...."]);
        let stats = *device.app.context().app.wgpu().unwrap().stats();
        let now = (stats.live_textures, stats.live_buffers);
        assert_eq!(*live.get_or_insert(now), now, "{round}");
        device.lose();
        device.notice_loss().await;
        device.recover().await;
    }
}

/// Which file is loaded depends on what the GPU supports.
async fn assets_know_the_formats_of_every_device(backends: Backends) {
    let mut device = Device::new(backends).await;
    let info = device.app.context().app.renderer().info().clone();
    let expected = [
        (TextureCompression::Bc, "image.bc7.dds"),
        (TextureCompression::Astc, "image.astc"),
        (TextureCompression::Etc2, "image.etc2.ktx"),
    ]
    .into_iter()
    .find(|(family, _)| info.texture_compressions.contains(family))
    .map_or("image.png", |(_, name)| name);
    device.app.with(|cx| {
        let assets = &cx.app.assets;
        assets.add((
            "image",
            ["image.png", "image.etc2.ktx", "image.astc", "image.bc7.dds"],
        ));
        cx.spawn(assets.init(AssetsOptions::default()), |_, result| {
            result.unwrap();
        });
    });
    assert!(file(&mut device).await.ends_with(expected), "{info:?}");

    // As if that had been another GPU.
    let assets = &device.app.context().app.assets;
    if info.texture_compressions.is_empty() {
        assets.set_texture_compressions(&[TextureCompression::Bc]);
        assert!(file(&mut device).await.ends_with("image.bc7.dds"));
    } else {
        assets.set_texture_compressions(&[]);
        assert!(file(&mut device).await.ends_with("image.png"));
    }

    device.lose();
    device.notice_loss().await;
    device.recover().await;
    assert!(file(&mut device).await.ends_with(expected), "{info:?}");

    async fn file(device: &mut Device) -> String {
        // Whatever is loaded waits until it is known which files to prefer.
        device.app.with(|cx| {
            let image = cx.app.assets.load::<Texture>(RED_IMAGE);
            cx.spawn(image, |_, image| _ = image.unwrap());
        });
        device.app.settled().await;
        let resolved = device.app.context().app.assets.resolve("image");
        resolved.src.clone()
    }
}

/// Sizes that came while there was no device are those of the new one.
async fn the_size_can_change_without_a_device(backends: Backends) {
    let mut device = Device::new(backends).await;
    let stage = device.app.with(|cx| {
        let stage = cx.app.stage();
        for x in 0..8_u8 {
            let color = [[255, 0, 0, 255], [0, 255, 0, 255]][usize::from(x % 2)];
            let node = square(cx.scene, stage, 1, color);
            cx.scene.set_position(node, (x.into(), 0.0)).unwrap();
        }
        _ = cx.render_stage();
        stage
    });
    device.lose();
    device.notice_loss().await;
    device.app.with(|cx| cx.resize(6.0, 1.0, 1.0));
    device.recover().await;
    device.clock.advance(16.0);
    let frame = device.app.frame().unwrap();
    assert!(frame.report.errors.is_empty());
    #[cfg(target_arch = "wasm32")]
    {
        assert!(frame.is_presented);
        assert_eq!(crate::canvas::shown(&device.canvas), ["RGRGRG"]);
    }
    assert_eq!(device.app.context().app.renderer().size(), (6, 1));
    assert_eq!(device.capture(stage).await.unwrap(), ["RGRG", "...."]);
}

on_all_backends!(
    the_picture_is_the_same_on_a_new_device,
    graphics_are_the_same_on_a_new_device,
    a_device_can_be_lost_at_any_time,
    losses_leave_nothing_behind,
    assets_know_the_formats_of_every_device,
    the_size_can_change_without_a_device,
);

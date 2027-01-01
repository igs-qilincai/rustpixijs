//! Lost devices, and what comes after them.
//!
//! Ported from PixiJS v8.24.0 src/rendering/renderers/gpu/__tests__/GpuDeviceSystem.test.ts, the cases about device loss.
//! The one with a shared device is `devices_can_be_shared` in targets.rs.

use std::cell::Cell;
use std::pin::pin;
use std::rc::Rc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Wake, Waker};

use rpixi_core::bounds::Bounds;
use rpixi_core::graphics::{BatchMode, Graphics, GraphicsContext, SmoothGraphics};
use rpixi_core::interface::{
    BlendMode, CacheOptions, ElementDesc, ElementKey, Filter, FilterProgram, NodeState, Payload,
    PipeId, RenderError, RenderGroup, RenderGroupId, RenderOptions, Renderer, Shader,
    TextureDescriptor,
};
use rpixi_core::math::Matrix;
use rpixi_render::filter::fragment_source;
use rpixi_render::gpu::{Gpu, Screen};
use rpixi_render::registry::{
    CustomItem, CustomPipe, DrawPass, FilterPass, FilterPipe, PipeContext, TargetInfo,
};
use rpixi_render::wgpu::{self, Backends, DeviceLostReason};
use rpixi_render::{RendererOptions, WgpuRenderer};

use crate::graphics::Play;
use crate::harness::*;
use crate::random::Drawing;
use crate::world::World;

/// What the renderer needs to be opened, and a way to take the device from it.
pub struct Device {
    #[cfg(target_arch = "wasm32")]
    canvas: web_sys::OffscreenCanvas,
}

impl Device {
    #[cfg(target_arch = "wasm32")]
    pub fn new() -> Self {
        let canvas = web_sys::OffscreenCanvas::new(4, 4).unwrap();
        Self { canvas }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub const fn new() -> Self {
        Self {}
    }

    #[cfg(target_arch = "wasm32")]
    #[expect(clippy::unnecessary_wraps, reason = "there is none on desktop")]
    pub fn screen(&self) -> Option<Screen<'static>> {
        Some(Screen::OffscreenCanvas(self.canvas.clone()))
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[expect(clippy::unused_self, reason = "browsers need it")]
    pub const fn screen(&self) -> Option<Screen<'static>> {
        None
    }

    async fn stage(&self, backend: Backends) -> Stage {
        Stage::with(RendererOptions {
            screen: self.screen(),
            width: 4.0,
            height: 4.0,
            ..options(backend)
        })
        .await
    }

    /// Loses the device in the way that is closest to what really happens. Returns what makes it usable again.
    #[cfg(target_arch = "wasm32")]
    pub async fn lose(&self, renderer: &WgpuRenderer) -> Option<web_sys::WebglLoseContext> {
        if renderer.info().backend == rpixi_core::interface::Backend::WebGl2 {
            let extension = crate::browser::lose_context_extension(&self.canvas);
            extension.lose_context();
            return Some(extension);
        }
        renderer.gpu().device().destroy();
        while renderer.lost().is_none() {
            crate::browser::sleep(1).await;
        }
        None
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[expect(clippy::unused_self, reason = "browsers need it")]
    pub fn lose(&self, renderer: &WgpuRenderer) {
        renderer.gpu().device().destroy();
        // wgpu only tells about it once the GPU has nothing left to do.
        let wait = rpixi_render::wgpu::PollType::wait_indefinitely();
        _ = renderer.gpu().device().poll(wait);
        assert!(renderer.lost().is_some());
    }
}

/// Lets the browser give a context back.
#[cfg(target_arch = "wasm32")]
pub async fn restore(extension: Option<web_sys::WebglLoseContext>) {
    if let Some(extension) = extension {
        crate::browser::sleep(20).await;
        extension.restore_context();
        crate::browser::sleep(20).await;
    }
}

fn picture(stage: &mut Stage) {
    let image = texture(&mut stage.builder.textures, 2, &[RED, GREEN, BLUE, WHITE]);
    let node = stage.builder.node();
    stage.write(|writer| draw(writer, node, &[sprite(0, [0.0, 0.0, 2.0, 2.0], image)]));
}

async fn a_new_device_draws_the_same(backend: Backends) {
    let device = Device::new();
    let mut stage = device.stage(backend).await;
    picture(&mut stage);
    assert_eq!(rows(&stage.capture(2, 2).await), ["RG", "BW"]);
    let mut frame = stage.builder.frame();
    let waiting = stage.renderer.capture(&mut frame, &image(2, 2));

    #[cfg(not(target_arch = "wasm32"))]
    device.lose(&stage.renderer);
    #[cfg(target_arch = "wasm32")]
    let extension = device.lose(&stage.renderer).await;
    let reason = stage.renderer.lost().unwrap();
    let lost = || RenderError::Lost(reason.clone());
    assert_eq!(waiting.await.err(), Some(lost()));
    let descriptor = TextureDescriptor::new(1, 1);
    let id = stage.builder.textures.create_target(descriptor).unwrap();
    assert_eq!(stage.render_to(id, None, None), Err(lost()));
    let mut frame = stage.builder.frame();
    assert_eq!(stage.renderer.upload(&mut frame), Err(lost()));
    let image = stage.renderer.capture(&mut frame, &image(1, 1)).await;
    assert_eq!(image, Err(lost()));
    assert!(
        stage
            .renderer
            .texture(&stage.builder.textures, id)
            .is_none()
    );

    #[cfg(target_arch = "wasm32")]
    restore(extension).await;
    stage.renderer.reopen(device.screen()).await.unwrap();
    assert_eq!(stage.renderer.lost(), None);
    assert_eq!(rows(&stage.capture(2, 2).await), ["RG", "BW"]);
    assert_eq!(stage.renderer.stats().texture_uploads, 1);
    // Another renderer does it as well.
    stage.renderer = open(backend).await;
    assert_eq!(rows(&stage.capture(2, 2).await), ["RG", "BW"]);
}

/// While there is no device, one context changes and another one goes.
async fn a_new_device_draws_large_graphics(backend: Backends) {
    let device = Device::new();
    let mut play = Play::with(
        WgpuRenderer::new(RendererOptions {
            screen: device.screen(),
            width: 4.0,
            height: 4.0,
            ..options(backend)
        })
        .await
        .unwrap(),
    );
    let contexts = [0xff0000, 0x00ff00, 0x0000ff].map(|color| {
        let context = GraphicsContext::new();
        context.rect(0.0, 0.0, 10.0, 10.0).fill(color);
        context.set_batch_mode(BatchMode::NoBatch);
        context
    });
    let [changes, goes, stays] = contexts;
    let gone = play.add(Graphics::from_context(goes));
    let nodes = [
        play.add(Graphics::from_context(changes.clone())),
        play.add(SmoothGraphics::from_context(stays)),
    ];
    play.scene.set_position(nodes[1], [20.0, 0.0]).unwrap();
    let image = play.capture().await;
    assert_eq!([5, 25].map(|x| pixel(&image, x, 5)), [RED, BLUE]);
    let live = play.renderer.stats().live_buffers;

    for (color, shown) in [(0x00ff00, GREEN), (0xffffff, WHITE)] {
        #[cfg(not(target_arch = "wasm32"))]
        device.lose(&play.renderer);
        #[cfg(target_arch = "wasm32")]
        let extension = device.lose(&play.renderer).await;
        if play.scene.contains(gone) {
            play.scene.destroy(gone).unwrap();
        }
        changes.clear().rect(0.0, 0.0, 10.0, 10.0).fill(color);
        play.update();
        let mut frame = play.scene.render_frame().unwrap();
        assert!(play.renderer.upload(&mut frame).is_err());
        #[cfg(target_arch = "wasm32")]
        restore(extension).await;
        play.renderer.reopen(device.screen()).await.unwrap();
        let image = play.capture().await;
        assert_eq!([5, 25].map(|x| pixel(&image, x, 5)), [shown, BLUE]);
        assert_eq!(play.renderer.stats().live_buffers, live - 2);
    }
}

#[derive(Default)]
struct Count(AtomicU32);

impl Wake for Count {
    fn wake(self: Arc<Self>) {
        self.0.fetch_add(1, Ordering::Relaxed);
    }
}

/// Changes color with every call.
fn many_draw_calls(stage: &mut Stage, group: RenderGroupId, node: NodeState, is_red: bool) {
    let color = if is_red {
        [1.0, 0.0, 0.0, 1.0]
    } else {
        [0.0, 1.0, 0.0, 1.0]
    };
    let elements: Vec<_> = (0..12_u8)
        .map(|index| ElementDesc {
            blend: [BlendMode::Add, BlendMode::Normal][usize::from(index % 2)],
            ..colored(
                index.into(),
                [f32::from(index % 4), f32::from(index / 4), 1.0, 1.0],
                color,
            )
        })
        .collect();
    stage.write_group(group, |writer| draw(writer, node, &elements));
}

/// What was recorded, cached or compiled for the old device is made again, however often that happens. Everything fails
/// in the meantime, but nothing waits.
async fn a_device_can_be_opened_in_the_background(backend: Backends) {
    let device = Device::new();
    let mut stage = device.stage(backend).await;
    let image_id = texture(&mut stage.builder.textures, 2, &[RED, GREEN, BLUE, WHITE]);
    let groups = [None, Some(CacheOptions::default())].map(|cache| {
        let bounds = Bounds::new(0.0, 0.0, 4.0, 3.0);
        let transform = Matrix::new(
            1.0,
            0.0,
            0.0,
            1.0,
            0.0,
            if cache.is_some() { 3.0 } else { 0.0 },
        );
        stage.builder.groups.insert(RenderGroup {
            bounds,
            transform,
            cache,
            ..RenderGroup::default()
        })
    });
    let nodes = [(); 3].map(|()| stage.builder.node());
    stage.write(|writer| {
        for group in groups {
            writer.group(group);
        }
        draw(
            writer,
            nodes[2],
            &[sprite(0, [1.0, 1.0, 2.0, 2.0], image_id)],
        )
    });
    let mut live = None;
    for round in 0..20 {
        let is_red = round % 2 == 0;
        for (group, node) in groups.into_iter().zip(nodes) {
            many_draw_calls(&mut stage, group, node, is_red);
        }
        let color = if is_red { "R" } else { "G" };
        let row = color.repeat(4);
        let expected = [
            row.clone(),
            format!("{color}RG{color}"),
            format!("{color}BW{color}"),
            row.clone(),
            row.clone(),
            row,
        ];
        // Draw calls are recorded once they are the same as before.
        for _ in 0..3 {
            assert_eq!(rows(&stage.capture(4, 6).await), expected, "{round}");
        }
        let stats = stage.renderer.stats();
        let now = (stats.live_textures, stats.live_buffers);
        assert_eq!(*live.get_or_insert(now), now, "{round}");
        assert_eq!(stage.renderer.gpu().take_errors(), [""; 0]);

        let count = Arc::new(Count::default());
        let waker = Waker::from(Arc::clone(&count));
        stage.renderer.gpu().watch(&waker);
        stage.renderer.gpu().watch(&waker);
        assert_eq!(count.0.load(Ordering::Relaxed), 0);
        #[cfg(not(target_arch = "wasm32"))]
        device.lose(&stage.renderer);
        #[cfg(target_arch = "wasm32")]
        let extension = device.lose(&stage.renderer).await;
        #[cfg(target_arch = "wasm32")]
        crate::browser::sleep(5).await;
        assert_eq!(count.0.load(Ordering::Relaxed), 1);
        stage.renderer.gpu().watch(&waker);
        assert_eq!(count.0.load(Ordering::Relaxed), 2);

        let reopening = stage.renderer.start_reopening();
        let mut opening = pin!(reopening.open(device.screen()));
        let lost = stage
            .renderer
            .capture(&mut stage.builder.frame(), &image(1, 1));
        assert!(matches!(lost.await, Err(RenderError::Lost(_))));
        #[cfg(target_arch = "wasm32")]
        if let Some(extension) = extension {
            // Nothing is tried before the browser has given it back.
            let mut context = std::task::Context::from_waker(&waker);
            for _ in 0..3 {
                assert!(opening.as_mut().poll(&mut context).is_pending());
                crate::browser::sleep(2).await;
            }
            restore(Some(extension)).await;
        }
        let device = opening.as_mut().await.unwrap();
        assert!(stage.renderer.lost().is_some());
        stage.renderer.finish_reopening(device).unwrap();
        assert_eq!(stage.renderer.lost(), None);
    }
}

/// A renderer that is started over although nothing is wrong, and one that is dropped in between.
async fn reopening_can_be_given_up(backend: Backends) {
    let device = Device::new();
    let mut stage = device.stage(backend).await;
    picture(&mut stage);
    for _ in 0..3 {
        let reopening = stage.renderer.start_reopening();
        drop(reopening.open(device.screen()).await.unwrap());
        let error = stage
            .renderer
            .capture(&mut stage.builder.frame(), &image(1, 1));
        assert_eq!(error.await, Err(RenderError::Destroyed));
    }
    let reopening = stage.renderer.start_reopening();
    drop(stage);
    drop(reopening.open(device.screen()).await.unwrap());
    let mut stage = device.stage(backend).await;
    picture(&mut stage);
    assert_eq!(rows(&stage.capture(2, 2).await), ["RG", "BW"]);
}

/// Takes the device away in the middle of something.
struct Theft {
    #[cfg(target_arch = "wasm32")]
    extension: Option<web_sys::WebglLoseContext>,
}

impl Theft {
    #[cfg(target_arch = "wasm32")]
    fn new(device: &Device, renderer: &WgpuRenderer) -> Self {
        let is_webgl = renderer.info().backend == rpixi_core::interface::Backend::WebGl2;
        Self {
            extension: is_webgl.then(|| crate::browser::lose_context_extension(&device.canvas)),
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    const fn new(_: &Device, _: &WgpuRenderer) -> Self {
        Self {}
    }

    #[cfg_attr(
        not(target_arch = "wasm32"),
        expect(clippy::unused_self, reason = "browsers need it")
    )]
    fn plan(&self) -> Box<dyn Fn(&Gpu)> {
        #[cfg(target_arch = "wasm32")]
        if let Some(extension) = self.extension.clone() {
            return Box::new(move |_| extension.lose_context());
        }
        Box::new(|gpu| gpu.device().destroy())
    }

    #[cfg_attr(
        not(target_arch = "wasm32"),
        expect(clippy::unused_async, reason = "browsers need it")
    )]
    async fn undo(self) {
        #[cfg(target_arch = "wasm32")]
        restore(self.extension).await;
    }
}

const THIEF: PipeId = PipeId("thief");

#[derive(Clone, Copy, Debug, PartialEq)]
enum Moment {
    Prepare,
    Flush,
    Draw,
}

/// Takes the device away while the renderer works with it.
struct Thief {
    moment: Moment,
    steal: Box<dyn Fn(&Gpu)>,
    /// How often it was told that its resources are gone.
    resets: Rc<Cell<u32>>,
}

impl Thief {
    fn come(&self, moment: Moment, ctx: &PipeContext<'_>) -> Result<(), RenderError> {
        if moment == self.moment {
            (self.steal)(ctx.gpu);
        }
        Ok(())
    }
}

impl CustomPipe for Thief {
    fn prepare(
        &mut self,
        ctx: &mut PipeContext<'_>,
        _: &CustomItem<'_>,
        _: &TargetInfo,
    ) -> Result<(), RenderError> {
        self.come(Moment::Prepare, ctx)
    }

    fn flush(&mut self, ctx: &mut PipeContext<'_>) -> Result<(), RenderError> {
        self.come(Moment::Flush, ctx)
    }

    fn draw(
        &mut self,
        ctx: &mut PipeContext<'_>,
        _: &mut DrawPass<'_>,
        _: &CustomItem<'_>,
        _: &TargetInfo,
    ) -> Result<(), RenderError> {
        self.come(Moment::Draw, ctx)
    }

    fn reset(&mut self) {
        self.resets.set(self.resets.get() + 1);
    }
}

/// Textures, buffers and pipelines are created on a device that is gone already, also for the first time.
async fn a_device_can_be_lost_while_drawing(backend: Backends) {
    for moment in [Moment::Prepare, Moment::Flush, Moment::Draw] {
        for (is_first, on_screen) in [(true, false), (false, false), (true, true), (false, true)] {
            let device = Device::new();
            if on_screen && device.screen().is_none() {
                continue;
            }
            let mut stage = device.stage(backend).await;
            if !is_first {
                picture(&mut stage);
                stage.capture(2, 2).await;
            }
            let theft = Theft::new(&device, &stage.renderer);
            let resets = Rc::new(Cell::new(0));
            let thief = Thief {
                moment,
                steal: theft.plan(),
                resets: resets.clone(),
            };
            stage.renderer.extensions().add_pipe(THIEF, thief);
            let nodes = [(); 3].map(|()| stage.builder.node());
            let new = texture(&mut stage.builder.textures, 1, &[GREEN]);
            stage.write(|writer| {
                draw(
                    writer,
                    nodes[0],
                    &[colored(0, [0.0, 0.0, 1.0, 1.0], [1.0; 4])],
                )?;
                writer.begin_node(nodes[1]);
                let nothing = Payload::new(());
                writer.custom(ElementKey(0), THIEF, BlendMode::Normal, nothing)?;
                let element = ElementDesc {
                    blend: BlendMode::Screen,
                    ..sprite(0, [0.0, 0.0, 1.0, 1.0], new)
                };
                draw(writer, nodes[2], &[element])
            });
            let mut frame = stage.builder.frame();
            let what = format!("{moment:?}, {is_first}, {on_screen}");
            if on_screen {
                // Browsers may not know it yet.
                _ = stage.renderer.render(&mut frame, &RenderOptions::default());
                #[cfg(target_arch = "wasm32")]
                crate::browser::sleep(20).await;
            } else {
                let image = stage.renderer.capture(&mut frame, &image(2, 2)).await;
                let is_lost = matches!(image, Err(RenderError::Lost(_)));
                assert!(is_lost, "{what}: {image:?}");
            }
            assert!(stage.renderer.lost().is_some(), "{what}");

            theft.undo().await;
            assert_eq!(resets.get(), 0, "{what}");
            stage.renderer.reopen(device.screen()).await.unwrap();
            assert!(resets.get() > 0, "{what}");
            picture(&mut stage);
            assert_eq!(rows(&stage.capture(2, 2).await), ["RG", "BW"], "{what}");
            assert_eq!(stage.renderer.gpu().take_errors(), [""; 0], "{what}");
        }
    }
}

/// Takes the device away once it is armed, and then shows its input.
struct ThiefFilter {
    is_armed: Rc<Cell<bool>>,
    steal: Box<dyn Fn(&Gpu)>,
    shader: Shader,
}

impl FilterPipe for ThiefFilter {
    fn apply(
        &mut self,
        ctx: &mut PipeContext<'_>,
        encoder: &mut wgpu::CommandEncoder,
        pass: &FilterPass<'_>,
    ) -> Result<(), RenderError> {
        if self.is_armed.take() {
            (self.steal)(ctx.gpu);
        }
        ctx.draw_filter(encoder, pass, &self.shader, pass.filter.blend, &[])
    }

    fn reset(&mut self) {}
}

/// Textures of filters, backdrops and caches are half done then, and shaders and bind groups are new or not.
async fn effects_survive_a_loss_between_their_passes(backend: Backends) {
    const SIDE: u32 = 16;
    for place in 0..3 {
        for is_first in [true, false] {
            let what = format!("{place}, {is_first}");
            let device = Device::new();
            let mut world = World::with(RendererOptions {
                screen: device.screen(),
                width: 4.0,
                height: 4.0,
                ..options(backend)
            })
            .await;
            let theft = Theft::new(&device, &world.renderer);
            let is_armed = Rc::new(Cell::new(is_first));
            // It did not ask for the backdrop, so that is a transparent texture which the renderer keeps.
            let copy = "@group(0) @binding(3) var uBackTexture: texture_2d<f32>;
            @fragment fn mainFragment(@location(0) uv: vec2f) -> @location(0) vec4f {
                let backdrop = textureSample(uBackTexture, uSampler, uv);
                return textureSample(uTexture, uSampler, uv) + backdrop;
            }";
            let thief = ThiefFilter {
                is_armed: is_armed.clone(),
                steal: theft.plan(),
                shader: Shader::new(fragment_source("thief", copy)),
            };
            world.renderer.extensions().add_filter(THIEF, thief);
            let filter = || {
                Filter::new(FilterProgram::Pipe {
                    pipe: THIEF,
                    parameters: Payload::new(()),
                })
            };
            let nodes = world.with_effects([0, 1, 2].map(|index| (index == place).then(filter)));
            if !is_first {
                for _ in 0..2 {
                    world.capture(SIDE, SIDE).await;
                }
                is_armed.set(true);
                world.scene.update_cache(nodes[0]).unwrap();
            }
            let (renderer, mut frame) = world.parts();
            let lost = renderer.capture(&mut frame, &image(SIDE, SIDE)).await;
            assert!(
                matches!(lost, Err(RenderError::Lost(_))),
                "{what}: {lost:?}"
            );
            assert!(!is_armed.get(), "{what}");

            theft.undo().await;
            world.renderer.reopen(device.screen()).await.unwrap();
            let shown = [
                world.capture(SIDE, SIDE).await,
                world.capture(SIDE, SIDE).await,
            ];
            assert_eq!(world.renderer.gpu().take_errors(), [""; 0], "{what}");
            world.renderer = open(backend).await;
            let expected = world.capture(SIDE, SIDE).await;
            assert!(expected.pixels.iter().any(|value| *value > 0));
            // That one knows nothing of the filter of this test, which changes nothing.
            for shown in shown {
                let pairs = shown.pixels.iter().zip(&expected.pixels);
                let most = pairs.map(|(a, b)| a.abs_diff(*b)).max().unwrap();
                assert!(most <= 1, "{what}: differs by up to {most}");
            }
        }
    }
}

async fn destroyed_renderers_only_return_errors(backend: Backends) {
    let mut stage = Stage::new(backend).await;
    picture(&mut stage);
    let mut frame = stage.builder.frame();
    let waiting = stage.renderer.capture(&mut frame, &image(2, 2));
    stage.renderer.destroy();
    stage.renderer.destroy();
    assert_eq!(waiting.await, Err(RenderError::Destroyed));
    assert_eq!(stage.renderer.lost(), None);
    let descriptor = TextureDescriptor::new(1, 1);
    let id = stage.builder.textures.create_target(descriptor).unwrap();
    assert_eq!(stage.render_to(id, None, None), Err(RenderError::Destroyed));
    stage.renderer.resize(10.0, 10.0, 1.0);
    stage.renderer.present();

    stage.renderer = open(backend).await;
    let mut frame = stage.builder.frame();
    let waiting = stage.renderer.capture(&mut frame, &image(2, 2));
    stage.renderer = open(backend).await;
    assert_eq!(waiting.await, Err(RenderError::Destroyed));
}

/// Nobody knows how long a busy browser takes to tell of a loss, after it has ended what waited for the device.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen_test::wasm_bindgen_test]
async fn a_capture_ends_with_the_loss_that_is_told_late() {
    let delay = |body: &str| js_sys::Function::new_no_args(body).call0(&js_sys::global());
    delay(
        "const lost = Object.getOwnPropertyDescriptor(GPUDevice.prototype, 'lost');
        const late = (info) => new Promise((resolve) => setTimeout(resolve, 80, info));
        const get = function () { return lost.get.call(this).then(late); };
        Object.defineProperty(GPUDevice.prototype, 'lost', { configurable: true, get });
        globalThis.undelay = () => Object.defineProperty(GPUDevice.prototype, 'lost', lost);",
    )
    .unwrap();
    let mut stage = Stage::new(Backends::BROWSER_WEBGPU).await;
    delay("undelay()").unwrap();
    picture(&mut stage);
    let waiting = stage
        .renderer
        .capture(&mut stage.builder.frame(), &image(2, 2));
    stage.renderer.gpu().device().destroy();
    let error = waiting.await;
    assert!(matches!(error, Err(RenderError::Lost(_))), "{error:?}");
}

/// The buffer that collects many small changes is only used again when there are as many.
async fn many_small_changes_arrive_on_a_new_device(backend: Backends) {
    const SIDE: usize = 128;
    let mut stage = Stage::new(backend).await;
    let nodes: Vec<_> = (0..SIDE * SIDE).map(|_| stage.builder.node()).collect();
    let place = |index: usize| {
        let (x, y) = ((index % SIDE) as f32, (index / SIDE) as f32);
        Matrix::new(1.0, 0.0, 0.0, 1.0, x, y)
    };
    stage.write(|writer| {
        for (index, node) in nodes.iter().enumerate() {
            let node = NodeState {
                transform: place(index),
                ..*node
            };
            draw(writer, node, &[quad(0, [0.0, 0.0, 1.0, 1.0])])?;
        }
        Ok(())
    });
    for (tint, letter) in [([255, 0, 0], 'R'), ([0, 255, 0], 'G')] {
        // Uploads everything.
        stage.capture(SIDE as u32, SIDE as u32).await;
        let set = &mut stage.root().instructions;
        set.begin_frame();
        let changed = (5..SIDE * SIDE).step_by(211);
        for index in changed.clone() {
            let slot = set.element(index as u32).unwrap().slot;
            set.set_node(slot, place(index), tint, 1.0, false);
        }
        let shown = rows(&stage.capture(SIDE as u32, SIDE as u32).await).concat();
        let places = shown.match_indices(letter).map(|(index, _)| index);
        assert!(places.eq(changed), "{letter}");
        assert_eq!(stage.renderer.stats().buffer_uploads, 1);
        assert_eq!(stage.renderer.gpu().take_errors(), [""; 0]);
        stage.renderer.reopen(None).await.unwrap();
        // With WebGL2, there is a canvas that nobody asked for.
        assert_eq!(stage.renderer.screen_format(), None);
    }
}

/// What other code binds while there is no device cannot belong to the new one.
async fn textures_bound_without_a_device_are_gone(backend: Backends) {
    let mut stage = Stage::new(backend).await;
    let other = open(backend).await;
    let library = &mut stage.builder.textures;
    let id = library.create_target(TextureDescriptor::new(1, 1)).unwrap();
    let node = stage.builder.node();
    stage.write(|writer| draw(writer, node, &[sprite(0, [0.0, 0.0, 1.0, 1.0], id)]));
    let reopening = stage.renderer.start_reopening();
    let texture = other
        .gpu()
        .device()
        .create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d::default(),
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            texture_binding_view_dimension: None,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
    stage
        .renderer
        .bind_texture(&stage.builder.textures, id, texture);
    let device = reopening.open(None).await.unwrap();
    stage.renderer.finish_reopening(device).unwrap();
    assert_eq!(rows(&stage.capture(1, 1).await), ["."]);
    assert_eq!(stage.renderer.gpu().take_errors(), [""; 0]);
}

/// Whoever draws with the device of a renderer hears that it is gone. The renderer itself does not call that a loss.
async fn a_device_goes_away_with_its_renderer(backend: Backends) {
    let mut stage = Stage::new(backend).await;
    picture(&mut stage);
    stage.capture(2, 2).await;
    let device = stage.renderer.gpu().device().clone();
    let reasons = Arc::new(Mutex::new(Vec::new()));
    let told = Arc::clone(&reasons);
    device.set_device_lost_callback(move |reason, _| told.lock().unwrap().push(reason));
    stage.renderer.destroy();
    for _ in 0..100 {
        #[cfg(not(target_arch = "wasm32"))]
        device
            .poll(rpixi_render::wgpu::PollType::wait_indefinitely())
            .unwrap();
        #[cfg(target_arch = "wasm32")]
        {
            _ = device.poll(rpixi_render::wgpu::PollType::Poll);
            crate::browser::sleep(10).await;
        }
        if !reasons.lock().unwrap().is_empty() {
            break;
        }
    }
    assert_eq!(*reasons.lock().unwrap(), [DeviceLostReason::Destroyed]);
    assert_eq!(stage.renderer.lost(), None);
}

on_all_backends!(
    a_new_device_draws_large_graphics,
    a_new_device_draws_the_same,
    a_device_goes_away_with_its_renderer,
    a_device_can_be_opened_in_the_background,
    reopening_can_be_given_up,
    a_device_can_be_lost_while_drawing,
    effects_survive_a_loss_between_their_passes,
    many_small_changes_arrive_on_a_new_device,
    textures_bound_without_a_device_are_gone,
    destroyed_renderers_only_return_errors,
);

//! Lost devices, and what comes after them.

use rpixi_core::graphics::{BatchMode, Graphics, GraphicsContext, SmoothGraphics};
use rpixi_core::interface::{RenderError, Renderer, TextureDescriptor};
use rpixi_render::gpu::Screen;
use rpixi_render::wgpu::Backends;
use rpixi_render::{RendererOptions, WgpuRenderer};

use crate::graphics::Play;
use crate::harness::*;

/// What the renderer needs to be opened, and a way to take the device from it.
struct Device {
    #[cfg(target_arch = "wasm32")]
    canvas: web_sys::OffscreenCanvas,
}

impl Device {
    #[cfg(target_arch = "wasm32")]
    fn new() -> Self {
        let canvas = web_sys::OffscreenCanvas::new(4, 4).unwrap();
        Self { canvas }
    }

    #[cfg(not(target_arch = "wasm32"))]
    const fn new() -> Self {
        Self {}
    }

    #[cfg(target_arch = "wasm32")]
    #[expect(clippy::unnecessary_wraps, reason = "there is none on desktop")]
    fn screen(&self) -> Option<Screen<'static>> {
        Some(Screen::OffscreenCanvas(self.canvas.clone()))
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[expect(clippy::unused_self, reason = "browsers need it")]
    const fn screen(&self) -> Option<Screen<'static>> {
        None
    }

    /// Loses the device in the way that is closest to what really happens. Returns what makes it usable again.
    #[cfg(target_arch = "wasm32")]
    async fn lose(&self, renderer: &WgpuRenderer) -> Option<web_sys::WebglLoseContext> {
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
    fn lose(&self, renderer: &WgpuRenderer) {
        renderer.gpu().device().destroy();
        // wgpu only tells about it once the GPU has nothing left to do.
        let wait = rpixi_render::wgpu::PollType::wait_indefinitely();
        _ = renderer.gpu().device().poll(wait);
        assert!(renderer.lost().is_some());
    }
}

fn picture(stage: &mut Stage) {
    let image = texture(&mut stage.builder.textures, 2, &[RED, GREEN, BLUE, WHITE]);
    let node = stage.builder.node();
    stage.write(|writer| draw(writer, node, &[sprite(0, [0.0, 0.0, 2.0, 2.0], image)]));
}

async fn a_new_device_draws_the_same(backend: Backends) {
    let device = Device::new();
    let mut stage = Stage::with(RendererOptions {
        screen: device.screen(),
        width: 4.0,
        height: 4.0,
        ..options(backend)
    })
    .await;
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
    if let Some(extension) = extension {
        crate::browser::sleep(20).await;
        extension.restore_context();
        crate::browser::sleep(20).await;
    }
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
        if let Some(extension) = extension {
            crate::browser::sleep(20).await;
            extension.restore_context();
            crate::browser::sleep(20).await;
        }
        play.renderer.reopen(device.screen()).await.unwrap();
        let image = play.capture().await;
        assert_eq!([5, 25].map(|x| pixel(&image, x, 5)), [shown, BLUE]);
        assert_eq!(play.renderer.stats().live_buffers, live - 2);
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

on_all_backends!(
    a_new_device_draws_large_graphics,
    a_new_device_draws_the_same,
    destroyed_renderers_only_return_errors,
);

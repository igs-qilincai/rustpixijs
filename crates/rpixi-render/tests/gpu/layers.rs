//! The screen on the desktop, without a window: a layer of Core Animation that is on no display.

use std::cell::{Cell, RefCell};
use std::thread::sleep;
use std::time::{Duration, Instant};

use objc2::rc::{Retained, Weak, autoreleasepool};
use objc2_quartz_core::{CAMetalLayer, CATransaction};
use rpixi_core::interface::{RenderError, Renderer};
use rpixi_render::RendererOptions;
use rpixi_render::gpu::Screen;
use rpixi_render::wgpu::{
    Backends, CreateSurfaceError, Instance, PollType, Surface, SurfaceTargetUnsafe,
};

use crate::harness::*;

/// Only ends a test that would never end.
const TIMEOUT: Duration = Duration::from_secs(20);

/// Creates surfaces, and remembers their layers as long as something else needs them.
#[derive(Default)]
struct Layers(RefCell<Vec<Weak<CAMetalLayer>>>);

impl Layers {
    /// Those that are still in use.
    fn alive(&self) -> Vec<Retained<CAMetalLayer>> {
        // New and changed layers belong to a transaction, which ends by itself only where there is an event loop.
        CATransaction::flush();
        self.0.borrow().iter().filter_map(Weak::load).collect()
    }

    /// Fails if something keeps a layer for good.
    ///
    /// Metal lets go of a layer on a thread of its own, some time after the last image was presented. The renderer does
    /// nothing while this waits, so what goes away in the meantime was not kept by it.
    fn wait_until_gone(&self) {
        let start = Instant::now();
        while !self.alive().is_empty() {
            assert!(start.elapsed() < TIMEOUT, "the old surface is still there");
            sleep(Duration::from_millis(1));
        }
    }

    fn create(&self, instance: &Instance) -> Result<Surface<'static>, CreateSurfaceError> {
        let layer = CAMetalLayer::new();
        self.0.borrow_mut().push(Weak::from_retained(&layer));
        let target = Retained::as_ptr(&layer).cast_mut().cast();
        // SAFETY: It is a layer, and the surface keeps it.
        unsafe { instance.create_surface_unsafe(SurfaceTargetUnsafe::CoreAnimationLayer(target)) }
    }
}

fn open(screen: Screen<'_>) -> Stage {
    block_on(Stage::with(RendererOptions {
        screen: Some(screen),
        width: 6.0,
        height: 4.0,
        ..options(Backends::METAL)
    }))
}

/// Draws into the screen.
fn show(stage: &mut Stage) -> Result<(), RenderError> {
    let mut frame = stage.builder.frame();
    let drawn = stage.renderer.render(&mut frame, &Default::default());
    stage.renderer.present();
    drawn.map(|_| ())
}

/// Metal would not mind a second surface, but other systems refuse one while the first exists.
#[test]
fn the_old_surface_goes_before_the_new_one_comes() {
    let layers = Layers::default();
    let surfaces = Cell::new(0);
    let create = |instance: &Instance| {
        layers.wait_until_gone();
        surfaces.set(surfaces.get() + 1);
        layers.create(instance)
    };
    let mut stage = autoreleasepool(|_| open(Screen::Surface(&create)));
    for (is_lost, in_background) in [(true, false), (false, false), (true, true), (false, true)] {
        autoreleasepool(|_| {
            assert_eq!(show(&mut stage), Ok(()));
            let [layer] = &*layers.alive() else {
                panic!("there is not one layer");
            };
            let size = layer.drawableSize();
            assert_eq!((size.width, size.height), (6.0, 4.0));
            if is_lost {
                let device = stage.renderer.gpu().device();
                device.destroy();
                _ = device.poll(PollType::wait_indefinitely());
                assert!(stage.renderer.lost().is_some());
            }
        });
        autoreleasepool(|_| {
            let screen = Some(Screen::Surface(&create));
            if in_background {
                let reopening = stage.renderer.start_reopening();
                let device = block_on(reopening.open(screen)).unwrap();
                stage.renderer.finish_reopening(device).unwrap();
            } else {
                block_on(stage.renderer.reopen(screen)).unwrap();
            }
        });
    }
    assert_eq!(surfaces.get(), 5);
    autoreleasepool(|_| assert_eq!(show(&mut stage), Ok(())));
}

/// wgpu drops the errors of a lost device, and only says that there is no image.
#[test]
fn a_screen_without_an_image_tells_of_the_loss() {
    for is_resized in [false, true] {
        let layers = Layers::default();
        let create = |instance: &Instance| layers.create(instance);
        let mut stage = open(Screen::Surface(&create));
        assert_eq!(show(&mut stage), Ok(()));
        // Nobody waits for it, so the callback of the device has not come yet.
        stage.renderer.gpu().device().destroy();
        if is_resized {
            stage.renderer.resize(5.0, 4.0, 1.0);
        }
        let error = show(&mut stage);
        assert!(matches!(error, Err(RenderError::Lost(_))), "{error:?}");
    }
}

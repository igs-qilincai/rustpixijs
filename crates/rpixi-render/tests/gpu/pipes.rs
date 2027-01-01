//! When the renderer calls the methods of a [`CustomPipe`].

use std::cell::RefCell;
use std::rc::Rc;

use rpixi_core::interface::{
    BlendMode, ElementKey, Payload, PipeId, RenderError, Renderer, TextureDescriptor,
};
use rpixi_render::RendererOptions;
use rpixi_render::registry::{
    CustomItem, CustomPipe, DrawPass, GpuResources, Handle, ManualClock, PipeContext, TargetInfo,
};
use rpixi_render::wgpu::{self, Backends};

use crate::harness::*;

const DIARY: PipeId = PipeId("diary");

/// Writes down what is called. Its payload is whether it fails.
struct Diary {
    entries: Rc<RefCell<Vec<String>>>,
    buffer: Option<Handle<wgpu::Buffer>>,
}

impl Diary {
    fn note(&self, entry: impl Into<String>) {
        self.entries.borrow_mut().push(entry.into());
    }
}

impl CustomPipe for Diary {
    fn begin(&mut self, _: &mut PipeContext<'_>) -> Result<(), RenderError> {
        self.note("begin");
        Ok(())
    }

    fn prepare(
        &mut self,
        ctx: &mut PipeContext<'_>,
        item: &CustomItem<'_>,
        _: &TargetInfo,
    ) -> Result<(), RenderError> {
        self.note("prepare");
        if *item.custom.payload.get::<bool>().unwrap() {
            return Err(RenderError::Gpu("no ink".to_owned()));
        }
        self.buffer.get_or_insert_with(|| {
            let descriptor = wgpu::BufferDescriptor {
                label: None,
                size: 16,
                usage: wgpu::BufferUsages::VERTEX,
                mapped_at_creation: false,
            };
            ctx.resources.create_buffer(ctx.gpu, &descriptor)
        });
        Ok(())
    }

    fn flush(&mut self, _: &mut PipeContext<'_>) -> Result<(), RenderError> {
        self.note("flush");
        Ok(())
    }

    fn draw(
        &mut self,
        ctx: &mut PipeContext<'_>,
        pass: &mut DrawPass<'_>,
        _: &CustomItem<'_>,
        _: &TargetInfo,
    ) -> Result<(), RenderError> {
        self.note("draw");
        let buffer = ctx.resources.buffers.touch(self.buffer.unwrap()).unwrap();
        pass.set_vertex_buffer(0, buffer.slice(..));
        Ok(())
    }

    /// Frees what this call has used.
    fn end(&mut self, resources: &mut GpuResources) {
        self.note("end");
        if let Some(buffer) = self.buffer.take() {
            assert!(resources.buffers.get(buffer).is_some());
            resources.release_buffer(buffer);
        }
    }

    fn release_idle(&mut self, _: &mut GpuResources, max_idle_ms: Option<f64>) {
        self.note(format!("release_idle {max_idle_ms:?}"));
    }

    fn reset(&mut self) {
        self.note("reset");
        self.buffer = None;
    }
}

const WHOLE_CALL: [&str; 5] = ["begin", "prepare", "flush", "draw", "end"];

async fn pipes_are_told_when_calls_end(backend: Backends) {
    for max_idle_ms in [Some(60_000.0), None] {
        let clock = ManualClock::default();
        let options = RendererOptions {
            clock: Rc::new(clock.clone()),
            max_idle_ms,
            ..options(backend)
        };
        let mut stage = Stage::with(options).await;
        let entries = Rc::new(RefCell::new(Vec::new()));
        let pipe = Diary {
            entries: Rc::clone(&entries),
            buffer: None,
        };
        stage.renderer.extensions().add_pipe(DIARY, pipe);
        let told = || entries.take();
        let show = |stage: &mut Stage, fails: bool| {
            let node = stage.builder.node();
            stage.write(|writer| {
                writer.begin_node(node);
                let payload = Payload::new(fails);
                writer.custom(ElementKey(0), DIARY, BlendMode::Normal, payload)
            });
        };

        stage.capture(1, 1).await;
        assert_eq!(told(), ["end"]);
        let buffers = stage.renderer.stats().live_buffers;
        show(&mut stage, false);
        stage.capture(1, 1).await;
        assert_eq!(told(), WHOLE_CALL);
        assert_eq!(stage.renderer.stats().live_buffers, buffers);

        // Without an instruction, and at least 30 seconds after the last time.
        stage.write(|_| Ok(()));
        clock.advance(29_000.0);
        stage.capture(1, 1).await;
        assert_eq!(told(), ["end"]);
        clock.advance(1_000.0);
        stage.capture(1, 1).await;
        assert_eq!(
            told(),
            ["end".to_owned(), format!("release_idle {max_idle_ms:?}")]
        );

        // The call ends like others if something in it failed.
        show(&mut stage, true);
        let mut frame = stage.builder.frame();
        assert!(
            stage
                .renderer
                .capture(&mut frame, &image(1, 1))
                .await
                .is_err()
        );
        assert_eq!(told(), ["begin", "prepare", "flush", "end"]);
        let target = TextureDescriptor::new(1, 1);
        let target = stage.builder.textures.create_target(target).unwrap();
        assert!(stage.render_to(target, None, None).is_err());
        assert_eq!(told(), ["begin", "prepare", "flush", "end"]);
        show(&mut stage, false);
        stage.renderer.upload(&mut stage.builder.frame()).unwrap();
        assert_eq!(told(), ["begin", "prepare", "flush", "end"]);

        // Calls that did not begin have no end.
        let result = stage
            .renderer
            .capture(&mut stage.builder.frame(), &image(0, 1));
        assert!(result.await.is_err());
        assert_eq!(told(), [""; 0]);
    }
}

/// Destroys the device behind the back of the renderer.
#[cfg(not(target_arch = "wasm32"))]
fn lose(stage: &mut Stage) {
    stage.renderer.gpu().device().destroy();
    // wgpu only tells about it once the GPU has nothing left to do.
    let wait = wgpu::PollType::wait_indefinitely();
    _ = stage.renderer.gpu().device().poll(wait);
    assert!(stage.renderer.lost().is_some());
}

/// Only tested with a renderer that gives up its device. `loss.rs` has lost ones in Chrome.
#[cfg(target_arch = "wasm32")]
fn lose(stage: &mut Stage) {
    stage.renderer.destroy();
}

async fn pipes_only_hear_of_a_reset_without_a_device(backend: Backends) {
    // In browsers, the system clock starts with the page, so the time for `release_idle` could come at any moment.
    let mut stage = Stage::with(RendererOptions {
        clock: Rc::new(ManualClock::default()),
        ..options(backend)
    })
    .await;
    let entries = Rc::new(RefCell::new(Vec::new()));
    let pipe = Diary {
        entries: Rc::clone(&entries),
        buffer: None,
    };
    stage.renderer.extensions().add_pipe(DIARY, pipe);
    let node = stage.builder.node();
    stage.write(|writer| {
        writer.begin_node(node);
        writer.custom(ElementKey(0), DIARY, BlendMode::Normal, Payload::new(false))
    });
    stage.capture(1, 1).await;
    let buffers = stage.renderer.stats().live_buffers;
    assert_eq!(entries.take(), WHOLE_CALL);

    for is_lost in [false, true] {
        if is_lost {
            lose(&mut stage);
        } else {
            stage.renderer.destroy();
        }
        // No call can begin.
        stage.renderer.collect_garbage();
        let target = TextureDescriptor::new(1, 1);
        let target = stage.builder.textures.create_target(target).unwrap();
        assert!(stage.render_to(target, None, None).is_err());
        let mut frame = stage.builder.frame();
        assert!(stage.renderer.upload(&mut frame).is_err());
        assert!(
            stage
                .renderer
                .capture(&mut frame, &image(1, 1))
                .await
                .is_err()
        );
        stage.renderer.reopen(None).await.unwrap();
        let told = entries.take();
        assert!(
            !told.is_empty() && told.iter().all(|entry| entry == "reset"),
            "{told:?}"
        );

        stage.capture(1, 1).await;
        assert_eq!(entries.take(), WHOLE_CALL);
        assert_eq!(stage.renderer.stats().live_buffers, buffers);
    }
    drop(stage);
    assert_eq!(entries.take(), ["reset"]);
}

on_all_backends!(
    pipes_are_told_when_calls_end,
    pipes_only_hear_of_a_reset_without_a_device,
);

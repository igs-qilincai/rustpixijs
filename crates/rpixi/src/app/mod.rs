//! Application, ticker and window or canvas integration.
//!
//! An [`App`] owns a scene, a renderer and everything else that a program needs, and lends it to callbacks as
//! [`Context`]. On its own it does nothing: something has to call [`App::frame`]. `run` does that in a window,
//! `WebApp` on a canvas, and tests do it by hand.

mod context;
#[cfg(not(target_arch = "wasm32"))]
mod desktop;
mod renderer;
mod tasks;
pub mod testing;
mod ticker;
#[cfg(target_arch = "wasm32")]
mod web;

use std::rc::Rc;
use std::sync::Arc;
use std::task::{Context as TaskContext, Poll, Waker};

use rpixi_core::color::Color;
use rpixi_core::interface::{FrameReport, NodeKind, RenderError};
use rpixi_core::scene::Scene;
use rpixi_render::gpu::GpuError;
use rpixi_render::registry::Clock;
use rpixi_render::texture::TexturePool;
use rpixi_render::{RendererOptions, WgpuRenderer};

pub use context::{Context, Services};
#[cfg(not(target_arch = "wasm32"))]
pub use desktop::{RunError, WindowOptions, run};
pub use renderer::AppRenderer;
pub use tasks::TaskId;
pub use ticker::{Tick, Ticker, TickerCallback, TickerId, UpdatePriority};
#[cfg(target_arch = "wasm32")]
pub use web::WebApp;

use crate::assets::Assets;
use tasks::Tasks;
use ticker::Step;

/// What an application is created with.
pub struct AppOptions<'a> {
    /// The application shows what was drawn at the end of each frame, so `auto_present` has no effect. The ticker runs
    /// on the same clock.
    pub renderer: RendererOptions<'a>,
    /// What the screen is filled with before the stage is drawn.
    pub background: Color,
    /// Otherwise nothing is drawn until [`Ticker::start`] is called.
    pub auto_start: bool,
    /// For another platform or parsers of one's own. They serve one application at a time.
    pub assets: Assets,
}

impl Default for AppOptions<'_> {
    /// Like PixiJS, 800 by 600 units and black.
    fn default() -> Self {
        Self {
            renderer: RendererOptions::default(),
            background: default_background(),
            auto_start: true,
            assets: Assets::new(),
        }
    }
}

fn default_background() -> Color {
    Color::new(0x00_0000).unwrap_or_default()
}

/// A frame that was completed.
#[derive(Debug, Default)]
#[non_exhaustive]
pub struct Frame {
    /// What happened since the last frame before anything was drawn. Empty if the stage was not drawn, then the next
    /// frame has it.
    pub report: FrameReport,
    /// Whether the screen shows something new. Not if the ticker is stopped or the window is hidden.
    pub is_presented: bool,
}

/// How often tasks that started each other can go on before everything else has its turn.
const MAX_ROUNDS: u32 = 8;

/// A scene with a renderer, a ticker and assets.
pub struct App {
    scene: Scene,
    services: Services,
}

impl App {
    /// Opens a renderer and starts the ticker.
    pub async fn open(options: AppOptions<'_>) -> Result<Self, GpuError> {
        let clock = Rc::clone(&options.renderer.clock);
        let renderer = WgpuRenderer::new(RendererOptions {
            auto_present: false,
            ..options.renderer
        })
        .await?;
        let mut app = Self::with_parts(renderer, clock, options.assets);
        app.services.background = options.background;
        if options.auto_start {
            app.services.ticker.start();
        }
        Ok(app)
    }

    /// Uses a renderer that exists already. Drawing with it must not show the screen by itself. The ticker is stopped.
    pub fn with_renderer(renderer: impl AppRenderer, clock: Rc<dyn Clock>) -> Self {
        Self::with_parts(renderer, clock, Assets::new())
    }

    fn with_parts(renderer: impl AppRenderer, clock: Rc<dyn Clock>, assets: Assets) -> Self {
        let mut scene = Scene::new();
        #[cfg(feature = "text")]
        scene.resources.insert(rpixi_text::font::FontLibrary::new());
        let stage = scene.create(NodeKind::Container);
        let tasks = Tasks::default();
        let work = Arc::clone(tasks.work());
        assets.wake_app(move || work.notify());
        let mut app = Self {
            scene,
            services: Services {
                ticker: Ticker::new(Rc::clone(&clock)),
                assets,
                pool: TexturePool::default(),
                background: default_background(),
                stage,
                renderer: Box::new(renderer),
                clock,
                tasks,
                report: FrameReport::default(),
                has_ended: false,
            },
        };
        app.with(|cx| cx.update_pool());
        app
    }

    /// Lends the context without a callback. What is drawn into the screen is only shown by the next [`App::with`] or
    /// [`App::frame`].
    pub const fn context(&mut self) -> Context<'_> {
        Context {
            scene: &mut self.scene,
            app: &mut self.services,
        }
    }

    /// Lends the context, for example for an event. If something was drawn into the screen, it is shown after that.
    pub fn with<R>(&mut self, callback: impl FnOnce(&mut Context<'_>) -> R) -> R {
        let result = callback(&mut self.context());
        self.services.renderer.present();
        result
    }

    /// Updates and draws once: first tasks and assets that are ready, then the ticker with everything that belongs to
    /// it, which includes drawing the stage. If the renderer has no window or canvas, the stage is only updated.
    ///
    /// To get a picture of exactly this frame, capture [`Scene::render_frame`] with [`Services::renderer`]. Unlike
    /// [`Context::capture`], that updates nothing.
    pub fn frame(&mut self) -> Result<Frame, RenderError> {
        self.frame_at(self.services.clock.now_ms())
    }

    /// Like [`App::frame`] at a time that is known more exactly than by looking at the clock.
    pub fn frame_at(&mut self, now_ms: f64) -> Result<Frame, RenderError> {
        if self.has_ended() {
            return Ok(Frame::default());
        }
        self.context().update_assets();
        self.run_tasks();

        let mut cx = self.context();
        let mut drawn = None;
        let ticker = &mut cx.app.ticker;
        if ticker.is_started()
            && let Some(tick) = ticker.begin(now_ms)
        {
            while !cx.app.has_ended
                && let Some(step) = cx.app.ticker.next_step()
            {
                match step {
                    Step::Call(id, mut callback) => {
                        callback(&mut cx, &tick);
                        cx.app.ticker.put_back(id, callback);
                    }
                    Step::Draw => {
                        drawn = Some(match cx.draw_stage(tick.delta_ms as f32) {
                            Err(RenderError::NoScreen) => Ok(()),
                            result => result,
                        });
                    }
                }
            }
            cx.app.ticker.end(now_ms);
        }
        let is_presented = self.services.renderer.present();
        let report = match drawn {
            Some(Ok(())) => std::mem::take(&mut self.services.report),
            Some(Err(error)) => return Err(error),
            None => FrameReport::default(),
        };
        Ok(Frame {
            report,
            is_presented,
        })
    }

    /// Lets everything go on that [`Context::spawn`] has started and that has something to do. Costs almost nothing if
    /// there is nothing. [`App::frame`] does it, too.
    pub fn run_tasks(&mut self) {
        for _ in 0..MAX_ROUNDS {
            let work = self.services.tasks.work();
            if self.services.has_ended || !work.is_waiting() {
                return;
            }
            work.start();
            self.with(|cx| {
                cx.update_assets();
                for id in cx.app.tasks.ready() {
                    if !cx.app.has_ended
                        && let Some(finish) = cx.app.tasks.poll(id)
                    {
                        finish(cx);
                    }
                }
            });
        }
    }

    /// Wakes `driver` once, as soon as [`App::run_tasks`] has something to do. For whoever does not call
    /// [`App::frame`] all the time.
    pub fn wake_by(&self, driver: &Waker) {
        let work = self.services.tasks.work();
        work.add_driver(driver);
        if work.is_waiting() {
            work.notify();
        }
    }

    /// Runs tasks until none is left, without frames in between. The ticker stands still in the meantime, but its clock
    /// goes on unless it is a manual one.
    pub async fn settled(&mut self) {
        std::future::poll_fn(|cx| self.poll_settled(cx)).await;
    }

    /// The same as [`App::settled`] for an application that others use while waiting.
    pub fn poll_settled(&mut self, cx: &mut TaskContext<'_>) -> Poll<()> {
        self.run_tasks();
        if self.services.has_ended || self.services.tasks.is_empty() {
            return Poll::Ready(());
        }
        self.wake_by(cx.waker());
        Poll::Pending
    }

    /// Whether [`Services::exit`] was called. Neither frames nor tasks do anything then.
    pub const fn has_ended(&self) -> bool {
        self.services.has_ended
    }
}

//! Application, ticker and window or canvas integration.
//!
//! An [`App`] owns a scene, a renderer and everything else that a program needs, and lends it to callbacks as
//! [`Context`]. On its own it does nothing: something has to call [`App::frame`]. `run` does that in a window,
//! `WebApp` on a canvas, and tests do it by hand.

mod accessibility;
mod animation;
mod context;
#[cfg(not(target_arch = "wasm32"))]
mod desktop;
mod device;
#[cfg(target_arch = "wasm32")]
mod dom;
mod extract;
mod listeners;
mod prepare;
mod renderer;
mod resize;
mod tasks;
pub mod testing;
mod ticker;
#[cfg(target_arch = "wasm32")]
mod web;

use std::rc::Rc;
use std::sync::Arc;
use std::task::{Context as TaskContext, Poll, Waker};

use rpixi_core::color::Color;
use rpixi_core::graphics::set_default_bezier_smoothness;
use rpixi_core::interface::{EventMode, FrameReport, NodeKind, RenderError};
#[cfg(feature = "text")]
use rpixi_core::interface::{Filter, FilterProgram};
use rpixi_core::scene::Scene;
#[cfg(feature = "text")]
use rpixi_render::filter::BlurFilter;
use rpixi_render::gpu::GpuError;
use rpixi_render::registry::Clock;
use rpixi_render::texture::TexturePool;
use rpixi_render::{RendererOptions, WgpuRenderer};

pub use accessibility::{AccessRole, Accessibility, AccessibilityOptions, AccessibleTarget};
#[cfg(feature = "gif")]
pub use animation::GifSprite;
pub use animation::{
    AnimatedSprite, AnimatedSpriteOptions, AnimationError, AnimationFrames, Animations, FrameObject,
};
pub use context::{Context, Services};
#[cfg(not(target_arch = "wasm32"))]
pub use desktop::{RunError, WindowInput, WindowOptions, run};
pub use device::{DeviceEvent, DeviceListenerId, Opened, ScreenSource};
#[cfg(target_arch = "wasm32")]
pub use dom::DomContainer;
pub use extract::{ExtractError, ExtractOptions, ExtractTarget, ExtractedCanvas, ExtractedImage};
pub use prepare::{Prepare, PrepareSource};
pub use renderer::AppRenderer;
pub use resize::ResizeListenerId;
pub use rpixi_render::prepare::{PrepareError, PrepareItem};
pub use tasks::TaskId;
pub use ticker::{Tick, Ticker, TickerCallback, TickerId, UpdatePriority};
#[cfg(target_arch = "wasm32")]
pub use web::WebApp;

use crate::assets::Assets;
use crate::events::{EventFeatures, EventSystem};
use device::Device;
use resize::ResizeListeners;
use tasks::Tasks;
use ticker::Step;

/// How [`App`] tests cullable nodes against its screen before drawing the stage.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CullerOptions {
    /// Use the current transforms. The default uses those from the last frame,
    /// matching the CullerPlugin in PixiJS 8.24.
    pub update_transform: bool,
}

/// What an application is created with.
pub struct AppOptions<'a> {
    /// The application shows what was drawn at the end of each frame, so `auto_present` has no effect. The ticker runs
    /// on the same clock.
    pub renderer: RendererOptions<'a>,
    /// What the screen is filled with before the stage is drawn.
    pub background: Color,
    /// See [`Services::clear_before_render`].
    pub clear_before_render: bool,
    /// Otherwise nothing is drawn until [`Ticker::start`] is called or the screen gets another size.
    pub auto_start: bool,
    /// Enables automatic culling. By default only explicit calls to [`Scene::cull`] cull nodes.
    pub culler: Option<CullerOptions>,
    /// Opt in to a desktop AccessKit adapter or a browser mirror of the scene.
    pub accessibility: Option<AccessibilityOptions>,
    pub event_features: EventFeatures,
    /// What nodes have that are not given a mode themselves, as with [`Scene::set_default_event_mode`].
    pub event_mode: EventMode,
    /// What the screen gets its size from, instead of the width and height of the renderer. In a window of the desktop,
    /// it always follows the window.
    pub resize_to: Option<ResizeTo>,
    /// Gives a canvas the size on the page that fits its resolution. A window of the desktop always has it.
    pub auto_density: bool,
    /// How smooth curves are that do not say it themselves, from 0 to 1. This also holds for other applications of this
    /// thread and for graphics that are drawn later, as in PixiJS. `None` leaves it as it is, which is 0.5 at first.
    pub bezier_smoothness: Option<f32>,
    /// For another platform or parsers of one's own. They serve one application at a time.
    pub assets: Assets,
}

impl Default for AppOptions<'_> {
    /// Like PixiJS, 800 by 600 units and black.
    fn default() -> Self {
        Self {
            renderer: RendererOptions::default(),
            background: default_background(),
            clear_before_render: true,
            auto_start: true,
            culler: None,
            accessibility: None,
            event_features: EventFeatures::default(),
            event_mode: EventMode::default(),
            resize_to: None,
            auto_density: false,
            bezier_smoothness: None,
            assets: Assets::new(),
        }
    }
}

/// What the size of the screen follows.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub enum ResizeTo {
    /// The window or the page.
    Window,
    /// The inside of an element, without its scroll bars. It is measured again when the size of the window changes, and
    /// by [`Context::fit`] and [`Services::queue_resize`].
    #[cfg(target_arch = "wasm32")]
    Element(web_sys::HtmlElement),
}

/// What [`App::destroy`] leaves over.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DestroyOptions {
    /// Destroys everything below the stage, too. Otherwise the children of the stage stay without a parent.
    pub children: bool,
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

/// What a filter needs around a text. Others than [`BlurFilter`] say it in their settings.
#[cfg(feature = "text")]
fn filter_padding(filter: &Filter) -> f32 {
    let blur = match &filter.program {
        FilterProgram::Pipe { parameters, .. } => parameters.get::<BlurFilter>(),
        _ => None,
    };
    filter.padding + blur.map_or(0.0, BlurFilter::padding)
}

impl App {
    /// Opens a renderer and starts the ticker.
    pub async fn open(options: AppOptions<'_>) -> Result<Self, GpuError> {
        if let Some(smoothness) = options.bezier_smoothness {
            set_default_bezier_smoothness(smoothness);
        }
        #[cfg(target_arch = "wasm32")]
        let canvas = match options.renderer.screen.as_ref() {
            Some(rpixi_render::gpu::Screen::Canvas(canvas)) => Some(canvas.clone()),
            _ => None,
        };
        let clock = Rc::clone(&options.renderer.clock);
        let device = Device::new(options.renderer.screen.as_ref());
        let renderer = WgpuRenderer::new(RendererOptions {
            auto_present: false,
            ..options.renderer
        })
        .await?;
        let mut app = Self::with_parts(renderer, clock, options.assets, device);
        if let Some(options) = options.accessibility {
            app.services.accessibility = Accessibility::new(options);
        }
        #[cfg(target_arch = "wasm32")]
        app.services.set_dom_canvas(canvas);
        app.scene.set_default_event_mode(options.event_mode);
        app.services.background = options.background;
        app.services.clear_before_render = options.clear_before_render;
        app.services.culler = options.culler;
        app.services.events.features = options.event_features;
        if options.auto_start {
            app.services.ticker.start();
        }
        Ok(app)
    }

    /// Uses a renderer that exists already. Drawing with it must not show the screen by itself. The ticker is stopped.
    pub fn with_renderer(renderer: impl AppRenderer, clock: Rc<dyn Clock>) -> Self {
        Self::with_parts(renderer, clock, Assets::new(), Device::default())
    }

    fn with_parts(
        renderer: impl AppRenderer,
        clock: Rc<dyn Clock>,
        assets: Assets,
        device: Device,
    ) -> Self {
        let mut scene = Scene::new();
        #[cfg(target_arch = "wasm32")]
        let dom = dom::Overlay::new(&mut scene);
        #[cfg(feature = "text")]
        {
            let mut atlas = rpixi_text::atlas::GlyphAtlas::new();
            atlas.set_filter_padding(filter_padding);
            scene.resources.insert(rpixi_text::font::FontLibrary::new());
            scene.resources.insert(atlas);
        }
        #[cfg(feature = "bitmap-text")]
        scene
            .resources
            .insert(rpixi_text::bitmap_library::BitmapFontLibrary::new());
        let stage = scene.create(NodeKind::Container);
        let tasks = Tasks::default();
        let work = Arc::clone(tasks.work());
        assets.wake_app(move || work.notify());
        assets.set_texture_compressions(&renderer.info().texture_compressions);
        #[cfg(all(target_arch = "wasm32", feature = "video"))]
        assets.set_direct_video(renderer.info().backend == rpixi_core::interface::Backend::WebGpu);
        let mut app = Self {
            scene,
            services: Services {
                ticker: Ticker::new(Rc::clone(&clock)),
                animations: Animations::default(),
                prepare: prepare::Queue::default(),
                assets,
                pool: TexturePool::default(),
                background: default_background(),
                clear_before_render: true,
                culler: None,
                accessibility: Accessibility::default(),
                events: EventSystem::new(EventFeatures::default()),
                stage,
                drawn: None,
                resize_listeners: ResizeListeners::default(),
                resize_to: None,
                is_resize_queued: false,
                #[cfg(target_arch = "wasm32")]
                page: web::Page::default(),
                #[cfg(target_arch = "wasm32")]
                dom,
                #[cfg(not(target_arch = "wasm32"))]
                window: None,
                renderer: Box::new(renderer),
                device,
                clock,
                tasks,
                report: FrameReport::default(),
                has_ended: false,
            },
        };
        app.with(|cx| cx.update_pool());
        app.services.watch_device();
        #[cfg(feature = "text")]
        app.services.on_device(|cx, event| {
            if matches!(event, DeviceEvent::Restored)
                && let Ok(mut atlas) = cx
                    .scene
                    .resources
                    .get_mut::<rpixi_text::atlas::GlyphAtlas>()
            {
                atlas.filter_again();
            }
        });
        app
    }

    /// Ends the application and frees everything on the GPU. What is left of the scene is returned. Dropping the
    /// application instead frees that as well.
    pub fn destroy(mut self, options: &DestroyOptions) -> Scene {
        let stage = self.services.stage;
        self.services.has_ended = true;
        // Both fail if the stage was destroyed before.
        _ = if options.children {
            self.scene.destroy(stage)
        } else {
            self.scene.destroy_keeping_children(stage)
        };
        self.services.renderer.destroy();
        self.scene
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
        self.services.present();
        result
    }

    /// Updates and draws once: first tasks and assets that are ready, then the ticker with everything that belongs to
    /// it, which includes drawing the stage. If the renderer has no window or canvas, or has lost its device, the stage is
    /// only updated.
    ///
    /// To get a picture of exactly this frame, capture [`Scene::render_frame`] with [`Services::renderer`]. Unlike
    /// [`Context::capture`], that updates nothing.
    pub fn frame(&mut self) -> Result<Frame, RenderError> {
        self.frame_at(self.services.clock.now_ms())
    }

    /// Like [`App::frame`] at a time that is known more exactly than by looking at the clock.
    pub fn frame_at(&mut self, now_ms: f64) -> Result<Frame, RenderError> {
        if self.has_ended() {
            self.services.prepare.finish(Err(PrepareError::Cancelled));
            return Ok(Frame::default());
        }
        if self.services.is_resize_queued {
            self.context().fit();
        }
        self.context().update_assets();
        self.run_tasks();

        let mut cx = self.context();
        let mut drawn = None;
        let ticker = &mut cx.app.ticker;
        if ticker.is_started()
            && let Some(tick) = ticker.begin(now_ms)
        {
            cx.prepare_next();
            cx.repeat_move(&tick);
            while !cx.app.has_ended
                && let Some(step) = cx.app.ticker.next_step()
            {
                match step {
                    Step::Call(id, mut callback) => {
                        callback(&mut cx, &tick);
                        cx.app.ticker.put_back(id, callback);
                    }
                    Step::Animate => {
                        #[cfg(all(feature = "video", target_arch = "wasm32"))]
                        cx.app
                            .assets
                            .advance_videos(&mut cx.scene.textures, tick.delta_ms);
                        cx.app.animations.update(cx.scene, tick.delta_time);
                    }
                    Step::Draw => drawn = Some(cx.draw_stage(tick.delta_ms as f32)),
                }
            }
            cx.app.ticker.end(now_ms);
        } else if cx.app.device.end_redraw() {
            drawn = Some(cx.draw_stage(0.0));
        }
        if drawn.is_none()
            && cx.app.accessibility.has_requests()
            && let Some((root, transform)) = cx.app.accessibility.last_screen
        {
            cx.sync_accessibility(root, transform);
        }
        if cx.app.has_ended {
            cx.app.prepare.finish(Err(PrepareError::Cancelled));
        }
        let is_presented = self.services.present();
        if matches!(drawn, Some(Err(_))) {
            self.context().check_device();
        }
        let report = match drawn {
            Some(Err(error))
                if error != RenderError::NoScreen && self.services.renderer.lost().is_none() =>
            {
                return Err(error);
            }
            Some(_) => std::mem::take(&mut self.services.report),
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
                cx.check_device();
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

//! Runs a demo step by step, for the comparison with PixiJS. `tests/demos/README.md` says what a step does, and
//! `tests/demos/page` does the same for the original.

pub mod input;
pub mod random;
#[cfg(test)]
pub(crate) mod tests;
pub mod texts;
pub mod timers;

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use rpixi::app::{App, AppOptions, Context, DeviceEvent, UpdatePriority};
use rpixi::assets::{AssetError, Assets};
use rpixi_core::color::{Color, ColorError};
use rpixi_core::interface::{
    CaptureOptions, CapturedImage, LocalFuture, NodeId, NodeKind, RenderError, RenderOptions,
    RenderTarget, SceneError, TextureDescriptor, TextureError, TextureId,
};
use rpixi_render::gpu::{GpuError, GpuOptions, Screen};
use rpixi_render::registry::Clock;
use rpixi_render::{RendererOptions, wgpu};
use rpixi_text::TextError;
use rpixi_text::font::FontDescriptor;

use crate::demo::{Demo, DemoApp, Shared, Start, on_stage, report};
use input::InputEvent;
use texts::TextDescription;

/// Milliseconds.
const STEP: f64 = 1000.0 / 60.0;

#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum PlayerError {
    #[error("{0} is not ported")]
    NotPorted(&'static str),
    #[error("step {step} does not follow {last}")]
    Step { step: u32, last: u32 },
    #[error("the background: {0}")]
    Background(#[from] ColorError),
    #[error("the font {url}: {error}")]
    Font { url: String, error: AssetError },
    #[error("the font {url}: {error}")]
    InvalidFont { url: String, error: TextError },
    #[error("could not seek a video: {0}")]
    Video(AssetError),
    #[error(transparent)]
    Gpu(#[from] GpuError),
    #[error(transparent)]
    Render(#[from] RenderError),
    #[error(transparent)]
    Scene(#[from] SceneError),
    #[error(transparent)]
    Texture(#[from] TextureError),
    #[error("there is no picture, because the demo has not drawn anything in this step")]
    NoPicture,
}

/// What to run, and how.
pub struct PlayerOptions<'a> {
    pub demo: &'static Demo,
    /// The canvas.
    pub screen: Option<Screen<'a>>,
    /// What happens without one.
    pub offscreen: Offscreen,
    /// Others are not tried.
    pub backends: wgpu::Backends,
    /// Of the page, for demos that fill it.
    pub size: [f32; 2],
    /// A square number. They share the screen.
    pub copies: u32,
    pub input: Vec<InputEvent>,
    /// Otherwise texts are left out of what is drawn. The demo does not notice.
    pub has_texts: bool,
    pub assets: Assets,
    /// Addresses of font files, and what they are registered as.
    pub fonts: Vec<(String, FontDescriptor)>,
}

/// Where steps are drawn if there is no canvas, because the application does not draw then.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Offscreen {
    /// Every step is captured, see [`Player::picture`].
    #[default]
    Picture,
    /// Every step is drawn into the same texture, and never read. For the performance measurement.
    Texture,
}

/// The clock of the demo. It only moves between two steps.
#[derive(Default)]
struct StepClock(Cell<f64>);

impl Clock for StepClock {
    fn now_ms(&self) -> f64 {
        self.0.get()
    }
}

type Picture = LocalFuture<'static, Result<CapturedImage, RenderError>>;

/// What the present step has done.
#[derive(Default)]
struct Drawing {
    is_done: Cell<bool>,
    hidden: RefCell<Vec<NodeId>>,
    picture: RefCell<Option<Picture>>,
}

/// An application with one or several copies of a demo.
pub struct Player {
    app: App,
    clock: Rc<StepClock>,
    shared: Rc<Shared>,
    drawing: Rc<Drawing>,
    input: Vec<InputEvent>,
    /// What is drawn.
    root: NodeId,
    /// The stage of the application while no copy of the demo has its turn. It is never drawn.
    outside: NodeId,
    /// The stage of the copy that gets the input.
    first_stage: NodeId,
    /// Of the grid of copies.
    columns: u32,
    last_step: u32,
    /// Once is enough: the node stays there, and every step would say it again.
    has_told_of_strays: bool,
}

impl Player {
    /// Resolves when everything is there that the demo loads at first.
    pub async fn open(options: PlayerOptions<'_>) -> Result<Self, PlayerError> {
        let demo = options.demo;
        let setup = &demo.setup;
        let start = demo.start.ok_or(PlayerError::NotPorted(demo.id))?;
        let [width, height] = demo.canvas_size(options.size);
        let mut background = Color::new(setup.background)?;
        background.set_alpha(setup.background_alpha);
        let offscreen = options.screen.is_none().then_some(options.offscreen);
        let clock = Rc::new(StepClock::default());
        let app = App::open(AppOptions {
            renderer: RendererOptions {
                screen: options.screen,
                width,
                height,
                antialias: setup.antialias,
                gpu: GpuOptions {
                    backends: options.backends,
                    ..GpuOptions::default()
                },
                clock: Rc::<StepClock>::clone(&clock),
                ..RendererOptions::default()
            },
            background,
            assets: options.assets,
            ..AppOptions::default()
        })
        .await?;
        let mut player = Self::new(app, clock, options.input);
        player.add_fonts(options.fonts).await?;
        let output = match offscreen {
            None => None,
            Some(Offscreen::Picture) => Some(Output::Picture {
                antialias: setup.antialias,
            }),
            Some(Offscreen::Texture) => Some(Output::Texture(player.target(setup.antialias)?)),
        };
        player.watch_drawing(options.has_texts, output);
        player.start(start, options.copies).await?;
        Ok(player)
    }

    fn new(mut app: App, clock: Rc<StepClock>, input: Vec<InputEvent>) -> Self {
        let cx = app.context();
        if let Some(renderer) = cx.app.wgpu() {
            crate::common::DropShadowFilter::register(renderer.extensions());
        }
        let root = cx.app.stage();
        let outside = cx.scene.create(NodeKind::Container);
        cx.app.set_stage(outside);
        // The application recovers by itself, but pictures and measurements are not worth anything then.
        cx.app.on_device(|_, event| match event {
            DeviceEvent::Lost(reason) => log::error!("the device is lost: {reason}"),
            DeviceEvent::Failed(error) => log::error!("there is no new device: {error}"),
            _ => {}
        });
        Self {
            app,
            clock,
            shared: Rc::default(),
            drawing: Rc::default(),
            input,
            root,
            outside,
            first_stage: root,
            columns: 1,
            last_step: 0,
            has_told_of_strays: false,
        }
    }

    async fn start(&mut self, start: Start, copies: u32) -> Result<(), PlayerError> {
        self.columns = copies.isqrt().max(1);
        for copy in 0..self.columns.pow(2) {
            // All of them start with the same numbers, one after the other.
            self.shared.random.reset();
            let clock = Rc::clone(&self.clock);
            let stage = self.stage_of(copy)?;
            if copy == 0 {
                self.first_stage = stage;
            }
            let demo = DemoApp {
                stage,
                screen: self.app.context().app.screen(),
                now_ms: Rc::new(move || clock.now_ms()),
                shared: Rc::clone(&self.shared),
            };
            self.app
                .with(|cx| report(on_stage(stage, cx, |cx| start(cx, &demo))));
            loop {
                self.app.settled().await;
                if !self.run_timers() {
                    break;
                }
            }
        }
        self.report_errors();
        Ok(())
    }

    async fn add_fonts(&mut self, fonts: Vec<(String, FontDescriptor)>) -> Result<(), PlayerError> {
        for (url, descriptor) in fonts {
            let files = self.app.context().app.assets.context();
            let bytes = match files.fetch(&url).await {
                Ok(bytes) => bytes.into_vec(),
                Err(error) => return Err(PlayerError::Font { url, error }),
            };
            let mut cx = self.app.context();
            let added = cx.with_fonts(|fonts| fonts.add(bytes, &descriptor).map(|_| ()));
            added.map_err(|error| PlayerError::InvalidFont { url, error })?;
        }
        Ok(())
    }

    /// The stage of a copy. If there are several, each lies in a cell of a grid, whose transform the demo cannot
    /// change.
    fn stage_of(&mut self, copy: u32) -> Result<NodeId, SceneError> {
        let columns = self.columns;
        let root = self.root;
        let cx = self.app.context();
        if columns == 1 {
            return Ok(root);
        }
        let screen = cx.app.screen();
        let place = |index: u32, length: f32| index as f32 * length / columns as f32;
        let cell = cx.scene.create(NodeKind::Container);
        cx.scene.set_scale(cell, [1.0 / columns as f32; 2])?;
        let (column, row) = (copy % columns, copy / columns);
        let place = [place(column, screen.width), place(row, screen.height)];
        cx.scene.set_position(cell, place)?;
        cx.scene.add_child(root, cell)?;
        let stage = cx.scene.create(NodeKind::Container);
        cx.scene.add_child(cell, stage)?;
        Ok(stage)
    }

    /// A texture like the screen.
    fn target(&mut self, antialias: bool) -> Result<TextureId, TextureError> {
        let cx = self.app.context();
        let (width, height) = cx.app.renderer().size();
        let descriptor = TextureDescriptor {
            antialias,
            ..TextureDescriptor::new(width, height)
        };
        cx.scene.textures.create_target(descriptor)
    }

    /// Puts what is to be drawn on the stage only for that moment, and leaves out the texts if they are not wanted. With
    /// `output`, it also draws every step, because the application does not draw without a screen.
    fn watch_drawing(&mut self, has_texts: bool, output: Option<Output>) {
        let (root, outside) = (self.root, self.outside);
        let ticker = &mut self.app.context().app.ticker;
        let drawing = Rc::clone(&self.drawing);
        let just_before = UpdatePriority(UpdatePriority::LOW.0 + 1);
        ticker.add_with(just_before, move |cx, _| {
            cx.app.set_stage(root);
            if !has_texts {
                *drawing.hidden.borrow_mut() = texts::hide(cx.scene, root);
            }
        });
        let drawing = Rc::clone(&self.drawing);
        // The application draws with this priority as well, and has come first.
        ticker.add_with(UpdatePriority::LOW, move |cx, _| {
            drawing.is_done.set(true);
            match output {
                None => {}
                Some(Output::Picture { antialias }) => {
                    *drawing.picture.borrow_mut() = take_picture(cx, antialias);
                }
                Some(Output::Texture(target)) => draw_into(cx, target),
            }
            texts::show(cx.scene, drawing.hidden.take());
            cx.app.set_stage(outside);
        });
    }

    /// The first part of a step: moves the clock, passes on the input, and waits for what that has started. Has to be
    /// called with 1, 2, 3 and so on.
    ///
    /// Videos seek here after the input. Their textures update in the frame.
    pub async fn prepare(&mut self, step: u32) -> Result<(), PlayerError> {
        self.prepare_with_controls(step, &[]).await
    }

    /// Run any control events that occurred on the page since the previous step,
    /// then the input script. A manual event has already changed its HTML control.
    pub async fn prepare_with_controls(
        &mut self,
        step: u32,
        controls: &[(String, String)],
    ) -> Result<(), PlayerError> {
        if step != self.last_step + 1 {
            let last = self.last_step;
            return Err(PlayerError::Step { step, last });
        }
        self.last_step = step;
        self.clock.0.set(f64::from(step) * STEP);
        self.drawing.is_done.set(false);
        self.drawing.picture.take();
        for (target, value) in controls {
            let shared = &self.shared;
            self.app
                .with(|cx| report(input::use_control(target, value, cx, shared)));
            self.app.settled().await;
        }
        for event in self.input.iter().filter(|event| event.is_due(step)) {
            // So that it hits the first copy.
            let scale = 1.0 / f64::from(self.columns);
            let (shared, stage) = (&self.shared, self.first_stage);
            let apply = |cx: &mut Context<'_>| input::apply(event, step, scale, cx, shared);
            self.app.with(|cx| report(on_stage(stage, cx, apply)));
            self.app.settled().await;
        }
        if !self.shared.video_seeks.borrow().is_empty() {
            let seconds = self.clock.now_ms() / 1000.;
            let videos = self.shared.video_seeks.borrow().clone();
            for seek in videos {
                seek(seconds).await.map_err(PlayerError::Video)?;
            }
        }
        Ok(())
    }

    /// The second part, and all that the performance measurement times: timers, the ticker, and drawing. Everything is
    /// submitted when it returns.
    pub fn frame(&mut self) -> Result<(), PlayerError> {
        self.run_timers();
        let frame = self.app.frame()?;
        for error in &frame.report.errors {
            log::error!("{error}");
        }
        self.report_errors();
        Ok(())
    }

    /// The last part: waits for what the frame has started.
    pub async fn settled(&mut self) {
        self.app.settled().await;
        self.report_errors();
    }

    /// Whether the demo has drawn something in this step. It may have stopped the ticker.
    pub fn has_drawn(&self) -> bool {
        self.drawing.is_done.get()
    }

    /// What this step has drawn, if there is no screen.
    pub async fn picture(&mut self) -> Result<CapturedImage, PlayerError> {
        let picture = self.drawing.picture.take();
        Ok(picture.ok_or(PlayerError::NoPicture)?.await?)
    }

    /// The canvas and, when a desktop demo draws an HTML substitute, the whole page.
    /// The regular frame includes the overlay. Only the comparison needs another draw.
    #[cfg(not(target_arch = "wasm32"))]
    pub async fn desktop_pictures(
        &mut self,
        demo: &Demo,
        has_texts: bool,
    ) -> Result<(CapturedImage, Option<CapturedImage>), PlayerError> {
        let picture = self.picture().await?;
        let Some(overlay) = self.shared.page_overlay.get() else {
            return Ok((picture, None));
        };
        let mut cx = self.app.context();
        let options = capture_options(&mut cx, demo.setup.antialias);
        let was_renderable = cx.scene.renderable(overlay);
        cx.scene.set_renderable(overlay, false)?;
        let hidden = (!has_texts).then(|| texts::hide(cx.scene, self.root));
        let canvas = cx.capture(self.root, 1., &options);
        if let Some(hidden) = hidden {
            texts::show(cx.scene, hidden);
        }
        cx.scene.set_renderable(overlay, was_renderable)?;
        Ok((canvas.await?, Some(picture)))
    }

    /// The background as it is now: red, green, blue and alpha from 0 to 255.
    pub fn background(&mut self) -> [u8; 4] {
        let background = self.app.context().app.background.to_array();
        background.map(|channel| (channel * 255.0).round() as u8)
    }

    /// The texts on the screen, in the order in which they are drawn.
    pub fn describe_texts(&mut self) -> Result<Vec<TextDescription>, PlayerError> {
        Ok(texts::describe(self.app.context().scene, self.root)?)
    }

    pub const fn app(&mut self) -> &mut App {
        &mut self.app
    }

    /// Runs the timers that are due, each at its own time. Returns whether there were any.
    fn run_timers(&mut self) -> bool {
        let end = self.clock.now_ms();
        let mut has_run = false;
        loop {
            let next = self.shared.timers.borrow_mut().take_next(end);
            let Some((id, due, mut callback)) = next else {
                break;
            };
            self.clock.0.set(due);
            self.app.with(|cx| report(callback(cx)));
            self.shared.timers.borrow_mut().put_back(id, callback);
            has_run = true;
        }
        self.clock.0.set(end);
        has_run
    }

    /// Whether a callback has taken the stage of the application for its own.
    fn has_strays(&mut self) -> bool {
        let scene = self.app.context().scene;
        !scene.children(self.outside).is_empty()
    }

    /// Logs what no call has returned.
    fn report_errors(&mut self) {
        if !self.has_told_of_strays && self.has_strays() {
            self.has_told_of_strays = true;
            log::error!("something is on no stage: use demo.stage() instead of cx.app.stage()");
        }
        let Some(renderer) = self.app.context().app.wgpu() else {
            return;
        };
        for error in renderer.gpu().take_errors() {
            log::error!("{error}");
        }
    }
}

/// What every step is drawn into besides the screen.
#[derive(Clone, Copy)]
enum Output {
    /// The value is whether edges are smoothed.
    Picture {
        antialias: bool,
    },
    Texture(TextureId),
}

/// Draws the frame that was just updated, as the application does with a screen.
fn draw_into(cx: &mut Context<'_>, target: TextureId) {
    let options = RenderOptions {
        target: RenderTarget::texture(target),
        ..cx.app.screen_options()
    };
    let Some(mut frame) = cx.scene.render_frame() else {
        return;
    };
    if let Err(error) = cx.app.renderer().render(&mut frame, &options) {
        log::error!("{error}");
    }
}

fn capture_options(cx: &mut Context<'_>, antialias: bool) -> CaptureOptions {
    let (width, height) = cx.app.renderer().size();
    CaptureOptions {
        width,
        height,
        clear: cx.app.background.to_array(),
        transform: None,
        antialias,
        timeout: Duration::from_secs(10),
    }
}

/// The frame that was just updated.
fn take_picture(cx: &mut Context<'_>, antialias: bool) -> Option<Picture> {
    let options = capture_options(cx, antialias);
    let mut frame = cx.scene.render_frame()?;
    Some(cx.app.renderer().capture(&mut frame, &options))
}

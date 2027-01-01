//! Backend selection, device creation and what happens when the device is lost.

mod parts;
mod timing;
#[cfg(all(target_arch = "wasm32", feature = "webgl"))]
mod webgl;
#[cfg(all(target_arch = "wasm32", feature = "webgl"))]
pub(crate) use webgl::restored;

use std::cell::{Cell, OnceCell, RefCell};
use std::ops::Deref;
use std::rc::Rc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::task::{Context, Poll, Waker};
use std::time::Duration;

use rpixi_core::interface::{Backend, RenderError, RendererInfo, TextureCompression};

pub(crate) use parts::{MOST_PASSES, Parts};
pub use timing::PassTimes;
use timing::Timing;

/// Creates the surface to present to. It may run once per backend that is tried.
pub type CreateSurface<'a> =
    dyn Fn(&wgpu::Instance) -> Result<wgpu::Surface<'static>, wgpu::CreateSurfaceError> + 'a;

/// The window or canvas to present to.
#[derive(Clone)]
#[non_exhaustive]
pub enum Screen<'a> {
    #[cfg(target_arch = "wasm32")]
    Canvas(web_sys::HtmlCanvasElement),
    #[cfg(target_arch = "wasm32")]
    OffscreenCanvas(web_sys::OffscreenCanvas),
    /// Anything else that wgpu can present to. Do not use it for canvases: with WebGL2, wgpu panics if the context
    /// of the canvas is lost, which cannot be checked here.
    Surface(&'a CreateSurface<'a>),
}

#[cfg(target_arch = "wasm32")]
impl From<web_sys::HtmlCanvasElement> for Screen<'_> {
    fn from(canvas: web_sys::HtmlCanvasElement) -> Self {
        Self::Canvas(canvas)
    }
}

#[cfg(target_arch = "wasm32")]
impl From<web_sys::OffscreenCanvas> for Screen<'_> {
    fn from(canvas: web_sys::OffscreenCanvas) -> Self {
        Self::OffscreenCanvas(canvas)
    }
}

#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum GpuError {
    #[error("no usable GPU backend: {}", .0.join("; "))]
    NoBackend(Vec<String>),
    #[error("the surface does not support {}", .0.map_or("any 8-bit unorm format".to_owned(), |format| format!("{format:?}")))]
    SurfaceFormat(Option<wgpu::TextureFormat>),
    #[error("a surface of {width}x{height} pixels is not between 1 and {max}")]
    SurfaceSize { width: u32, height: u32, max: u32 },
    #[error("the surface could not be configured: {0}")]
    SurfaceConfiguration(String),
    #[error("the device was lost: {0}")]
    Lost(String),
}

#[derive(Clone, Copy, Debug)]
pub struct GpuOptions {
    /// Backends that may be used. The order of preference is fixed.
    pub backends: wgpu::Backends,
    /// Features to enable if the adapter has them. Those for compressed textures always are.
    pub optional_features: wgpu::Features,
    /// Features to leave out in any case, for example to try an application without compressed textures.
    pub disabled_features: wgpu::Features,
    /// Which GPU to prefer if there are several. Like PixiJS, the default leaves it to the system.
    pub power_preference: wgpu::PowerPreference,
    /// Whether to drop WebGL2 calls that change nothing, of which wgpu makes many. Only turn this off to find out
    /// whether it makes a difference, or if the application uses the WebGL2 context of the renderer itself. Its own
    /// calls can be held back or lost without an error otherwise. It has no effect on [`Screen::Surface`].
    pub filter_webgl_calls: bool,
}

impl Default for GpuOptions {
    fn default() -> Self {
        Self {
            backends: wgpu::Backends::all(),
            optional_features: wgpu::Features::empty(),
            disabled_features: wgpu::Features::empty(),
            power_preference: wgpu::PowerPreference::None,
            filter_webgl_calls: true,
        }
    }
}

/// The features that compressed textures need. They are enabled wherever they exist.
const COMPRESSIONS: [(TextureCompression, wgpu::Features); 3] = [
    (
        TextureCompression::Bc,
        wgpu::Features::TEXTURE_COMPRESSION_BC,
    ),
    (
        TextureCompression::Etc2,
        wgpu::Features::TEXTURE_COMPRESSION_ETC2,
    ),
    (
        TextureCompression::Astc,
        wgpu::Features::TEXTURE_COMPRESSION_ASTC,
    ),
];

/// How long to wait for the GPU after an error, to learn whether the device is lost.
const LOSS_TIMEOUT: Duration = Duration::from_secs(1);

/// How many errors are kept until someone asks for them.
const KEPT_ERRORS: usize = 16;

#[derive(Debug, Default)]
struct Errors {
    messages: Vec<String>,
    /// How many did not fit into `messages`.
    omitted: usize,
}

/// Shared with callbacks of wgpu, which demands `Send` on desktop.
#[derive(Debug, Default)]
struct Condition {
    errors: Mutex<Errors>,
    /// How many errors there were, including those in error scopes.
    failures: AtomicU32,
    lost: Mutex<Option<String>>,
    /// Who wants to know when it is lost.
    wakers: Mutex<Vec<Waker>>,
}

impl Condition {
    fn lose(&self, reason: impl FnOnce() -> String) {
        lock(&self.lost).get_or_insert_with(reason);
        let wakers = std::mem::take(&mut *lock(&self.wakers));
        for waker in wakers {
            waker.wake();
        }
    }

    fn fail(&self) {
        self.failures.fetch_add(1, Ordering::Relaxed);
    }
}

/// Whether the GPU accepted some commands, which browsers only tell later.
#[derive(Clone)]
pub(crate) struct Outcome(Rc<OnceCell<Option<wgpu::Error>>>);

impl Outcome {
    pub fn get(&self) -> Poll<Result<(), RenderError>> {
        match self.0.get() {
            Some(None) => Poll::Ready(Ok(())),
            Some(Some(error)) => Poll::Ready(Err(RenderError::Gpu(error.to_string()))),
            None => Poll::Pending,
        }
    }
}

struct Inner {
    instance: wgpu::Instance,
    adapter: wgpu::Adapter,
    backend: wgpu::Backend,
    device: wgpu::Device,
    queue: wgpu::Queue,
    limits: wgpu::Limits,
    features: wgpu::Features,
    skipped: Vec<String>,
    condition: Arc<Condition>,
    #[cfg(all(target_arch = "wasm32", feature = "webgl"))]
    context: Option<webgl::Context>,
    /// Only there while passes are timed.
    timing: RefCell<Option<Timing>>,
    /// Counts all passes, but not in browsers.
    begun_passes: Cell<u32>,
    /// How many [`User`]s were not destroyed yet.
    users: Cell<usize>,
}

/// A renderer that uses the device.
struct User {
    inner: Rc<Inner>,
    destroyed: Cell<bool>,
}

impl User {
    fn new(inner: Rc<Inner>) -> Self {
        inner.users.set(inner.users.get() + 1);
        Self {
            inner,
            destroyed: Cell::new(false),
        }
    }
}

impl Deref for User {
    type Target = Inner;

    fn deref(&self) -> &Inner {
        &self.inner
    }
}

/// A device together with what was learned while opening it. Clones share it, and all of them are destroyed together.
#[derive(Clone)]
pub struct Gpu(Rc<User>);

const CANDIDATES: &[wgpu::Backends] = if cfg!(target_arch = "wasm32") {
    &[wgpu::Backends::BROWSER_WEBGPU, wgpu::Backends::GL]
} else {
    &[wgpu::Backends::all()]
};

type Opened = (Inner, Option<wgpu::Surface<'static>>);

impl Gpu {
    /// Opens the first backend that yields a device.
    ///
    /// On the web every failure of WebGPU leads to WebGL2: a missing `navigator.gpu`, no adapter, and
    /// an adapter that refuses to create a device.
    ///
    /// Fails with WebGL2 if the context of the canvas is lost. If an earlier [`Gpu`] was destroyed, its context is
    /// restored first. Otherwise wait for the event `webglcontextrestored` before trying again, or use another canvas.
    pub async fn open(
        options: &GpuOptions,
        screen: Option<&Screen<'_>>,
    ) -> Result<(Self, Option<wgpu::Surface<'static>>), GpuError> {
        Self::open_after(options, screen, Vec::new()).await
    }

    /// Like [`Gpu::open`], with the backends that were `skipped` before.
    pub(crate) async fn open_after(
        options: &GpuOptions,
        screen: Option<&Screen<'_>>,
        mut skipped: Vec<String>,
    ) -> Result<(Self, Option<wgpu::Surface<'static>>), GpuError> {
        let allowed = options.backends & wgpu::Instance::enabled_backend_features();
        for candidate in CANDIDATES {
            let backends = *candidate & allowed;
            if backends.is_empty() {
                continue;
            }
            match open_backend(backends, options, screen).await {
                Ok((mut inner, surface)) => {
                    inner.skipped = skipped;
                    return Ok((Self(Rc::new(User::new(Rc::new(inner)))), surface));
                }
                Err(error) => {
                    log::warn!("{backends:?} is not usable: {error}");
                    skipped.push(format!("{backends:?}: {error}"));
                }
            }
        }
        Err(GpuError::NoBackend(skipped))
    }

    /// The same device for another renderer. It exists until both are destroyed, and both notice when it is lost.
    /// Errors that wgpu reports late can reach the wrong one.
    ///
    /// Fails if the device cannot be used any more, and with WebGL2, which can only draw into its first canvas, if there
    /// is a `screen`.
    pub fn share(
        &self,
        screen: Option<&Screen<'_>>,
    ) -> Result<(Self, Option<wgpu::Surface<'static>>), GpuError> {
        if let Err(error) = self.check() {
            return Err(GpuError::Lost(error.to_string()));
        }
        if self.is_webgl2() && screen.is_some() {
            let reason = "WebGL2 cannot draw into a second canvas";
            return Err(GpuError::NoBackend(vec![reason.to_owned()]));
        }
        let surface = screen.map(|screen| create_surface(&self.0.instance, screen));
        let surface = surface.transpose();
        let surface = surface.map_err(|error| GpuError::SurfaceConfiguration(error.to_string()))?;
        Ok((Self(Rc::new(User::new(Rc::clone(&self.0.inner)))), surface))
    }

    /// For creating resources to share with the renderer. Buffers and textures of the renderer itself are created
    /// through [`GpuResources`](crate::registry::GpuResources).
    pub fn device(&self) -> &wgpu::Device {
        &self.0.device
    }

    pub fn queue(&self) -> &wgpu::Queue {
        &self.0.queue
    }

    /// [`wgpu::Queue::submit`]. With WebGL2, this is faster than submitting to the queue if there are several passes.
    pub fn submit(
        &self,
        commands: impl IntoIterator<Item = wgpu::CommandBuffer>,
    ) -> Option<wgpu::SubmissionIndex> {
        let submit = || self.0.queue.submit(commands);
        #[cfg(all(target_arch = "wasm32", feature = "webgl"))]
        if let Some(context) = &self.0.context {
            return context.submitting(submit);
        }
        submit()
    }

    pub fn adapter(&self) -> &wgpu::Adapter {
        &self.0.adapter
    }

    /// The limits the device was created with. Asking the device copies them every time.
    pub fn limits(&self) -> &wgpu::Limits {
        &self.0.limits
    }

    pub fn features(&self) -> wgpu::Features {
        self.0.features
    }

    /// Whether this is a browser without WebGPU, which has some gaps that wgpu does not mention.
    pub(crate) fn is_webgl2(&self) -> bool {
        cfg!(target_arch = "wasm32") && self.is_gl()
    }

    pub(crate) fn is_gl(&self) -> bool {
        self.0.backend == wgpu::Backend::Gl
    }

    /// Longest side of a texture in pixels.
    pub fn max_texture_size(&self) -> u32 {
        self.0.limits.max_texture_dimension_2d
    }

    /// Why the backends that are preferred over this one were not used.
    pub fn skipped_backends(&self) -> &[String] {
        &self.0.skipped
    }

    /// What the device actually runs on.
    pub fn info(&self) -> RendererInfo {
        let info = self.0.adapter.get_info();
        let backend = match info.backend {
            wgpu::Backend::Metal => Backend::Metal,
            wgpu::Backend::Vulkan => Backend::Vulkan,
            wgpu::Backend::Dx12 => Backend::Dx12,
            wgpu::Backend::BrowserWebGpu => Backend::WebGpu,
            wgpu::Backend::Gl if cfg!(target_arch = "wasm32") => Backend::WebGl2,
            wgpu::Backend::Gl => Backend::Gl,
            _ => Backend::None,
        };
        let parts = [&info.name, &info.driver, &info.driver_info].map(|part| part.trim());
        let known: Vec<_> = parts.into_iter().filter(|part| !part.is_empty()).collect();
        let mut info = RendererInfo::new(backend, known.join(", "), self.max_texture_size());
        info.skipped.clone_from(&self.0.skipped);
        let compressions = COMPRESSIONS.iter();
        let enabled = compressions.filter(|(_, feature)| self.0.features.contains(*feature));
        info.texture_compressions = enabled.map(|(compression, _)| *compression).collect();
        info
    }

    /// What textures of a format can be used for on this device.
    pub fn format_features(&self, format: wgpu::TextureFormat) -> wgpu::TextureFormatFeatures {
        let adapter = &self.0.adapter;
        if adapter.get_downlevel_capabilities().is_webgpu_compliant() {
            format.guaranteed_format_features(self.0.features)
        } else {
            adapter.get_texture_format_features(format)
        }
    }

    /// Returns and clears the errors wgpu reported outside of an error scope. Only the first ones are kept.
    pub fn take_errors(&self) -> Vec<String> {
        let errors = std::mem::take(&mut *lock(&self.0.condition.errors));
        let mut messages = errors.messages;
        if errors.omitted > 0 {
            messages.push(format!("{} more errors", errors.omitted));
        }
        messages
    }

    /// Why the device was lost, or `None` if it works. A lost device never works again, even if the
    /// browser restores the WebGL2 context.
    pub fn lost_reason(&self) -> Option<String> {
        #[cfg(all(target_arch = "wasm32", feature = "webgl"))]
        if self.0.context.as_ref().is_some_and(webgl::Context::is_lost) {
            self.0.condition.lose(|| webgl::LOST.to_owned());
        }
        lock(&self.0.condition.lost).clone()
    }

    /// Wakes `waker` once as soon as the device is lost, which can be at once. On the desktop, wgpu only notices a loss
    /// while something is drawn.
    pub fn watch(&self, waker: &Waker) {
        {
            let mut wakers = lock(&self.0.condition.wakers);
            if !wakers.iter().any(|other| other.will_wake(waker)) {
                wakers.push(waker.clone());
            }
        }
        if let Some(reason) = self.lost_reason() {
            self.0.condition.lose(|| reason);
        }
    }

    /// The backend as `GpuOptions` has it.
    pub(crate) fn backends(&self) -> wgpu::Backends {
        self.0.backend.into()
    }

    pub fn is_destroyed(&self) -> bool {
        self.0.destroyed.get()
    }

    /// Whether the device can still be used.
    pub fn check(&self) -> Result<(), RenderError> {
        if self.is_destroyed() {
            return Err(RenderError::Destroyed);
        }
        self.lost_reason()
            .map_or(Ok(()), |reason| Err(RenderError::Lost(reason)))
    }

    /// [`Gpu::check`], and an error if wgpu reported any since the last call. Browsers report them late.
    pub fn check_errors(&self) -> Result<(), RenderError> {
        self.check()?;
        let errors = self.take_errors();
        if errors.is_empty() {
            return Ok(());
        }
        Err(self.explain(RenderError::Gpu(errors.join("; "))))
    }

    /// Returns the loss of the device if that is why there was an error. wgpu only reports it once the GPU has nothing
    /// left to do. Browsers do not wait for that.
    pub(crate) fn explain(&self, error: RenderError) -> RenderError {
        _ = self.0.device.poll(wgpu::PollType::Wait {
            submission_index: None,
            timeout: Some(LOSS_TIMEOUT),
        });
        self.check().err().unwrap_or(error)
    }

    /// Releases the device, and with WebGL2 the context of the canvas, unless another renderer
    /// [shares](Self::share) it. In contrast to `wgpu::Device::destroy`, which reports the loss at some later point,
    /// this is noticed at once.
    pub fn destroy(&self) {
        self.0.destroy();
    }

    /// Configures `surface`. Without a `format`, it gets one that stores sRGB-encoded values without converting them,
    /// because blending happens on encoded values.
    pub fn configure_surface(
        &self,
        surface: &wgpu::Surface<'_>,
        format: Option<wgpu::TextureFormat>,
        width: u32,
        height: u32,
    ) -> Result<wgpu::SurfaceConfiguration, GpuError> {
        let max = self.max_texture_size();
        if !(1..=max).contains(&width) || !(1..=max).contains(&height) {
            return Err(GpuError::SurfaceSize { width, height, max });
        }
        let lost = || self.lost_reason().map(GpuError::Lost);
        if let Some(error) = lost() {
            return Err(error);
        }
        let capabilities = surface.get_capabilities(&self.0.adapter);
        let format = capabilities
            .formats
            .iter()
            .copied()
            .find(|candidate| match format {
                Some(format) => format == *candidate,
                None => matches!(
                    candidate,
                    wgpu::TextureFormat::Rgba8Unorm | wgpu::TextureFormat::Bgra8Unorm
                ),
            })
            .ok_or(GpuError::SurfaceFormat(format))?;
        let premultiplied = wgpu::CompositeAlphaMode::PreMultiplied;
        let configuration = wgpu::SurfaceConfiguration {
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | (capabilities.usages & wgpu::TextureUsages::COPY_SRC),
            // WebGL2 lists only `Opaque`, yet its canvas is composited with premultiplied alpha.
            alpha_mode: if capabilities.alpha_modes.contains(&premultiplied) {
                premultiplied
            } else {
                wgpu::CompositeAlphaMode::Auto
            },
            ..surface
                .get_default_config(&self.0.adapter, width, height)
                .ok_or(GpuError::SurfaceFormat(None))?
        };
        // If a surface was never configured successfully, wgpu panics as soon as it is asked for a
        // texture, so other failures are returned as errors too.
        let known_errors = self.error_count();
        surface.configure(&self.0.device, &configuration);
        // Whoever destroyed the device directly is only noticed here, and wgpu drops the error of `configure`.
        _ = self.0.device.poll(wgpu::PollType::Poll);
        if let Some(error) = lost() {
            return Err(error);
        }
        if self.error_count() > known_errors {
            let errors = self.take_errors();
            return Err(GpuError::SurfaceConfiguration(errors.join("; ")));
        }
        Ok(configuration)
    }

    /// Changes with every error. Whoever relies on earlier commands has to submit them again then.
    pub(crate) fn failures(&self) -> u32 {
        self.0.condition.failures.load(Ordering::Relaxed)
    }

    /// Ends an error scope. An error in it counts even if nobody asks for the outcome.
    pub(crate) fn end_scope(&self, scope: wgpu::ErrorScopeGuard) -> Outcome {
        let outcome = Rc::new(OnceCell::new());
        let settle = {
            let (outcome, condition) = (Rc::clone(&outcome), Arc::clone(&self.0.condition));
            move |error: Option<wgpu::Error>| {
                if error.is_some() {
                    condition.fail();
                }
                _ = outcome.set(error);
            }
        };
        let mut context = Context::from_waker(Waker::noop());
        // Everywhere else, the answer is there at once.
        #[cfg(target_arch = "wasm32")]
        {
            let mut answer = Box::pin(scope.pop());
            match answer.as_mut().poll(&mut context) {
                Poll::Ready(error) => settle(error),
                Poll::Pending => {
                    wasm_bindgen_futures::spawn_local(async move { settle(answer.await) });
                }
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Poll::Ready(error) = std::pin::pin!(scope.pop()).poll(&mut context) {
            settle(error);
        }
        Outcome(outcome)
    }

    fn error_count(&self) -> usize {
        let errors = lock(&self.0.condition.errors);
        errors.messages.len() + errors.omitted
    }
}

impl Inner {
    fn release(&self, reason: &str) {
        self.condition.lose(|| reason.to_owned());
        self.device.destroy();
        #[cfg(all(target_arch = "wasm32", feature = "webgl"))]
        if let Some(context) = &self.context {
            context.release();
        }
    }
}

impl User {
    fn destroy(&self) {
        if self.destroyed.replace(true) {
            return;
        }
        let users = self.inner.users.get() - 1;
        self.inner.users.set(users);
        if users == 0 {
            self.inner.release("it was destroyed");
        }
    }
}

impl Drop for User {
    fn drop(&mut self) {
        self.destroy();
    }
}

impl Drop for Inner {
    fn drop(&mut self) {
        self.release("nobody uses it any more");
    }
}

async fn open_backend(
    backends: wgpu::Backends,
    options: &GpuOptions,
    screen: Option<&Screen<'_>>,
) -> Result<Opened, Box<dyn std::error::Error>> {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends,
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    });

    #[cfg(all(target_arch = "wasm32", feature = "webgl"))]
    if backends == wgpu::Backends::GL {
        // The adapter can only be found through a surface, so there is a canvas even if nobody wants to see it.
        let own;
        let screen = match screen {
            Some(screen) => screen,
            None => {
                let canvas = web_sys::OffscreenCanvas::new(1, 1);
                own = Screen::OffscreenCanvas(canvas.map_err(|_| "there is no OffscreenCanvas")?);
                &own
            }
        };
        let claim = webgl::Claim::new(screen, options.filter_webgl_calls).await?;
        let surface = create_surface(&instance, screen)?;
        let mut inner = request_device(&instance, options, Some(&surface)).await?;
        inner.context = claim.map(|claim| claim.watch(&inner.condition));
        return Ok((inner, Some(surface)));
    }

    // A canvas is bound to the type of its first context for good, so WebGPU must have a device
    // before it touches the canvas; otherwise WebGL2 could not use it any more.
    if backends == wgpu::Backends::BROWSER_WEBGPU {
        let inner = request_device(&instance, options, None).await?;
        // An error drops the device.
        let surface = screen.map(|screen| create_surface(&instance, screen));
        return Ok((inner, surface.transpose()?));
    }

    let surface = screen.map(|screen| create_surface(&instance, screen));
    let surface = surface.transpose()?;
    let inner = request_device(&instance, options, surface.as_ref()).await?;
    Ok((inner, surface))
}

fn create_surface(
    instance: &wgpu::Instance,
    screen: &Screen<'_>,
) -> Result<wgpu::Surface<'static>, wgpu::CreateSurfaceError> {
    match screen {
        #[cfg(target_arch = "wasm32")]
        Screen::Canvas(canvas) => {
            instance.create_surface(wgpu::SurfaceTarget::Canvas(canvas.clone()))
        }
        #[cfg(target_arch = "wasm32")]
        Screen::OffscreenCanvas(canvas) => {
            instance.create_surface(wgpu::SurfaceTarget::OffscreenCanvas(canvas.clone()))
        }
        Screen::Surface(create) => create(instance),
    }
}

async fn request_device(
    instance: &wgpu::Instance,
    options: &GpuOptions,
    surface: Option<&wgpu::Surface<'static>>,
) -> Result<Inner, Box<dyn std::error::Error>> {
    let adapter = instance
        .request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: options.power_preference,
            compatible_surface: surface,
            ..Default::default()
        })
        .await?;
    // Without the feature, float textures cannot be drawn by the batcher.
    let wanted = options.optional_features | wgpu::Features::FLOAT32_FILTERABLE;
    let wanted = COMPRESSIONS
        .iter()
        .fold(wanted, |wanted, (_, feature)| wanted | *feature);
    let features = (wanted - options.disabled_features) & adapter.features();
    let available = adapter.limits();
    let limits = wgpu::Limits {
        max_buffer_size: available.max_buffer_size,
        ..wgpu::Limits::downlevel_webgl2_defaults().using_resolution(available)
    };
    let (device, queue) = adapter
        .request_device(&wgpu::DeviceDescriptor {
            label: Some("rpixi"),
            required_features: features,
            required_limits: limits.clone(),
            ..Default::default()
        })
        .await?;

    let condition = Arc::new(Condition::default());
    // Without a handler wgpu panics on the first validation error.
    device.on_uncaptured_error(Arc::new({
        let condition = Arc::clone(&condition);
        move |error: wgpu::Error| {
            condition.fail();
            let mut errors = lock(&condition.errors);
            if errors.messages.len() < KEPT_ERRORS {
                log::error!("{error}");
                errors.messages.push(error.to_string());
            } else {
                errors.omitted += 1;
            }
        }
    }));
    device.set_device_lost_callback({
        let condition = Arc::clone(&condition);
        move |reason, message| {
            condition.lose(|| {
                log::warn!("device lost ({reason:?}): {message}");
                format!("{reason:?}: {message}")
            });
        }
    });
    Ok(Inner {
        instance: instance.clone(),
        backend: adapter.get_info().backend,
        adapter,
        device,
        queue,
        limits,
        features,
        skipped: Vec::new(),
        condition,
        #[cfg(all(target_arch = "wasm32", feature = "webgl"))]
        context: None,
        timing: RefCell::default(),
        begun_passes: Cell::new(0),
        users: Cell::new(0),
    })
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

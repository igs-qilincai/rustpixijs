//! Backend selection and device creation.

use std::sync::{Arc, Mutex, PoisonError};

use crate::texture::{TextureError, check_size};

/// Creates the surface to present to. It may run once per backend that is tried.
pub type CreateSurface<'a> =
    dyn Fn(&wgpu::Instance) -> Result<wgpu::Surface<'static>, wgpu::CreateSurfaceError> + 'a;

#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum GpuError {
    #[error("no usable GPU backend: {}", .0.join("; "))]
    NoBackend(Vec<String>),
    #[error("the surface does not support any 8-bit unorm format")]
    SurfaceFormat,
    #[error("invalid surface: {0}")]
    SurfaceSize(TextureError),
    #[error("the surface could not be configured: {0}")]
    SurfaceConfiguration(String),
    #[error("the device was lost: {0}")]
    Lost(String),
}

#[derive(Clone, Copy, Debug)]
pub struct GpuOptions {
    /// Backends that may be used. The order of preference is fixed.
    pub backends: wgpu::Backends,
    /// Features to enable if the adapter has them.
    pub optional_features: wgpu::Features,
}

impl Default for GpuOptions {
    fn default() -> Self {
        Self {
            backends: wgpu::Backends::all(),
            optional_features: wgpu::Features::empty(),
        }
    }
}

/// A device together with what was learned while opening it.
pub struct Gpu {
    pub adapter: wgpu::Adapter,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    skipped: Vec<String>,
    errors: Arc<Mutex<Vec<String>>>,
    lost: Arc<Mutex<Option<String>>>,
}

const CANDIDATES: &[wgpu::Backends] = if cfg!(target_arch = "wasm32") {
    &[wgpu::Backends::BROWSER_WEBGPU, wgpu::Backends::GL]
} else {
    &[wgpu::Backends::all()]
};

impl Gpu {
    /// Opens the first backend that yields a device.
    ///
    /// On the web every failure of WebGPU leads to WebGL2: a missing `navigator.gpu`, no adapter, and
    /// an adapter that refuses to create a device. WebGL2 needs `create_surface` even for offscreen
    /// rendering.
    pub async fn open(
        options: &GpuOptions,
        create_surface: Option<&CreateSurface<'_>>,
    ) -> Result<(Self, Option<wgpu::Surface<'static>>), GpuError> {
        let allowed = options.backends & wgpu::Instance::enabled_backend_features();
        let mut skipped = Vec::new();
        for candidate in CANDIDATES {
            let backends = *candidate & allowed;
            if backends.is_empty() {
                continue;
            }
            match Self::open_backend(backends, options, create_surface).await {
                Ok((mut gpu, surface)) => {
                    gpu.skipped = skipped;
                    return Ok((gpu, surface));
                }
                Err(error) => {
                    log::warn!("{backends:?} is not usable: {error}");
                    skipped.push(format!("{backends:?}: {error}"));
                }
            }
        }
        Err(GpuError::NoBackend(skipped))
    }

    async fn open_backend(
        backends: wgpu::Backends,
        options: &GpuOptions,
        create_surface: Option<&CreateSurface<'_>>,
    ) -> Result<(Self, Option<wgpu::Surface<'static>>), Box<dyn std::error::Error>> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends,
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        let create_surface = || create_surface.map(|create| create(&instance)).transpose();

        // A canvas is bound to the type of its first context for good, so WebGPU must have a device
        // before it touches the canvas; otherwise WebGL2 could not use it any more. The WebGL2
        // adapter, on the other hand, can only be found through a surface.
        let surface_last = backends == wgpu::Backends::BROWSER_WEBGPU;
        let mut surface = if surface_last {
            None
        } else {
            create_surface()?
        };

        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: surface.as_ref(),
                ..Default::default()
            })
            .await?;
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: Some("rpixi"),
                required_features: options.optional_features & adapter.features(),
                required_limits: wgpu::Limits::downlevel_webgl2_defaults()
                    .using_resolution(adapter.limits()),
                ..Default::default()
            })
            .await?;
        if surface_last {
            surface = create_surface().inspect_err(|_| device.destroy())?;
        }

        // Without a handler wgpu panics on the first validation error.
        let errors = Arc::new(Mutex::new(Vec::new()));
        device.on_uncaptured_error(Arc::new({
            let errors = Arc::clone(&errors);
            move |error: wgpu::Error| {
                log::error!("{error}");
                lock(&errors).push(error.to_string());
            }
        }));
        let lost = Arc::new(Mutex::new(None));
        device.set_device_lost_callback({
            let lost = Arc::clone(&lost);
            move |reason, message| {
                log::warn!("device lost ({reason:?}): {message}");
                lock(&lost).get_or_insert_with(|| format!("{reason:?}: {message}"));
            }
        });
        watch_webgl_context(&device, &lost);

        let gpu = Self {
            adapter,
            device,
            queue,
            skipped: Vec::new(),
            errors,
            lost,
        };
        Ok((gpu, surface))
    }

    /// Why the backends that are preferred over this one were not used.
    pub fn skipped_backends(&self) -> &[String] {
        &self.skipped
    }

    /// Returns and clears the errors wgpu reported outside of an error scope.
    pub fn take_errors(&self) -> Vec<String> {
        std::mem::take(&mut lock(&self.errors))
    }

    /// Why the device was lost, or `None` if it works. A lost device never works again, even if the
    /// browser restores the WebGL2 context.
    pub fn lost_reason(&self) -> Option<String> {
        let mut lost = lock(&self.lost);
        if lost.is_none() && webgl_context_lost(&self.device) {
            *lost = Some(WEBGL_CONTEXT_LOST.to_owned());
        }
        lost.clone()
    }

    /// Releases the device. Unlike `wgpu::Device::destroy`, which reports the loss at some later
    /// point, this makes the functions of this crate notice it at once.
    pub fn destroy(&self) {
        lock(&self.lost).get_or_insert_with(|| "it was destroyed".to_owned());
        self.device.destroy();
    }

    /// Configures `surface` with a format that stores sRGB-encoded values without converting them,
    /// because blending happens on encoded values.
    pub fn configure_surface(
        &self,
        surface: &wgpu::Surface<'_>,
        width: u32,
        height: u32,
    ) -> Result<wgpu::SurfaceConfiguration, GpuError> {
        check_size(self, width, height).map_err(GpuError::SurfaceSize)?;
        let capabilities = surface.get_capabilities(&self.adapter);
        let format = capabilities
            .formats
            .iter()
            .copied()
            .find(|format| {
                matches!(
                    format,
                    wgpu::TextureFormat::Rgba8Unorm | wgpu::TextureFormat::Bgra8Unorm
                )
            })
            .ok_or(GpuError::SurfaceFormat)?;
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
                .get_default_config(&self.adapter, width, height)
                .ok_or(GpuError::SurfaceFormat)?
        };
        // If a surface was never configured successfully, wgpu panics as soon as it is asked for a
        // texture, so other failures are returned as errors too. That requires `Gpu::destroy`: after a
        // direct `device.destroy()` wgpu drops the error. W2 (b) should make `device` private.
        let known_errors = lock(&self.errors).len();
        surface.configure(&self.device, &configuration);
        if let Some(reason) = self.lost_reason() {
            return Err(GpuError::Lost(reason));
        }
        let mut errors = lock(&self.errors);
        if errors.len() > known_errors {
            let new_errors = errors.split_off(known_errors);
            return Err(GpuError::SurfaceConfiguration(new_errors.join("; ")));
        }
        Ok(configuration)
    }
}

const WEBGL_CONTEXT_LOST: &str = "the WebGL2 context was lost";

/// wgpu does not report the loss of a WebGL2 context. The event of its canvas arrives late but, unlike
/// [`webgl_context_lost`], also reveals a context that has been restored in the meantime.
#[cfg(all(target_arch = "wasm32", feature = "webgl"))]
fn watch_webgl_context(device: &wgpu::Device, lost: &Arc<Mutex<Option<String>>>) {
    use wasm_bindgen::{JsCast, JsValue, closure::Closure};

    // SAFETY: the device is only queried, not destroyed.
    let device = unsafe { device.as_hal::<wgpu::hal::api::Gles>() };
    let Some(canvas) = device.and_then(|device| device.context().webgl2_context.canvas()) else {
        return;
    };
    let add_listener = js_sys::Reflect::get(&canvas, &JsValue::from_str("addEventListener"))
        .and_then(|value| value.dyn_into::<js_sys::Function>());
    let lost = Arc::clone(lost);
    let listener = Closure::<dyn Fn()>::new(move || {
        lock(&lost).get_or_insert_with(|| WEBGL_CONTEXT_LOST.to_owned());
    });
    let event = JsValue::from_str("webglcontextlost");
    if let Err(error) =
        add_listener.and_then(|add| add.call2(&canvas, &event, &listener.into_js_value()))
    {
        log::warn!("cannot listen for the loss of the WebGL2 context: {error:?}");
    }
}

#[cfg(not(all(target_arch = "wasm32", feature = "webgl")))]
fn watch_webgl_context(_: &wgpu::Device, _: &Arc<Mutex<Option<String>>>) {}

#[cfg(all(target_arch = "wasm32", feature = "webgl"))]
fn webgl_context_lost(device: &wgpu::Device) -> bool {
    // SAFETY: the device is only queried, not destroyed.
    let device = unsafe { device.as_hal::<wgpu::hal::api::Gles>() };
    device.is_some_and(|device| device.context().webgl2_context.is_context_lost())
}

#[cfg(not(all(target_arch = "wasm32", feature = "webgl")))]
fn webgl_context_lost(_: &wgpu::Device) -> bool {
    false
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

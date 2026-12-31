//! Backend selection and device creation.

use std::sync::{Arc, Mutex, PoisonError};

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
    #[error("a surface must be at least 1x1, got {0}x{1}")]
    SurfaceSize(u32, u32),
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
            surface = create_surface()?;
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
                *lock(&lost) = Some(format!("{reason:?}: {message}"));
            }
        });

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

    /// The reason wgpu gave for losing the device. The WebGL2 backend never reports a loss.
    pub fn lost_reason(&self) -> Option<String> {
        lock(&self.lost).clone()
    }

    /// Configures `surface` with a format that stores sRGB-encoded values without converting them,
    /// because blending happens on encoded values.
    pub fn configure_surface(
        &self,
        surface: &wgpu::Surface<'_>,
        width: u32,
        height: u32,
    ) -> Result<wgpu::SurfaceConfiguration, GpuError> {
        if width == 0 || height == 0 {
            return Err(GpuError::SurfaceSize(width, height));
        }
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
        surface.configure(&self.device, &configuration);
        Ok(configuration)
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

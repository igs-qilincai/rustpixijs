//! Interface to the page that drives the spike in a browser.

use js_sys::{Object, Reflect};
use rpixi_render::batch::SpriteRenderer;
use rpixi_render::gpu::{Gpu, GpuOptions};
use rpixi_render::wgpu;
use wasm_bindgen::prelude::*;
use web_sys::HtmlCanvasElement;

use crate::run::{Error, LoadedScene, check_surface_sizes, describe, time_passes};
use crate::scene;

pub fn init() {
    console_error_panic_hook::set_once();
    // Fails only if a logger is already set.
    _ = console_log::init_with_level(log::Level::Warn);
}

/// The device and the canvas it presents to.
#[wasm_bindgen]
pub struct Spike {
    gpu: Gpu,
    surface: wgpu::Surface<'static>,
}

#[wasm_bindgen]
impl Spike {
    /// `backend` is `webgpu`, `webgl`, or `auto` to use WebGL2 only if WebGPU does not work.
    pub async fn create(canvas: HtmlCanvasElement, backend: String) -> Result<Spike, JsError> {
        let backends = match backend.as_str() {
            "webgpu" => wgpu::Backends::BROWSER_WEBGPU,
            "webgl" => wgpu::Backends::GL,
            "auto" => wgpu::Backends::all(),
            _ => return Err(JsError::new("unknown backend")),
        };
        let options = GpuOptions {
            backends,
            optional_features: wgpu::Features::TIMESTAMP_QUERY,
        };
        let create_surface = |instance: &wgpu::Instance| {
            instance.create_surface(wgpu::SurfaceTarget::Canvas(canvas.clone()))
        };
        let (gpu, surface) = Gpu::open(&options, Some(&create_surface)).await?;
        let surface = surface.ok_or_else(|| JsError::new("no surface was created"))?;
        Ok(Self { gpu, surface })
    }

    pub fn info(&self) -> Object {
        object(describe(&self.gpu))
    }

    /// Renders offscreen. The result has `pixels` as tightly packed RGBA8.
    pub async fn capture(&self, scene: String) -> Result<Object, JsError> {
        let capture = LoadedScene::new(&self.gpu, &scene)
            .map_err(to_js)?
            .capture(&self.gpu)
            .await
            .map_err(to_js)?;
        let result = object([
            ("scene", scene),
            ("width", capture.pixels.width.to_string()),
            ("height", capture.pixels.height.to_string()),
            ("drawCalls", capture.stats.draw_calls.to_string()),
            ("problems", capture.problems.join(" | ")),
        ]);
        let pixels = js_sys::Uint8Array::from(capture.pixels.data.as_slice());
        _ = Reflect::set(&result, &"pixels".into(), &pixels);
        Ok(result)
    }

    /// Draws a scene to the canvas and returns the format of the canvas.
    pub fn present(&self, scene: &str) -> Result<String, JsError> {
        let scene = LoadedScene::new(&self.gpu, scene).map_err(to_js)?;
        let (width, height) = (scene.scene.width, scene.scene.height);
        let configuration = self.gpu.configure_surface(&self.surface, width, height)?;
        let renderer = SpriteRenderer::new(&self.gpu, configuration.format)?;
        let frame = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(frame)
            | wgpu::CurrentSurfaceTexture::Suboptimal(frame) => frame,
            other => return Err(JsError::new(&format!("no surface texture: {other:?}"))),
        };
        let view = frame.texture.create_view(&Default::default());
        scene.draw(&self.gpu, &renderer, &view, None)?;
        self.gpu.queue.present(frame);
        Ok(format!("{:?}", configuration.format))
    }

    /// Has to be called before the first `present`.
    #[wasm_bindgen(js_name = checkSurfaceSizes)]
    pub fn check_surface_sizes(&self) -> Vec<String> {
        check_surface_sizes(&self.gpu, &self.surface)
    }

    #[wasm_bindgen(js_name = timePasses)]
    pub async fn time_passes(&self) -> Result<Vec<f64>, JsError> {
        time_passes(&self.gpu).await.map_err(to_js)
    }

    #[wasm_bindgen(js_name = takeErrors)]
    pub fn take_errors(&self) -> Vec<String> {
        self.gpu.take_errors()
    }

    #[wasm_bindgen(js_name = lostReason)]
    pub fn lost_reason(&self) -> Option<String> {
        self.gpu.lost_reason()
    }

    pub fn destroy(&self) {
        self.gpu.destroy();
    }
}

#[wasm_bindgen(js_name = sceneNames)]
pub fn scene_names() -> Vec<String> {
    scene::NAMES.map(str::to_owned).to_vec()
}

/// Opens a device the way the wgpu documentation suggests, without the retry of [`Gpu::open`], and
/// returns its backend.
#[wasm_bindgen(js_name = detectWithWgpu)]
pub async fn detect_with_wgpu(canvas: HtmlCanvasElement) -> Result<String, JsError> {
    let instance = wgpu::util::new_instance_with_webgpu_detection(
        wgpu::InstanceDescriptor::new_without_display_handle(),
    )
    .await;
    let surface = instance.create_surface(wgpu::SurfaceTarget::Canvas(canvas))?;
    let adapter = instance
        .request_adapter(&wgpu::RequestAdapterOptions {
            compatible_surface: Some(&surface),
            ..Default::default()
        })
        .await?;
    adapter
        .request_device(&wgpu::DeviceDescriptor {
            required_limits: wgpu::Limits::downlevel_webgl2_defaults(),
            ..Default::default()
        })
        .await?;
    Ok(format!("{:?}", adapter.get_info().backend))
}

fn to_js(error: Error) -> JsError {
    JsError::new(&error.to_string())
}

fn object(fields: impl IntoIterator<Item = (&'static str, String)>) -> Object {
    let object = Object::new();
    for (name, value) in fields {
        // Setting a property of a plain object cannot fail.
        _ = Reflect::set(&object, &name.into(), &value.into());
    }
    object
}

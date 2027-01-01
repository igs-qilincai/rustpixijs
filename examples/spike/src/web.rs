//! Interface to the page that drives the spike in a browser.

use js_sys::{Object, Reflect};
use rpixi_core::interface::Renderer;
use rpixi_render::gpu::{GpuOptions, Screen};
use rpixi_render::{RendererOptions, WgpuRenderer, wgpu};
use wasm_bindgen::prelude::*;
use web_sys::HtmlCanvasElement;

use crate::bench::{Bench, CASES};
use crate::live::{Change, Live, Options};
use crate::run::{Error, LoadedScene, check_screen_sizes, describe};
use crate::scene;

pub fn init() {
    console_error_panic_hook::set_once();
    // Fails only if a logger is already set.
    _ = console_log::init_with_level(log::Level::Warn);
}

/// A renderer and the canvas it presents to.
#[wasm_bindgen]
pub struct Spike {
    renderer: WgpuRenderer,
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
        let renderer = WgpuRenderer::new(RendererOptions {
            screen: Some(Screen::Canvas(canvas)),
            gpu: GpuOptions {
                backends,
                ..GpuOptions::default()
            },
            ..RendererOptions::default()
        })
        .await?;
        Ok(Self { renderer })
    }

    pub fn info(&self) -> Object {
        object(describe(self.renderer.gpu()))
    }

    /// Renders offscreen. The result has `pixels` as tightly packed RGBA8.
    pub async fn capture(&mut self, scene: String) -> Result<Object, JsError> {
        let capture = LoadedScene::new(&scene)
            .map_err(to_js)?
            .capture(&mut self.renderer)
            .await
            .map_err(to_js)?;
        let result = object([
            ("scene", scene),
            ("width", capture.image.width.to_string()),
            ("height", capture.image.height.to_string()),
            ("drawCalls", capture.draw_calls.to_string()),
            ("problems", capture.problems.join(" | ")),
        ]);
        let pixels = js_sys::Uint8Array::from(capture.image.pixels.as_slice());
        _ = Reflect::set(&result, &"pixels".into(), &pixels);
        Ok(result)
    }

    /// Draws a scene to the canvas.
    pub fn present(&mut self, scene: &str) -> Result<(), JsError> {
        let mut scene = LoadedScene::new(scene).map_err(to_js)?;
        Ok(scene.draw(&mut self.renderer)?)
    }

    #[wasm_bindgen(js_name = checkSurfaceSizes)]
    pub fn check_surface_sizes(&mut self) -> Vec<String> {
        check_screen_sizes(&mut self.renderer)
    }

    #[wasm_bindgen(js_name = takeErrors)]
    pub fn take_errors(&self) -> Vec<String> {
        self.renderer.gpu().take_errors()
    }

    #[wasm_bindgen(js_name = lostReason)]
    pub fn lost_reason(&self) -> Option<String> {
        self.renderer.gpu().lost_reason()
    }

    pub fn destroy(&mut self) {
        self.renderer.destroy();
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

/// One case of the benchmark. The page measures the time, because the clock has to be precise.
#[wasm_bindgen]
pub struct BenchRun {
    bench: Bench,
}

#[wasm_bindgen]
impl BenchRun {
    pub fn create(case: usize, sprites: usize) -> Result<BenchRun, JsError> {
        let case = CASES
            .get(case)
            .ok_or_else(|| JsError::new("no such case"))?;
        let bench = Bench::new(case, sprites).map_err(to_js)?;
        Ok(Self { bench })
    }

    /// How many sprites the case shows.
    #[wasm_bindgen(getter)]
    pub fn sprites(&self) -> usize {
        self.bench.sprites()
    }

    pub fn change(&mut self) -> Result<(), JsError> {
        self.bench.change().map_err(to_js)
    }

    /// Returns draw calls, writes to buffers, and their size in bytes.
    pub fn render(&mut self, spike: &mut Spike) -> Result<Vec<f64>, JsError> {
        let stats = self.bench.render(&mut spike.renderer).map_err(to_js)?;
        Ok(vec![
            stats.draw_calls.into(),
            stats.buffer_uploads.into(),
            stats.uploaded_bytes as f64,
        ])
    }
}

/// A scene that changes, see `page/compare.js` for the same with PixiJS.
#[wasm_bindgen]
pub struct LiveRun {
    live: Live,
}

#[wasm_bindgen]
impl LiveRun {
    /// `change` is `nothing`, `positions` or `textures`.
    pub fn create(options: Object) -> Result<LiveRun, JsError> {
        let get = |name: &str| Reflect::get(&options, &name.into()).unwrap_or_default();
        let number = |name| get(name).as_f64().map_or(1, |number| number as usize);
        let is = |name| get(name).is_truthy();
        let change = match get("change").as_string().as_deref() {
            Some("nothing") => Change::Nothing,
            Some("positions") => Change::Positions,
            Some("textures") => Change::Textures,
            _ => return Err(JsError::new("unknown change")),
        };
        let blend_run = get("blendRun").as_f64();
        let live = Live::new(Options {
            sprites: number("sprites"),
            textures: number("textures"),
            atlas: is("atlas"),
            change,
            spread: is("spread"),
            sized: is("sized"),
            blend_run: blend_run.map_or(usize::MAX, |run| run as usize),
            groups: number("groups"),
        });
        Ok(Self {
            live: live.map_err(to_js)?,
        })
    }

    pub fn change(&mut self) -> Result<(), JsError> {
        self.live.change().map_err(to_js)
    }

    pub fn update(&mut self) -> Result<(), JsError> {
        self.live.update().map_err(to_js)
    }

    /// Returns the number of draw calls.
    pub fn render(&mut self, spike: &mut Spike) -> Result<u32, JsError> {
        self.live.render(&mut spike.renderer).map_err(to_js)
    }
}

#[wasm_bindgen(js_name = benchCases)]
pub fn bench_cases() -> Vec<String> {
    CASES.iter().map(|case| case.name.to_owned()).collect()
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

//! What `page/rpixi.js` calls. The page measures, because it does the same with PixiJS.

use std::collections::HashMap;

use rpixi::app::{Context, WebApp};
use rpixi_render::batch::MAX_TEXTURES;
use rpixi_render::wgpu;
use wasm_bindgen::prelude::*;
use web_sys::HtmlCanvasElement;

use crate::scene::{Error, Options, Run, app_options, draw_calls, gpu_errors};
use crate::scenes;

pub fn init() {
    console_error_panic_hook::set_once();
    // Fails only if a logger is already set.
    _ = console_log::init_with_level(log::Level::Warn);
}

fn to_js(error: Error) -> JsError {
    JsError::new(&error.to_string())
}

/// The names of the scenes that are written.
#[wasm_bindgen(js_name = writtenScenes)]
pub fn written_scenes() -> Vec<String> {
    let written = scenes::ALL.iter().filter(|(_, create)| create.is_some());
    written.map(|(name, _)| (*name).to_owned()).collect()
}

/// How many textures a draw call can take.
#[wasm_bindgen(js_name = texturesPerBatch)]
pub fn textures_per_batch() -> usize {
    MAX_TEXTURES
}

/// The files of a scene by name.
#[wasm_bindgen]
#[derive(Default)]
pub struct Files(HashMap<String, Vec<u8>>);

#[wasm_bindgen]
impl Files {
    #[wasm_bindgen(constructor)]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add(&mut self, name: String, content: Vec<u8>) {
        self.0.insert(name, content);
    }
}

#[wasm_bindgen]
pub struct Bench {
    app: WebApp,
    run: Run,
}

#[wasm_bindgen]
impl Bench {
    /// `backend` is `webgpu` or `webgl2`, and `options` the JSON of [`Options`].
    pub async fn open(
        canvas: HtmlCanvasElement,
        backend: String,
        options: String,
        files: Files,
    ) -> Result<Bench, JsError> {
        let backends = match backend.as_str() {
            "webgpu" => wgpu::Backends::BROWSER_WEBGPU,
            "webgl2" => wgpu::Backends::GL,
            _ => return Err(JsError::new("unknown backend")),
        };
        let mut options: Options = serde_json::from_str(&options)?;
        options.files = files.0;
        let app = WebApp::open(canvas, app_options(backends), |_| {}).await?;
        let run = app.with(|cx| Run::new(cx, &options));
        let run = run.ok_or_else(ended)?.map_err(to_js)?;
        Ok(Self { app, run })
    }

    #[wasm_bindgen(js_name = scheduledGc)]
    pub fn scheduled_gc(&self) -> bool {
        self.run.scheduled_gc
    }

    pub fn change(&mut self, step: u32) -> Result<(), JsError> {
        let run = &mut self.run;
        let result = self.app.with(|cx| run.change(cx, step));
        result.ok_or_else(ended)?.map_err(to_js)
    }

    pub fn draw(&mut self) -> Result<(), JsError> {
        self.with(Run::draw)?.map_err(to_js)
    }

    /// Since this was last asked, as the renderer counts them.
    #[wasm_bindgen(js_name = drawCalls)]
    pub fn draw_calls(&self) -> Result<Option<u32>, JsError> {
        self.with(|_, cx| draw_calls(cx))
    }

    /// The picture as RGBA8.
    pub async fn read(&self) -> Result<Vec<u8>, JsError> {
        let picture = self.with(Run::read)?.map_err(to_js)?;
        Ok(picture.await?.pixels)
    }

    /// JSON of the texts, see `Content::blocks`.
    pub fn blocks(&self) -> Result<String, JsError> {
        Ok(serde_json::to_string(&self.with(Run::blocks)?)?)
    }

    pub fn errors(&self) -> Result<Vec<String>, JsError> {
        self.with(|_, cx| gpu_errors(cx))
    }
}

impl Bench {
    fn with<T>(&self, call: impl FnOnce(&Run, &mut Context<'_>) -> T) -> Result<T, JsError> {
        self.app.with(|cx| call(&self.run, cx)).ok_or_else(ended)
    }
}

fn ended() -> JsError {
    JsError::new("the application has ended")
}

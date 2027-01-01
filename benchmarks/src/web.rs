//! What `page/rpixi.js` calls. The page measures, because it does the same with PixiJS.

use rpixi::app::{Context, WebApp};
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
    ) -> Result<Bench, JsError> {
        let backends = match backend.as_str() {
            "webgpu" => wgpu::Backends::BROWSER_WEBGPU,
            "webgl2" => wgpu::Backends::GL,
            _ => return Err(JsError::new("unknown backend")),
        };
        let options: Options = serde_json::from_str(&options)?;
        let app = WebApp::open(canvas, app_options(backends), |_| {}).await?;
        let run = app.with(|cx| Run::new(cx, &options));
        let run = run.ok_or_else(ended)?.map_err(to_js)?;
        Ok(Self { app, run })
    }

    pub fn change(&mut self, step: u32) -> Result<(), JsError> {
        let run = &mut self.run;
        let result = self.app.with(|cx| run.change(cx, step));
        result.ok_or_else(ended)?.map_err(to_js)
    }

    pub fn draw(&mut self) -> Result<(), JsError> {
        self.with(Run::draw)?.map_err(to_js)
    }

    /// Of the last frame, as the renderer counts them.
    #[wasm_bindgen(js_name = drawCalls)]
    pub fn draw_calls(&self) -> Result<Option<u32>, JsError> {
        self.with(|_, cx| draw_calls(cx))
    }

    /// The picture as RGBA8.
    pub async fn read(&self) -> Result<Vec<u8>, JsError> {
        let picture = self.with(Run::read)?.map_err(to_js)?;
        Ok(picture.await?.pixels)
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

use std::cell::Cell;
use std::rc::Rc;

use rpixi::app::WebApp;
use rpixi_render::wgpu::Backends;
use wasm_bindgen::prelude::*;
use web_sys::HtmlCanvasElement;

use super::{Playback, options, start};

#[wasm_bindgen]
pub struct Player {
    app: WebApp,
    name: String,
}

#[wasm_bindgen]
impl Player {
    pub async fn open(
        canvas: HtmlCanvasElement,
        skeleton: String,
        atlas: String,
        animation: Option<String>,
        skin: Option<String>,
        backend: String,
    ) -> Result<Player, JsError> {
        let mut options = options();
        options.renderer.gpu.backends = match backend.as_str() {
            "auto" => Backends::all(),
            "webgpu" => Backends::BROWSER_WEBGPU,
            "webgl2" => Backends::GL,
            _ => return Err(JsError::new("unknown backend")),
        };
        let playback = Playback {
            skeleton,
            atlas,
            animation,
            skin,
            frames: None,
        };
        let status = Rc::new(Cell::new(None));
        let ready = Rc::clone(&status);
        let app = WebApp::open(canvas, options, move |cx| {
            start(cx, playback, move |result| ready.set(Some(result)));
        })
        .await?;
        app.settled().await;
        match status.take() {
            Some(Ok(name)) => Ok(Self { app, name }),
            other => {
                app.destroy();
                let message = other
                    .and_then(Result::err)
                    .unwrap_or_else(|| "loading interrupted".into());
                Err(JsError::new(&message))
            }
        }
    }

    pub fn animation(&self) -> String {
        self.name.clone()
    }

    pub fn pause(&self, paused: bool) {
        self.app.with(|cx| {
            if paused {
                cx.app.ticker.stop();
            } else {
                cx.app.ticker.start();
            }
        });
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.app.destroy();
    }
}

//! What `web/page.js` uses.

use demos::demo::Demo;
use demos::list::List;
use demos::player::input::InputEvent;
use demos::player::texts::TextDescription;
use demos::player::{Offscreen, Player, PlayerOptions};
use rpixi::assets::Assets;
use rpixi_render::gpu::Screen;
use rpixi_render::wgpu;
use serde::{Deserialize, Serialize};
use wasm_bindgen::prelude::*;
use web_sys::{HtmlCanvasElement, OffscreenCanvas};

/// The ids of the demos that this build contains.
#[wasm_bindgen]
pub fn ported() -> Vec<String> {
    demos::ported().map(|demo| demo.id.to_owned()).collect()
}

/// The address of the page has most of them.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PageOptions {
    demo: String,
    backend: String,
    copies: u32,
    input: Vec<InputEvent>,
    has_texts: bool,
    /// Of the page.
    size: [f32; 2],
    /// Address of the directory `reference`.
    reference: String,
}

#[derive(Serialize)]
struct Description {
    background: [u8; 4],
    texts: Vec<TextDescription>,
}

#[wasm_bindgen]
pub struct DemoPlayer(Player, Option<OffscreenCanvas>);

#[wasm_bindgen]
impl DemoPlayer {
    /// `list` is `tests/demos.toml` as JSON.
    pub async fn open(
        canvas: HtmlCanvasElement,
        list: String,
        options: String,
    ) -> Result<DemoPlayer, JsError> {
        let list: List = serde_json::from_str(&list)?;
        let options: PageOptions = serde_json::from_str(&options)?;
        let unknown = || JsError::new(&format!("there is no demo {}", options.demo));
        let entry = list.entry(&options.demo).ok_or_else(unknown)?;
        let is_wanted = |demo: &&Demo| demo.id == options.demo;
        let demo = demos::all().find(is_wanted).ok_or_else(unknown)?;
        let fonts = list.fonts_of(entry).into_iter();
        let offscreen = if demo.uses_offscreen_canvas() {
            // Size the placeholder before transfer. Its dimensions can no longer
            // be set directly once the offscreen drawing surface owns them.
            let [width, height] = demo.canvas_size(options.size);
            canvas.set_width(width as u32);
            canvas.set_height(height as u32);
            let transferred = canvas.transfer_control_to_offscreen().map_err(|error| {
                JsError::new(&format!("cannot transfer the demo canvas: {error:?}"))
            })?;
            Some(transferred)
        } else {
            None
        };
        let screen = match &offscreen {
            Some(transferred) => Screen::OffscreenCanvas(transferred.clone()),
            None => Screen::Canvas(canvas),
        };
        let player = Player::open(PlayerOptions {
            demo,
            screen: Some(screen),
            offscreen: Offscreen::default(),
            backends: match options.backend.as_str() {
                "webgpu" => wgpu::Backends::BROWSER_WEBGPU,
                "webgl2" => wgpu::Backends::GL,
                other => return Err(JsError::new(&format!("unknown backend {other}"))),
            },
            size: options.size,
            copies: options.copies,
            input: options.input,
            has_texts: options.has_texts,
            assets: Assets::new(),
            fonts: fonts
                .map(|(file, descriptor)| (format!("{}{file}", options.reference), descriptor))
                .collect(),
        });
        Ok(Self(player.await?, offscreen))
    }

    #[wasm_bindgen(getter)]
    pub fn offscreen(&self) -> Option<OffscreenCanvas> {
        self.1.clone()
    }

    /// Only the performance harness calls this, before the first warm-up step.
    #[wasm_bindgen(js_name = suspendGc)]
    pub fn suspend_gc(&mut self) -> Result<bool, JsError> {
        let cx = self.0.app().context();
        let renderer = cx
            .app
            .wgpu()
            .ok_or_else(|| JsError::new("there is no renderer"))?;
        renderer.set_gc_enabled(false);
        Ok(renderer.gc_enabled())
    }

    pub async fn prepare(&mut self, step: u32, manual: Option<String>) -> Result<(), JsError> {
        let Some(manual) = manual else {
            return Ok(self.0.prepare(step).await?);
        };
        let controls: Vec<(String, String)> = serde_json::from_str(&manual)?;
        Ok(self.0.prepare_with_controls(step, &controls).await?)
    }

    pub fn frame(&mut self) -> Result<(), JsError> {
        Ok(self.0.frame()?)
    }

    pub async fn settled(&mut self) {
        self.0.settled().await;
    }

    #[wasm_bindgen(js_name = hasDrawn)]
    pub fn has_drawn(&self) -> bool {
        self.0.has_drawn()
    }

    /// `{ background, texts }` as JSON.
    pub fn describe(&mut self) -> Result<String, JsError> {
        Ok(serde_json::to_string(&Description {
            background: self.0.background(),
            texts: self.0.describe_texts()?,
        })?)
    }
}

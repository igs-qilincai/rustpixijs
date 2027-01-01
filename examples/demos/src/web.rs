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
use web_sys::HtmlCanvasElement;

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
pub struct DemoPlayer(Player);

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
        let player = Player::open(PlayerOptions {
            demo,
            screen: Some(Screen::Canvas(canvas)),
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
        Ok(Self(player.await?))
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

    pub async fn prepare(&mut self, step: u32) -> Result<(), JsError> {
        Ok(self.0.prepare(step).await?)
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

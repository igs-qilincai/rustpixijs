//! The browser side: entry points of the test page, and services its driver offers to tests.

use js_sys::{Array, Object, Reflect, Uint8Array};
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::JsFuture;
use web_sys::{HtmlCanvasElement, Response};

use crate::engine::{Backend, SceneError};
use crate::fault::{Fault, inject};
use crate::frame::Frame;
use crate::runner::{Record, Suite, Variant, capture};
use crate::scene::Assets;

pub mod input;

#[wasm_bindgen(module = "/driver/gpu-round-trip.mjs")]
extern "C" {
    #[wasm_bindgen(catch, js_name = describeAdapter)]
    async fn describe_adapter(backend: &str) -> Result<JsValue, JsValue>;

    #[wasm_bindgen(catch, js_name = roundTrip)]
    async fn copy_through_texture(
        backend: &str,
        width: u32,
        height: u32,
        rgba: &[u8],
    ) -> Result<JsValue, JsValue>;
}

/// Draws a scene and returns `[record as JSON, pixels]`, or `undefined` if it is not written.
pub async fn capture_scene(
    suite: String,
    id: String,
    control: bool,
    backend: String,
    fault: Option<String>,
) -> Result<JsValue, JsError> {
    let suite = Suite::from_name(&suite).ok_or_else(|| JsError::new("unknown suite"))?;
    let backend = Backend::from_name(&backend).ok_or_else(|| JsError::new("unknown backend"))?;
    let fault = fault
        .map(|name| Fault::from_name(&name).ok_or_else(|| JsError::new("unknown fault")))
        .transpose()?;
    inject(fault);
    let variant = if control {
        Variant::Control
    } else {
        Variant::Scene
    };
    let Some(result) = capture(suite, &id, variant, backend, Assets::from_server()).await else {
        return Ok(JsValue::UNDEFINED);
    };
    let (record, pixels) = match result {
        Ok((info, frame)) => (
            Record::Captured(info),
            Uint8Array::from(frame.rgba()).into(),
        ),
        Err(error) => (
            Record::Failed {
                message: error.to_string(),
            },
            JsValue::UNDEFINED,
        ),
    };
    let json = serde_json::to_string(&record)?;
    Ok(Array::of2(&json.into(), &pixels).into())
}

/// Fetches a file from the test server.
pub async fn fetch(url: &str) -> Result<Vec<u8>, String> {
    let window = web_sys::window().ok_or("there is no window")?;
    let response = JsFuture::from(window.fetch_with_str(url))
        .await
        .map_err(describe)?;
    let response: Response = response.dyn_into().map_err(describe)?;
    if !response.ok() {
        return Err(format!("status {}", response.status()));
    }
    let body = JsFuture::from(response.array_buffer().map_err(describe)?)
        .await
        .map_err(describe)?;
    Ok(Uint8Array::new(&body).to_vec())
}

pub(crate) async fn adapter(backend: Backend) -> Result<String, SceneError> {
    let unavailable = |message| SceneError::Backend { backend, message };
    let name = describe_adapter(backend.name())
        .await
        .map_err(|error| unavailable(describe(error)))?;
    name.as_string()
        .ok_or_else(|| unavailable("the adapter has no name".to_owned()))
}

/// A canvas that is not part of the page.
pub(crate) fn create_canvas() -> Result<HtmlCanvasElement, String> {
    let document = web_sys::window().and_then(|window| window.document());
    let element = document
        .ok_or("there is no document")?
        .create_element("canvas")
        .map_err(describe)?;
    element
        .dyn_into()
        .map_err(|_| "this is not an HTML page".to_owned())
}

pub(crate) async fn round_trip(backend: Backend, frame: &Frame) -> Result<Frame, SceneError> {
    let (width, height) = frame.size();
    let copy = copy_through_texture(backend.name(), width, height, frame.rgba())
        .await
        .map_err(|error| SceneError::Engine(describe(error)))?;
    Ok(Frame::new(width, height, Uint8Array::new(&copy).to_vec())?)
}

fn describe(error: JsValue) -> String {
    error.dyn_ref::<js_sys::Error>().map_or_else(
        || {
            let text = Object::from(error.clone()).to_string();
            text.into()
        },
        |error| error.message().into(),
    )
}

/// Whether the page runs under the driver of this harness.
pub fn has_driver() -> bool {
    Reflect::has(&js_sys::global(), &"rpixiDriver".into()).unwrap_or(false)
}

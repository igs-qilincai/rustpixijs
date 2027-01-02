//! Real input for tests that run in the browser.
//!
//! The driver sends these through the DevTools protocol. The page receives trusted events that went
//! through hit testing, unlike events a script dispatches itself. Positions are CSS pixels in the
//! viewport.

use serde::Serialize;
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(catch, js_namespace = rpixiDriver, js_name = send)]
    async fn send_command(json: &str) -> Result<JsValue, JsValue>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Button {
    /// For moves without a pressed button.
    #[default]
    None,
    Left,
    Middle,
    Right,
    Back,
    Forward,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum PointerType {
    #[default]
    Mouse,
    Pen,
}

#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Mouse {
    pub x: f64,
    pub y: f64,
    pub button: Button,
    /// Buttons held during the event, as in `MouseEvent.buttons`.
    pub buttons: u8,
    pub click_count: u32,
    /// Alt = 1, Ctrl = 2, Meta = 4, Shift = 8.
    pub modifiers: u8,
    pub pointer_type: PointerType,
}

impl Mouse {
    pub fn at(x: f64, y: f64) -> Self {
        Self {
            x,
            y,
            ..Self::default()
        }
    }

    pub fn button(self, button: Button, buttons: u8, click_count: u32) -> Self {
        Self {
            button,
            buttons,
            click_count,
            ..self
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct TouchPoint {
    pub id: u32,
    pub x: f64,
    pub y: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    tag = "kind"
)]
pub enum Input {
    MouseMove(Mouse),
    MouseDown(Mouse),
    MouseUp(Mouse),
    Wheel {
        x: f64,
        y: f64,
        delta_x: f64,
        delta_y: f64,
    },
    /// All points that touch the screen; the driver compares them with the previous ones.
    TouchStart {
        points: Vec<TouchPoint>,
    },
    TouchMove {
        points: Vec<TouchPoint>,
    },
    /// The points that are lifted, or none for all of them.
    TouchEnd {
        points: Vec<TouchPoint>,
    },
    TouchCancel,
    /// Moves keyboard focus forwards or backwards.
    Tab {
        shift: bool,
    },
    /// Activates the focused control.
    Enter,
    /// Changes the size of the viewport and the device pixel ratio.
    Viewport {
        width: u32,
        height: u32,
        scale: f64,
    },
}

/// Sends the input and waits until the page has handled it.
pub async fn send(input: Input) -> Result<(), String> {
    let json = serde_json::to_string(&input).map_err(|error| error.to_string())?;
    if !super::has_driver() {
        return Err("run this test with `node tests/visual/run.mjs test`".to_owned());
    }
    send_command(&json).await.map(drop).map_err(super::describe)
}

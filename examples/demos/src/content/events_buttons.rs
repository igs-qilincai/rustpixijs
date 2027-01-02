// Ported from PixiJS v8.24.0 examples/events_buttons.ts (MIT, see THIRD_PARTY_NOTICES.md).

use rpixi::app::Context;

use super::events_custom_pointer::buttons;
use crate::demo::{Demo, DemoApp, DemoResult};

pub const DEMO: Demo = Demo::new("events_buttons", start);

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    buttons(cx, demo, "pointer")
}

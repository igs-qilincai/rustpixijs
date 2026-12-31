//! What the browser offers to pages and workers alike.

use js_sys::{Function, Promise, Reflect};
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::JsFuture;

/// Goes back to the event loop for at least `ms` milliseconds. Returns at once if there are no timers.
pub(crate) async fn sleep(ms: i32) {
    let global = js_sys::global();
    // Looked up by name because `window` does not exist in a worker.
    let set_timeout =
        Reflect::get(&global, &"setTimeout".into()).and_then(|value| value.dyn_into::<Function>());
    let Ok(set_timeout) = set_timeout else {
        return;
    };
    let elapsed = Promise::new(&mut |resolve, reject| {
        if set_timeout.call2(&global, &resolve, &ms.into()).is_err() {
            _ = reject.call0(&global);
        }
    });
    _ = JsFuture::from(elapsed).await;
}

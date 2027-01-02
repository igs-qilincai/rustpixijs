// Media waits own their callbacks. Cancellation, timeouts and early errors
// all detach listeners before the Rust closures go away.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use wasm_bindgen::{JsCast, closure::Closure};
use web_sys::{Event, HtmlVideoElement, Window};

use crate::assets::AssetError;
use crate::assets::task::{Completer, Promise};

use super::web::{Media, js_error, media_error};

type Timer = (Window, i32, Closure<dyn FnMut()>);
type Reply = Rc<Cell<Option<Completer<()>>>>;

struct Wait<'a> {
    media: &'a Media,
    events: [&'static str; 4],
    callback: Closure<dyn FnMut(Event)>,
    timer: Option<Timer>,
}

impl Drop for Wait<'_> {
    fn drop(&mut self) {
        for event in self.events {
            let _ = self
                .media
                .element
                .remove_event_listener_with_callback(event, self.callback.as_ref().unchecked_ref());
        }
        if let Some((window, id, _)) = self.timer.take() {
            window.clear_timeout_with_handle(id);
        }
        self.media.pending.take();
    }
}

pub(super) type Pending = Cell<Option<Reply>>;

pub(super) fn cancel(pending: &Pending) {
    if let Some(reply) = pending.take() {
        drop(reply.take());
    }
}

impl Media {
    pub(super) async fn until(
        &self,
        event: &'static str,
        start: impl FnOnce(&HtmlVideoElement) -> Result<(), AssetError>,
    ) -> Result<(), AssetError> {
        let (complete, result) = Promise::new();
        let reply = Rc::new(Cell::new(Some(complete)));
        if let Some(previous) = self.pending.replace(Some(reply.clone())) {
            self.pending.set(Some(previous));
            return Err(AssetError::invalid(
                "video",
                "another load or seek is pending",
            ));
        }
        let events = [event, "error", "abort", "emptied"];
        let video = self.element.clone();
        let done = reply.clone();
        let callback = Closure::<dyn FnMut(Event)>::new(move |e: Event| {
            if let Some(complete) = done.take() {
                complete.complete(match e.type_().as_str() {
                    name if name == event => Ok(()),
                    "error" => Err(media_error(&video)),
                    _ => Err(AssetError::Cancelled),
                });
            }
        });
        let mut wait = Wait {
            media: self,
            events,
            callback,
            timer: None,
        };
        for name in events {
            self.element
                .add_event_listener_with_callback(name, wait.callback.as_ref().unchecked_ref())
                .map_err(js_error)?;
        }
        if let Some(window) = web_sys::window() {
            let ms = self.timeout_ms;
            let timeout = Closure::<dyn FnMut()>::new(move || {
                if let Some(complete) = reply.take() {
                    complete.complete(Err(AssetError::Timeout(Duration::from_millis(ms as u64))));
                }
            });
            let id = window
                .set_timeout_with_callback_and_timeout_and_arguments_0(
                    timeout.as_ref().unchecked_ref(),
                    ms,
                )
                .map_err(js_error)?;
            wait.timer = Some((window, id, timeout));
        }
        start(&self.element)?;
        result.await
    }
}

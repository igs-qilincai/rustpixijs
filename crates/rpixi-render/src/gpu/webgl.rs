//! Who uses the WebGL2 context of a canvas.
//!
//! wgpu neither reports the loss of a context nor survives being opened on a lost one: glow 0.18.0 then panics, and in a
//! browser the `Promise` around it never settles. A canvas also keeps its context for good, so a renderer that was
//! destroyed must not take the context away from its successor.
//!
//! Versions of wgpu with <https://github.com/gfx-rs/wgpu/pull/11230> return an error instead of the panic. The rest is
//! still needed then: noticing a loss, restoring the context and knowing its owner.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::task::{Poll, Waker};

use js_sys::{Function, Object, Reflect, WeakMap};
use wasm_bindgen::closure::Closure;
use wasm_bindgen::prelude::wasm_bindgen;
use wasm_bindgen::{JsCast, JsValue};
use web_sys::{Event, EventTarget, WebGl2RenderingContext, WebglLoseContext};

use super::{Condition, Screen};
use crate::web::sleep;

/// Drops calls that change nothing. A file of its own because every call would otherwise enter and leave WebAssembly
/// once more.
#[wasm_bindgen(module = "/src/gpu/webgl_filter.js")]
extern "C" {
    #[wasm_bindgen(js_name = install)]
    fn install_filter(context: &WebGl2RenderingContext);
    #[wasm_bindgen(js_name = uninstall)]
    fn uninstall_filter(context: &WebGl2RenderingContext);
    #[wasm_bindgen(js_name = beginSubmission)]
    fn begin_submission(context: &WebGl2RenderingContext);
    #[wasm_bindgen(js_name = endSubmission)]
    fn end_submission(context: &WebGl2RenderingContext);
}

pub(super) const LOST: &str = "the WebGL2 context was lost";

/// How long to wait for the browser to restore a context, in steps of [`RESTORE_STEP_MS`].
const RESTORE_STEPS: u32 = 200;
const RESTORE_STEP_MS: i32 = 5;

thread_local! {
    /// The [`Record`] of every canvas that was ever used.
    static RECORDS: WeakMap = WeakMap::new();
}

/// What is remembered about a canvas, in an object that goes away together with it.
#[derive(Clone)]
struct Record(Object);

impl Record {
    const OWNER: &str = "owner";
    /// The extension that can restore the context, if the last owner gave it up. A lost context no longer returns it.
    const RELEASED: &str = "released";

    fn of(canvas: &Object) -> Self {
        RECORDS.with(|records| {
            if let Ok(record) = records.get(canvas).dyn_into::<Object>() {
                return Self(record);
            }
            let record = Object::new();
            records.set(canvas, &record);
            Self(record)
        })
    }

    fn get(&self, key: &str) -> JsValue {
        Reflect::get(&self.0, &key.into()).unwrap_or(JsValue::UNDEFINED)
    }

    fn set(&self, key: &str, value: &JsValue) {
        _ = Reflect::set(&self.0, &key.into(), value);
    }

    fn owner(&self) -> Option<Object> {
        self.get(Self::OWNER).dyn_into().ok()
    }
}

/// The canvas and its context, if it has one of this type. Creates one if it has none.
fn context_of(
    screen: &Screen<'_>,
) -> Option<(EventTarget, Result<Option<WebGl2RenderingContext>, JsValue>)> {
    // The same attributes as in wgpu, because the first call decides.
    let attributes = Object::new();
    _ = Reflect::set(&attributes, &"antialias".into(), &JsValue::FALSE);
    let (canvas, context) = match screen {
        Screen::Canvas(canvas) => (
            canvas.clone().into(),
            canvas.get_context_with_context_options("webgl2", &attributes),
        ),
        Screen::OffscreenCanvas(canvas) => (
            canvas.clone().into(),
            canvas.get_context_with_context_options("webgl2", &attributes),
        ),
        Screen::Surface(_) => return None,
    };
    let context = context.map(|context| context.and_then(|context| context.dyn_into().ok()));
    Some((canvas, context))
}

/// Waits while the WebGL2 context of a canvas is lost. Only the browser can restore it, unless an earlier owner gave it
/// up, which [`Claim::new`] takes care of.
pub(crate) async fn restored(screen: &Screen<'_>) {
    let Some((canvas, Ok(Some(context)))) = context_of(screen) else {
        return;
    };
    if !Record::of(&canvas).get(Record::RELEASED).is_undefined() {
        return;
    }
    let events = RestoreEvents::new(canvas);
    std::future::poll_fn(|cx| {
        if !context.is_context_lost() {
            return Poll::Ready(());
        }
        *events.waker.borrow_mut() = Some(cx.waker().clone());
        Poll::Pending
    })
    .await;
}

/// Listens to a canvas whose context is lost, until it is dropped.
struct RestoreEvents {
    canvas: EventTarget,
    waker: Rc<RefCell<Option<Waker>>>,
    listener: Closure<dyn Fn(Event)>,
}

impl RestoreEvents {
    /// It can get lost again before anyone uses it, and then it is only restored if somebody asks for that again.
    const NAMES: [&str; 2] = ["webglcontextrestored", LOST_EVENT];

    fn new(canvas: EventTarget) -> Self {
        let waker = Rc::new(RefCell::new(None::<Waker>));
        let to_wake = Rc::clone(&waker);
        let listener = Closure::<dyn Fn(Event)>::new(move |event: Event| {
            event.prevent_default();
            if let Some(waker) = to_wake.take() {
                waker.wake();
            }
        });
        for name in Self::NAMES {
            let function = listener.as_ref().unchecked_ref();
            _ = canvas.add_event_listener_with_callback(name, function);
        }
        Self {
            canvas,
            waker,
            listener,
        }
    }
}

impl Drop for RestoreEvents {
    fn drop(&mut self) {
        for name in Self::NAMES {
            let function = self.listener.as_ref().unchecked_ref();
            _ = self
                .canvas
                .remove_event_listener_with_callback(name, function);
        }
    }
}

/// The right to use the context of a canvas, until it is dropped, released or lost.
pub(super) struct Claim {
    context: WebGl2RenderingContext,
    canvas: EventTarget,
    record: Record,
    /// Identifies this claim.
    token: Object,
}

impl Claim {
    /// `None` if the canvas is not known. `filter` tells whether to drop calls that change nothing.
    pub async fn new(screen: &Screen<'_>, filter: bool) -> Result<Option<Self>, String> {
        let Some((canvas, context)) = context_of(screen) else {
            return Ok(None);
        };
        let context = context.map_err(|error| format!("getContext failed: {error:?}"))?;
        let context = context
            .ok_or("WebGL2 is not available, or the canvas has a context of another type")?;

        let claim = Self {
            context,
            record: Record::of(&canvas),
            canvas,
            token: Object::new(),
        };
        // The event that takes the context away from its owner may still be on its way.
        let is_restorable = !claim.record.get(Record::RELEASED).is_undefined();
        if claim.context.is_context_lost() && !is_restorable {
            return Err(format!("{LOST} and is not restored yet"));
        }
        if claim.record.owner().is_some() {
            return Err("another renderer uses the canvas".to_owned());
        }
        claim.record.set(Record::OWNER, &claim.token);
        if claim.context.is_context_lost() {
            claim.restore().await?;
        }
        claim.record.set(Record::RELEASED, &JsValue::UNDEFINED);
        claim.use_first_corner();
        if filter {
            install_filter(&claim.context);
        }
        Ok(Some(claim))
    }

    /// Takes flat values from the first corner of a triangle, as WebGPU does. WebGL2 takes them from the last one by
    /// default, for which browsers may have to rewrite the indices of every draw call. A restored context starts with
    /// the default again.
    fn use_first_corner(&self) {
        let Ok(Some(extension)) = self.context.get_extension("WEBGL_provoking_vertex") else {
            log::debug!("flat values come from the last corner of a triangle");
            return;
        };
        let get = |name: &str| Reflect::get(&extension, &name.into()).unwrap_or_default();
        if let Ok(function) = get("provokingVertexWEBGL").dyn_into::<Function>() {
            _ = function.call1(&extension, &get("FIRST_VERTEX_CONVENTION_WEBGL"));
        }
    }

    /// Restores a context that an earlier owner gave up.
    async fn restore(&self) -> Result<(), String> {
        let extension: WebglLoseContext = self.record.get(Record::RELEASED).unchecked_into();
        for _ in 0..RESTORE_STEPS {
            // The browser ignores the request until it has delivered the event of the loss.
            extension.restore_context();
            sleep(RESTORE_STEP_MS).await;
            if !self.context.is_context_lost() {
                return Ok(());
            }
        }
        Err(format!("{LOST} and could not be restored"))
    }

    fn is_owner(&self) -> bool {
        self.record.owner().is_some_and(|owner| owner == self.token)
    }

    fn give_up(&self) {
        if self.is_owner() {
            self.record.set(Record::OWNER, &JsValue::UNDEFINED);
            uninstall_filter(&self.context);
        }
    }

    /// Reports the loss of the context to `condition`.
    ///
    /// The event arrives late, but unlike [`Context::is_lost`] it also reveals a context that was restored in the
    /// meantime.
    pub fn watch(self, condition: &Arc<Condition>) -> Context {
        let condition = Arc::clone(condition);
        let (record, token) = (self.record.clone(), self.token.clone());
        let context = self.context.clone();
        let listener = Closure::<dyn Fn(Event)>::new(move |event: Event| {
            // Otherwise the browser never restores it.
            event.prevent_default();
            condition.lose(|| LOST.to_owned());
            if record.owner().is_some_and(|owner| owner == token) {
                record.set(Record::OWNER, &JsValue::UNDEFINED);
                uninstall_filter(&context);
            }
        });
        let function = listener.as_ref().unchecked_ref();
        if let Err(error) = self
            .canvas
            .add_event_listener_with_callback(LOST_EVENT, function)
        {
            log::warn!("cannot listen for the loss of the WebGL2 context: {error:?}");
        }
        Context {
            claim: self,
            listener,
        }
    }
}

impl Drop for Claim {
    fn drop(&mut self) {
        self.give_up();
    }
}

const LOST_EVENT: &str = "webglcontextlost";

/// The context of a device.
pub(super) struct Context {
    claim: Claim,
    listener: Closure<dyn Fn(Event)>,
}

impl Context {
    pub fn is_lost(&self) -> bool {
        self.claim.context.is_context_lost()
    }

    /// Runs something that submits once to the queue, and does nothing else with the context.
    pub fn submitting<T>(&self, submit: impl FnOnce() -> T) -> T {
        begin_submission(&self.claim.context);
        let result = submit();
        end_submission(&self.claim.context);
        result
    }

    /// Gives the context back to the browser, which only has a few of them, and stops listening.
    pub fn release(&self) {
        let Claim {
            context,
            canvas,
            record,
            ..
        } = &self.claim;
        _ = canvas.remove_event_listener_with_callback(
            LOST_EVENT,
            self.listener.as_ref().unchecked_ref(),
        );
        if !self.claim.is_owner() {
            return;
        }
        // Only a loss whose event was handled can be undone, and the event is still to come: whoever got it is no
        // longer the owner.
        let allow_restoring = Closure::once_into_js(|event: Event| event.prevent_default());
        let options = web_sys::AddEventListenerOptions::new();
        options.set_once(true);
        _ = canvas.add_event_listener_with_callback_and_add_event_listener_options(
            LOST_EVENT,
            allow_restoring.unchecked_ref(),
            &options,
        );
        // There is no extension if the browser took the context away, and then only the browser can restore it.
        let extension = context.get_extension("WEBGL_lose_context").ok().flatten();
        if let Some(extension) = extension {
            record.set(Record::RELEASED, &extension);
            extension
                .unchecked_into::<WebglLoseContext>()
                .lose_context();
        }
        self.claim.give_up();
    }
}

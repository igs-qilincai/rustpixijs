//! Keyboard activation and a DOM mirror for a canvas, including manual App draws.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

use indexmap::IndexMap;
use rpixi_core::interface::NodeId;
use rpixi_core::shapes::Rectangle;
use slotmap::{Key, KeyData};
use wasm_bindgen::{JsCast, JsValue, closure::Closure};
use web_sys::{
    Document, Event, EventTarget, HtmlCanvasElement, HtmlElement, KeyboardEvent, MouseEvent,
};

use super::{AccessRole, Accessibility, AccessibilityOptions, Entry, Request};
use crate::app::tasks::Work;

const ID: &str = "data-rpixi-node";
thread_local! {
    static NEXT: Cell<u64> = const { Cell::new(0) };
}

struct Listener {
    target: EventTarget,
    kind: &'static str,
    callback: Closure<dyn FnMut(Event)>,
}

impl Listener {
    fn new(
        target: &EventTarget,
        kind: &'static str,
        run: impl FnMut(Event) + 'static,
    ) -> Result<Self, JsValue> {
        let callback = Closure::<dyn FnMut(Event)>::new(run);
        target.add_event_listener_with_callback(kind, callback.as_ref().unchecked_ref())?;
        Ok(Self {
            target: target.clone(),
            kind,
            callback,
        })
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        _ = self
            .target
            .remove_event_listener_with_callback(self.kind, self.callback.as_ref().unchecked_ref());
    }
}

#[derive(Default)]
struct Queue {
    active: Cell<bool>,
    pending: RefCell<Vec<Request>>,
    work: std::sync::Weak<Work>,
}

impl Queue {
    fn send(&self, request: Request) {
        self.pending.borrow_mut().push(request);
        if let Some(work) = self.work.upgrade() {
            work.notify();
        }
    }
}

struct Control {
    element: HtmlElement,
    target: Rc<super::AccessibleTarget>,
    bounds: Rectangle,
}

pub(super) struct Mirror {
    canvas: HtmlCanvasElement,
    root: HtmlElement,
    prefix: String,
    hook: Option<HtmlElement>,
    queue: Rc<Queue>,
    controls: IndexMap<NodeId, Control>,
    pool: Vec<(AccessRole, HtmlElement)>,
    listeners: Vec<Listener>,
}

impl Drop for Mirror {
    fn drop(&mut self) {
        self.listeners.clear();
        if let Some(hook) = self.hook.take() {
            hook.remove();
        }
        for control in self.controls.values() {
            control.element.remove();
        }
        self.root.remove();
    }
}

fn element(document: &Document, tag: &str) -> Result<HtmlElement, JsValue> {
    Ok(document.create_element(tag)?.dyn_into()?)
}

impl Accessibility {
    pub(in crate::app) fn set_canvas(
        &mut self,
        canvas: Option<HtmlCanvasElement>,
        work: &Arc<Work>,
    ) {
        self.mirror = None;
        self.dirty |= self.active;
        self.focus(None);
        if let (Some(canvas), Some(options)) = (canvas, self.options) {
            match Mirror::new(canvas, options, work) {
                Ok(mirror) => self.mirror = Some(mirror),
                Err(error) => log::warn!("Could not attach accessibility to the canvas: {error:?}"),
            }
        }
    }

    /// The current browser control, available after a screen draw.
    pub fn element(&self, node: NodeId) -> Option<HtmlElement> {
        Some(self.mirror.as_ref()?.controls.get(&node)?.element.clone())
    }

    pub(super) fn sync_mirror(&mut self, screen: Rectangle) {
        if let Some(mirror) = &mut self.mirror
            && let Some(options) = self.options
            && let Err(error) = mirror.sync(
                screen,
                self.active,
                options.debug,
                &self.shown,
                self.focused,
            )
        {
            log::warn!("Could not synchronize the accessibility tree: {error:?}");
            self.mirror = None;
        }
    }
}

impl Mirror {
    fn new(
        canvas: HtmlCanvasElement,
        options: AccessibilityOptions,
        work: &Arc<Work>,
    ) -> Result<Self, JsValue> {
        let document = canvas.owner_document().ok_or("canvas has no document")?;
        let window = document.default_view().ok_or("canvas has no window")?;
        let root = element(&document, "div")?;
        root.set_attribute("data-rpixi-accessibility", "")?;
        let prefix = NEXT.with(|id| {
            id.set(id.get() + 1);
            format!("rpixi-{}-", id.get())
        });
        let mut this = Self {
            root,
            canvas,
            prefix,
            hook: None,
            queue: Rc::new(Queue {
                work: Arc::downgrade(work),
                ..Default::default()
            }),
            controls: IndexMap::new(),
            pool: Vec::new(),
            listeners: Vec::new(),
        };
        if options.activate_on_tab {
            let queue = Rc::clone(&this.queue);
            this.listeners
                .push(Listener::new(&window, "keydown", move |event| {
                    if let Some(key) = event.dyn_ref::<KeyboardEvent>()
                        && key.key() == "Tab"
                        && !key.default_prevented()
                        && !queue.active.get()
                    {
                        // On the first Tab there are no elements to focus yet.
                        // Once visible, the browser handles the order and can leave the tree.
                        key.prevent_default();
                        queue.send(Request::Tab(key.shift_key()));
                    }
                })?);
        }
        if options.deactivate_on_mouse_move {
            let queue = Rc::clone(&this.queue);
            this.listeners
                .push(Listener::new(&window, "mousemove", move |event| {
                    if queue.active.get()
                        && let Some(event) = event.dyn_ref::<MouseEvent>()
                        && (event.movement_x() != 0 || event.movement_y() != 0)
                    {
                        queue.send(Request::MouseMove);
                    }
                })?);
        }
        // Links have a scene action and no href. Leave native button
        // activation and keys outside this mirror to the browser.
        this.listeners
            .push(Listener::new(&this.root, "keydown", |event| {
                if let Some(key) = event.dyn_ref::<KeyboardEvent>()
                    && key.key() == "Enter"
                    && !key.default_prevented()
                    && let Some(link) = key
                        .target()
                        .and_then(|target| target.dyn_into::<HtmlElement>().ok())
                    && link.tag_name() == "A"
                    && link.has_attribute(ID)
                    && !link.has_attribute("href")
                {
                    key.prevent_default();
                    if !key.repeat() {
                        link.click();
                    }
                }
            })?);
        for kind in ["focusin", "focusout", "click"] {
            let queue = Rc::clone(&this.queue);
            this.listeners
                .push(Listener::new(&this.root, kind, move |event| {
                    let Some(node) = event
                        .target()
                        .and_then(|target| target.dyn_into::<HtmlElement>().ok())
                        .and_then(|target| target.get_attribute(ID))
                        .and_then(|id| id.parse().ok())
                        .map(|key| NodeId::from(KeyData::from_ffi(key)))
                    else {
                        return;
                    };
                    queue.send(match kind {
                        "focusin" => Request::Focus(Some(node)),
                        "focusout" => Request::Blur(node),
                        _ => Request::Click(Some(node)),
                    });
                })?);
        }
        if options.touch_hook {
            let hook = element(&document, "button")?;
            hook.set_attribute("type", "button")?;
            hook.set_attribute("aria-label", "Activate accessibility")?;
            hook.set_attribute("data-rpixi-touch-hook", "")?;
            hook.style()
                .set_css_text("position:absolute;width:1px;height:1px;overflow:hidden;opacity:0");
            let queue = Rc::clone(&this.queue);
            this.listeners.push(Listener::new(&hook, "focus", move |_| {
                queue.send(Request::Active(true))
            })?);
            this.hook = Some(hook);
            this.place_hook()?;
        }
        Ok(this)
    }

    pub(super) fn has_requests(&self) -> bool {
        !self.queue.pending.borrow().is_empty()
    }
    pub(super) fn drain(&self, out: &mut Vec<Request>) {
        out.append(&mut self.queue.pending.borrow_mut());
    }

    fn place_hook(&self) -> Result<(), JsValue> {
        if let Some(hook) = &self.hook
            && let Some(parent) = self.canvas.parent_node()
            && hook.parent_node() != Some(parent.clone())
        {
            parent.insert_before(hook, Some(&self.canvas))?;
        }
        Ok(())
    }

    fn sync(
        &mut self,
        screen: Rectangle,
        active: bool,
        debug: bool,
        entries: &IndexMap<NodeId, Entry>,
        focused: Option<NodeId>,
    ) -> Result<(), JsValue> {
        let parent = self.canvas.parent_node();
        let attached = active && parent.is_some();
        self.queue.active.set(attached);
        self.controls.retain(|id, control| {
            if attached
                && entries
                    .get(id)
                    .is_some_and(|item| item.target.role == control.target.role)
            {
                return true;
            }
            control.element.remove();
            self.pool
                .push((control.target.role, control.element.clone()));
            false
        });
        if !attached {
            self.root.remove();
            self.place_hook()?;
            return Ok(());
        }
        if let Some(hook) = self.hook.take() {
            hook.remove();
        }
        if let Some(parent) = parent
            && self.root.parent_node().as_ref() != Some(&parent)
        {
            parent.append_child(&self.root)?;
        }
        let document = self
            .canvas
            .owner_document()
            .ok_or("canvas has no document")?;
        let rect = self.canvas.get_bounding_client_rect();
        let scale = |x: f64, size: f32| if size > 0. { x / f64::from(size) } else { 0. };
        let sx = scale(rect.width(), screen.width);
        let sy = scale(rect.height(), screen.height);
        self.root.style().set_css_text(&format!(
            "position:fixed;left:{}px;top:{}px;transform-origin:0 0;\
             transform:scale({sx},{sy});pointer-events:none;z-index:1001",
            rect.left(),
            rect.top()
        ));
        let mut next = self.root.first_child();
        let mut children: IndexMap<NodeId, String> = IndexMap::new();
        for (&id, entry) in entries {
            let role = entry.target.role;
            let key = id.data().as_ffi();
            let dom_id = format!("{}{key}", self.prefix);
            let stored = match self.controls.entry(id) {
                indexmap::map::Entry::Vacant(slot) => {
                    let element =
                        if let Some(index) = self.pool.iter().position(|item| item.0 == role) {
                            self.pool.swap_remove(index).1
                        } else {
                            element(&document, tag(role))?
                        };
                    element.set_id(&dom_id);
                    element.set_attribute(ID, &key.to_string())?;
                    update(&element, entry, debug)?;
                    slot.insert(Control {
                        element,
                        target: entry.target.clone(),
                        bounds: entry.bounds,
                    })
                }
                indexmap::map::Entry::Occupied(slot) => {
                    let stored = slot.into_mut();
                    if !Rc::ptr_eq(&stored.target, &entry.target) || entry.bounds != stored.bounds {
                        update(&stored.element, entry, debug)?;
                        stored.target = entry.target.clone();
                        stored.bounds = entry.bounds;
                    }
                    stored
                }
            };
            let control = &stored.element;
            if let Some(parent) = entry.parent {
                let names = children.entry(parent).or_default();
                if !names.is_empty() {
                    names.push(' ');
                }
                names.push_str(&dom_id);
            }
            if !control.is_same_node(next.as_ref()) {
                self.root.insert_before(control, next.as_ref())?;
            }
            next = control.next_sibling();
        }
        for (&id, stored) in &self.controls {
            let control = &stored.element;
            let names = children.get(&id);
            if control.get_attribute("aria-owns").as_ref() == names {
                continue;
            }
            if let Some(names) = names {
                control.set_attribute("aria-owns", names)?;
            } else {
                control.remove_attribute("aria-owns")?;
            }
        }
        if let Some(id) = focused
            && let Some(control) = self.controls.get(&id).map(|entry| &entry.element)
            && !control.is_same_node(document.active_element().as_deref())
        {
            control.focus()?;
        }
        Ok(())
    }
}

fn tag(role: AccessRole) -> &'static str {
    match role {
        AccessRole::Button => "button",
        AccessRole::Heading(level) => {
            ["h1", "h2", "h3", "h4", "h5", "h6"][usize::from(level.clamp(1, 6) - 1)]
        }
        AccessRole::Link => "a",
        AccessRole::Image | AccessRole::Group => "div",
    }
}

fn update(control: &HtmlElement, entry: &Entry, debug: bool) -> Result<(), JsValue> {
    let target = &entry.target;
    control.set_tab_index(target.tab_index);
    let role = match target.role {
        AccessRole::Button => "button",
        AccessRole::Heading(_) => "heading",
        AccessRole::Link => "link",
        AccessRole::Image => "img",
        AccessRole::Group => "group",
    };
    control.set_attribute("role", role)?;
    control.set_attribute("type", tag(target.role))?;
    let title = target.title.clone().unwrap_or_else(|| {
        if target.hint.is_none() {
            format!("container {}", target.tab_index)
        } else {
            String::new()
        }
    });
    control.set_title(&title);
    if target.hint.is_some() || matches!(target.role, AccessRole::Image | AccessRole::Group) {
        control.set_attribute("aria-label", &target.name())?;
    } else {
        control.remove_attribute("aria-label")?;
    }
    let text = if debug {
        format!(
            "type: {}\ntitle: {title}\ntabIndex: {}",
            tag(target.role),
            target.tab_index
        )
    } else {
        target.text.clone().unwrap_or_default()
    };
    if control.text_content().as_deref() != Some(&text) {
        control.set_text_content(Some(&text));
    }
    let rect = entry.bounds;
    let color = if debug {
        "background:rgba(255,255,255,0.5)"
    } else {
        "color:transparent;background:transparent"
    };
    control.style().set_css_text(&format!(
        "position:absolute;margin:0;padding:0;border:0;pointer-events:auto;overflow:hidden;\
         white-space:pre;left:{}px;top:{}px;width:{}px;height:{}px;{color}",
        rect.x, rect.y, rect.width, rect.height
    ));
    Ok(())
}

// Based on PixiJS v8.24.0 src/accessibility (MIT, see THIRD_PARTY_NOTICES.md).

#[cfg(not(target_arch = "wasm32"))]
mod native;
#[cfg(target_arch = "wasm32")]
mod web;
#[cfg(not(target_arch = "wasm32"))]
pub(super) use native::Bridge;

use indexmap::IndexMap;
use rpixi_core::interface::{HitArea, NodeId};
use rpixi_core::math::Matrix;
use rpixi_core::scene::Scene;
use rpixi_core::shapes::Rectangle;
use std::rc::Rc;

use super::Context;
use crate::events::{EventType, FederatedEvent};

/// Settings for the accessibility tree of a window or canvas.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AccessibilityOptions {
    pub enabled_by_default: bool,
    pub activate_on_tab: bool,
    pub deactivate_on_mouse_move: bool,
    /// Show role, title and tab index in the browser.
    pub debug: bool,
    /// Put a focusable activation button before the canvas for touch readers.
    pub touch_hook: bool,
}

impl Default for AccessibilityOptions {
    fn default() -> Self {
        Self {
            enabled_by_default: false,
            activate_on_tab: true,
            deactivate_on_mouse_move: true,
            debug: false,
            touch_hook: false,
        }
    }
}

/// Roles supported by both the DOM mirror and AccessKit.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum AccessRole {
    #[default]
    Button,
    /// Levels are clamped to 1 through 6.
    Heading(u8),
    Link,
    Image,
    Group,
}

/// Accessible properties of one scene node.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccessibleTarget {
    pub accessible: bool,
    pub role: AccessRole,
    pub title: Option<String>,
    pub hint: Option<String>,
    pub text: Option<String>,
    /// Positive values come first in ascending order, followed by zeroes
    /// in scene order. Negative values allow only explicit focus.
    pub tab_index: i32,
    /// If false, hide this entire subtree from the accessibility tree.
    pub children: bool,
}

impl Default for AccessibleTarget {
    fn default() -> Self {
        Self {
            accessible: false,
            role: AccessRole::Button,
            title: None,
            hint: None,
            text: None,
            tab_index: 0,
            children: true,
        }
    }
}

impl AccessibleTarget {
    /// The same name on both platforms. An explicit ARIA label takes priority.
    pub fn name(&self) -> String {
        [&self.hint, &self.text, &self.title]
            .into_iter()
            .flatten()
            .find(|value| !value.is_empty())
            .cloned()
            .unwrap_or_else(|| format!("container {}", self.tab_index))
    }
}

#[derive(Debug, Default)]
struct Entry {
    target: Rc<AccessibleTarget>,
    parent: Option<NodeId>,
    bounds: Rectangle,
}

#[derive(Clone, Copy, Debug)]
enum Request {
    Active(bool),
    Tab(bool),
    Focus(Option<NodeId>),
    Blur(NodeId),
    Click(Option<NodeId>),
    MouseMove,
}

/// A projection of the visible nodes of the last screen draw.
/// Nodes retain their identity across reordering and detachments.
#[derive(Default)]
pub struct Accessibility {
    options: Option<AccessibilityOptions>,
    /// The last successful screen draw, including a manual transform.
    pub(super) last_screen: Option<(NodeId, Option<Matrix>)>,
    active: bool,
    dirty: bool,
    targets: IndexMap<NodeId, Rc<AccessibleTarget>>,
    shown: IndexMap<NodeId, Entry>,
    order: Vec<NodeId>,
    focused: Option<NodeId>,
    pending: Vec<Request>,
    events: Vec<(NodeId, EventType)>,
    #[cfg(target_arch = "wasm32")]
    mirror: Option<web::Mirror>,
}

impl Accessibility {
    /// For an application with its own window loop or a test renderer.
    pub fn new(options: AccessibilityOptions) -> Self {
        Self {
            options: Some(options),
            active: options.enabled_by_default,
            ..Self::default()
        }
    }

    pub const fn options(&self) -> Option<&AccessibilityOptions> {
        self.options.as_ref()
    }

    /// Adds or updates the node on the next frame or screen draw.
    pub fn set(&mut self, id: NodeId, target: AccessibleTarget) {
        self.dirty |= self.active;
        self.targets.insert(id, Rc::new(target));
    }

    /// The default for an unregistered node is [`AccessibleTarget::default`].
    pub fn target(&self, id: NodeId) -> Option<&AccessibleTarget> {
        self.targets.get(&id).map(Rc::as_ref)
    }

    pub fn remove(&mut self, id: NodeId) -> Option<AccessibleTarget> {
        let removed = self.targets.shift_remove(&id)?;
        self.dirty |= self.active;
        Some(Rc::unwrap_or_clone(removed))
    }

    pub const fn is_active(&self) -> bool {
        self.active
    }

    /// Changes the state immediately. The platform sees it with the next frame.
    pub fn set_active(&mut self, active: bool) {
        self.dirty |= self.active != active;
        if active {
            self.options
                .get_or_insert_with(AccessibilityOptions::default);
        }
        self.active = active;
        if !active {
            self.focus(None);
            self.shown.clear();
            self.order.clear();
        }
    }

    pub fn focus_order(&self) -> &[NodeId] {
        &self.order
    }
    pub const fn focused(&self) -> Option<NodeId> {
        self.focused
    }

    /// Queues a Tab or Shift+Tab in a custom window loop.
    pub fn tab(&mut self, reverse: bool) {
        if self.options.is_some() {
            self.pending.push(Request::Tab(reverse));
        }
    }

    fn focus(&mut self, next: Option<NodeId>) {
        if self.focused == next {
            return;
        }
        if let Some(old) = self.focused {
            self.events.push((old, EventType::MouseOut));
        }
        self.focused = next;
        if let Some(id) = next {
            self.events.push((id, EventType::MouseOver));
        }
    }

    fn collect(&mut self, scene: &Scene, root: NodeId, transform: Option<Matrix>) {
        let replacement = transform.and_then(|mut transform| {
            transform.append(scene.drawn_transform(root)?.invert());
            transform.a.is_finite().then_some(transform)
        });
        self.shown.clear();
        self.order.clear();
        let mut stack = vec![(root, None)];
        while let Some((id, mut parent)) = stack.pop() {
            if !scene.visible(id) {
                continue;
            }
            if let Some(target) = self.targets.get(&id) {
                if !target.children {
                    continue;
                }
                if target.accessible {
                    let mut bounds = if let Some(HitArea::Rectangle(area)) = scene.hit_area(id) {
                        let mut bounds = rpixi_core::bounds::Bounds::default();
                        bounds.add_rect(area, scene.drawn_transform(id).as_ref());
                        bounds
                    } else {
                        scene.fast_global_bounds(id, true).unwrap_or_default()
                    };
                    if let Some(replacement) = replacement
                        && !bounds.is_empty()
                    {
                        bounds.apply_matrix(&replacement);
                    }
                    self.shown.insert(
                        id,
                        Entry {
                            target: target.clone(),
                            parent,
                            bounds: bounds.rectangle(),
                        },
                    );
                    if target.tab_index >= 0 {
                        self.order.push(id);
                    }
                    parent = Some(id);
                }
            }
            stack.extend(
                scene
                    .children(id)
                    .iter()
                    .rev()
                    .map(|&child| (child, parent)),
            );
        }
        self.order.sort_by_key(|id| {
            let index = self.targets[id].tab_index;
            (index == 0, index)
        });
        if self.focused.is_some_and(|id| !self.shown.contains_key(&id)) {
            self.focus(None);
        }
    }

    fn apply(&mut self, request: Request, options: AccessibilityOptions) {
        match request {
            Request::Active(active) => self.active = active,
            Request::MouseMove if options.deactivate_on_mouse_move => self.active = false,
            Request::Tab(reverse) if self.active || options.activate_on_tab => {
                self.active = true;
                let current = self
                    .focused
                    .and_then(|id| self.order.iter().position(|&one| one == id));
                let next = match (current, reverse) {
                    (Some(i), false) => self.order.get(i + 1),
                    (Some(i), true) => i
                        .checked_sub(1)
                        .and_then(|previous| self.order.get(previous)),
                    (None, false) => self.order.first(),
                    (None, true) => self.order.last(),
                };
                self.focus(next.copied());
            }
            Request::Focus(id)
                if self.active && id.is_none_or(|id| self.shown.contains_key(&id)) =>
            {
                self.focus(id)
            }
            Request::Blur(id) if self.focused == Some(id) => self.focus(None),
            Request::Click(target) if self.active => {
                if let Some(id) = target
                    .or(self.focused)
                    .filter(|id| self.shown.contains_key(id))
                {
                    for kind in [EventType::Click, EventType::PointerTap, EventType::Tap] {
                        self.events.push((id, kind));
                    }
                }
            }
            _ => {}
        }
        if !self.active {
            self.focus(None);
        }
    }

    pub(super) fn has_requests(&self) -> bool {
        #[cfg(target_arch = "wasm32")]
        if self.mirror.as_ref().is_some_and(web::Mirror::has_requests) {
            return true;
        }
        self.dirty || !self.pending.is_empty() || !self.events.is_empty()
    }

    fn sync(&mut self, scene: &Scene, root: NodeId, transform: Option<Matrix>) {
        self.dirty = false;
        let Some(options) = self.options else {
            self.pending.clear();
            return;
        };
        #[cfg(target_arch = "wasm32")]
        if let Some(mirror) = &self.mirror {
            mirror.drain(&mut self.pending);
        }
        self.targets.retain(|id, _| scene.contains(*id));
        if !self.targets.is_empty() && (self.active || !self.pending.is_empty()) {
            self.collect(scene, root, transform);
        } else {
            self.shown.clear();
            self.order.clear();
            self.focus(None);
        }
        for request in std::mem::take(&mut self.pending) {
            self.apply(request, options);
        }
        if !self.active {
            self.shown.clear();
            self.order.clear();
        }
    }
}

impl Context<'_> {
    pub(super) fn sync_accessibility(&mut self, root: NodeId, transform: Option<Matrix>) {
        #[cfg(target_arch = "wasm32")]
        let screen = self.app.screen();
        let tree = &mut self.app.accessibility;
        tree.last_screen = Some((root, transform));
        tree.sync(self.scene, root, transform);
        #[cfg(target_arch = "wasm32")]
        tree.sync_mirror(screen);
        for (id, kind) in std::mem::take(&mut tree.events) {
            if !self.scene.contains(id) {
                continue;
            }
            let mut event = FederatedEvent::new(kind);
            event.target = Some(id);
            event.time_ms = self.app.now_ms();
            let boundary = self.app.events.boundary();
            boundary.set_root(Some(root));
            boundary.dispatch_event(self, &mut event);
        }
    }
}

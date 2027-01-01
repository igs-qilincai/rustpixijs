//! Ported from PixiJS v8.24.0 src/events/EventBoundary.ts (MIT, see THIRD_PARTY_NOTICES.md).

use std::cell::{Cell, RefCell};

use rpixi_core::hit_test::HitTester;
use rpixi_core::interface::NodeId;
use rpixi_core::math::Point;
use rpixi_core::scene::Scene;

use super::listeners::notify_as;
use super::{Cursor, EventListeners, EventPhase, EventType, FederatedEvent, PointerKind};
use crate::app::Context;

/// How many ancestors get an event at most. Handlers can move nodes while it is on its way, so that it would never
/// arrive.
const PROPAGATION_LIMIT: usize = 2048;

/// Clicks at the same node that follow each other faster than this are counted together.
const CLICK_MS: f64 = 200.0;

/// Pointers that are remembered before those that are gone are forgotten. Browsers give every touch a new id.
const MAX_POINTERS: usize = 16;

/// Turns the input of a pointer into events of the nodes below a root.
///
/// The application has one, see [`EventSystem::boundary`](super::EventSystem::boundary). Others are only needed for
/// scenes that it does not draw itself, such as those shown in a texture. Handlers can use the boundary that
/// called them.
pub struct EventBoundary {
    root: Cell<Option<NodeId>>,
    cursor: RefCell<Cursor>,
    moves_go_to_all: Cell<bool>,
    has_global_moves: Cell<bool>,
    /// Whether the last hit test has seen a node that may move by itself. `None` if there are nodes that it has not
    /// looked at.
    has_seen_dynamic: Cell<Option<bool>>,
    pointers: RefCell<Vec<Pointer>>,
    tester: RefCell<HitTester>,
    /// Events for the next time.
    spare: RefCell<Vec<FederatedEvent>>,
}

/// What is known of a pointer. All paths go from the root to the target.
#[derive(Default)]
struct Pointer {
    id: i32,
    /// For each button, where it was pressed.
    presses: Vec<(i16, Vec<NodeId>)>,
    clicks: Vec<(i16, Click)>,
    is_over: bool,
    /// What it is over. Empty if that is nothing.
    over: Vec<NodeId>,
}

#[derive(Clone, Copy)]
struct Click {
    count: u32,
    target: NodeId,
    time_ms: f64,
}

/// Listeners of these get every movement.
const GLOBAL_MOVES: [EventType; 3] = [
    EventType::GlobalPointerMove,
    EventType::GlobalTouchMove,
    EventType::GlobalMouseMove,
];

impl EventBoundary {
    pub fn new(root: Option<NodeId>) -> Self {
        Self {
            root: Cell::new(root),
            cursor: RefCell::default(),
            moves_go_to_all: Cell::new(false),
            has_global_moves: Cell::new(true),
            has_seen_dynamic: Cell::new(Some(false)),
            pointers: RefCell::default(),
            tester: RefCell::default(),
            spare: RefCell::default(),
        }
    }

    /// The topmost node that gets events. Without one, there are none.
    pub const fn root(&self) -> Option<NodeId> {
        self.root.get()
    }

    /// The application does this by itself for its own boundary: it is the node that was last drawn into the screen.
    pub fn set_root(&self, root: Option<NodeId>) {
        self.root.set(root);
    }

    /// What the mouse should look like after the last event.
    pub fn cursor(&self) -> Cursor {
        self.cursor.borrow().clone()
    }

    /// Sends `pointermove`, `mousemove` and `touchmove` to all interactive nodes, whether the pointer is over them or
    /// not, like `moveOnAll` of PixiJS. Off at first.
    pub fn set_moves_go_to_all(&self, to_all: bool) {
        self.moves_go_to_all.set(to_all);
    }

    /// Whether there are `globalpointermove`, `globalmousemove` and `globaltouchmove`. Applications set
    /// [`EventFeatures::global_moves`](super::EventFeatures::global_moves) instead.
    pub fn set_global_moves(&self, are_on: bool) {
        self.has_global_moves.set(are_on);
    }

    /// Whether there are nodes that may move by themselves. `point` is where the last event was.
    pub(super) fn has_dynamic(&self, scene: &mut Scene, point: Point) -> bool {
        if let Some(has_seen) = self.has_seen_dynamic.get() {
            return has_seen;
        }
        let mut tester = self.tester.borrow_mut();
        let hit = self
            .root
            .get()
            .map(|root| tester.test_all(scene, root, point));
        let has_dynamic = matches!(hit, Some(Ok(hit)) if hit.has_dynamic);
        self.has_seen_dynamic.set(Some(has_dynamic));
        has_dynamic
    }

    /// The node that would get an event at this point.
    pub fn hit_test(&self, scene: &mut Scene, point: Point) -> Option<NodeId> {
        let hit = scene.hit_test(self.root.get()?, point);
        let hit = hit.unwrap_or_default();
        self.has_seen_dynamic.set(Some(hit.has_dynamic));
        hit.target
    }

    /// Sends everything that follows from input of the platform: `from` is a `pointerdown`, `pointermove`, `pointerup`,
    /// `pointerupoutside`, `pointerover`, `pointerout`, `pointerleave`, `wheel` or `contextmenu` with its position. Its
    /// target is found here. Returns whether a handler has called [`FederatedEvent::prevent_default`].
    pub fn map_event(&self, cx: &mut Context<'_>, from: &FederatedEvent) -> bool {
        if self.root.get().is_none() {
            return false;
        }
        match from.kind {
            EventType::PointerDown => self.map_down(cx, from),
            EventType::PointerMove => self.map_move(cx, from),
            EventType::PointerUp => self.map_up(cx, from),
            EventType::PointerUpOutside => self.map_up_outside(cx, from),
            EventType::PointerOver => self.map_over(cx, from),
            EventType::PointerOut | EventType::PointerLeave => self.map_out(cx, from),
            EventType::Wheel | EventType::ContextMenu => {
                let mut event = self.event(cx, from, from.kind);
                self.dispatch(cx, &mut event, from.kind);
                self.release(event)
            }
            kind => {
                log::warn!("{} is no input of a platform", kind.name());
                false
            }
        }
    }

    /// Sends an event to its target: down from the root, and back up.
    pub fn dispatch_event(&self, cx: &mut Context<'_>, event: &mut FederatedEvent) {
        self.dispatch(cx, event, event.kind);
    }

    /// The listeners for `kind` get the event, which is not always of this type itself.
    fn dispatch(&self, cx: &mut Context<'_>, event: &mut FederatedEvent, kind: EventType) {
        event.restart();
        if event.target.is_none() {
            return;
        }
        self.complete_path(cx.scene, event);
        let count = event.path.len();
        event.phase = EventPhase::Capturing;
        for index in 0..count.saturating_sub(1) {
            if !notify_at(cx, event, index, kind) {
                return;
            }
        }
        event.phase = EventPhase::AtTarget;
        if !notify_at(cx, event, count.saturating_sub(1), kind) {
            return;
        }
        event.phase = EventPhase::Bubbling;
        for index in (0..count.saturating_sub(1)).rev() {
            if !notify_at(cx, event, index, kind) {
                return;
            }
        }
    }

    /// Goes from the target up as long as `goes_on` says. Every node is the target of the event once, like `pointerenter`
    /// and `pointerleave` in the DOM, which do not bubble.
    fn climb(
        &self,
        cx: &mut Context<'_>,
        event: &mut FederatedEvent,
        kinds: &[EventType],
        goes_on: impl Fn(NodeId) -> bool,
    ) {
        event.phase = EventPhase::AtTarget;
        for _ in 0..PROPAGATION_LIMIT {
            let Some(node) = event.target.filter(|node| goes_on(*node)) else {
                return;
            };
            self.complete_path(cx.scene, event);
            notify(cx, node, kinds, event);
            event.target = self.above(cx.scene, node);
        }
    }

    /// The parent, but nothing outside of the root.
    fn above(&self, scene: &Scene, node: NodeId) -> Option<NodeId> {
        scene.parent(node).filter(|_| Some(node) != self.root.get())
    }

    /// Makes the path lead to the target.
    fn complete_path(&self, scene: &Scene, event: &mut FederatedEvent) {
        let path = &mut event.path;
        let Some(target) = event.target else {
            path.clear();
            return;
        };
        if path.last() == Some(&target) {
            return;
        }
        if let [.., node, _] = path[..]
            && node == target
        {
            path.pop();
            return;
        }
        path.clear();
        path.push(target);
        let mut node = target;
        while path.len() <= PROPAGATION_LIMIT
            && let Some(parent) = self.above(scene, node)
        {
            path.push(parent);
            node = parent;
        }
        path.reverse();
    }

    /// A new event for the node at the position of `from`.
    fn event(
        &self,
        cx: &mut Context<'_>,
        from: &FederatedEvent,
        kind: EventType,
    ) -> FederatedEvent {
        let target = self.hit_test(cx.scene, from.global);
        self.event_at(cx, from, kind, target)
    }

    /// A new event with the input of another one.
    fn event_at(
        &self,
        cx: &Context<'_>,
        from: &FederatedEvent,
        kind: EventType,
        target: Option<NodeId>,
    ) -> FederatedEvent {
        let event = self.spare.borrow_mut().pop();
        let mut event = event.unwrap_or_else(|| FederatedEvent::new(kind));
        event.copy_input(from);
        event.kind = kind;
        event.time_ms = cx.app.now_ms();
        event.target = target;
        self.complete_path(cx.scene, &mut event);
        event
    }

    /// Keeps the memory of an event. Returns whether the platform should not react to it.
    fn release(&self, event: FederatedEvent) -> bool {
        let is_prevented = event.default_prevented();
        self.spare.borrow_mut().push(event);
        is_prevented
    }

    fn with_pointer<R>(&self, id: i32, action: impl FnOnce(&mut Pointer) -> R) -> R {
        let mut pointers = self.pointers.borrow_mut();
        let index = pointers.iter().position(|pointer| pointer.id == id);
        let index = index.unwrap_or_else(|| {
            pointers.push(Pointer {
                id,
                ..Pointer::default()
            });
            pointers.len() - 1
        });
        action(&mut pointers[index])
    }

    /// Forgets pointers that were lifted long enough ago.
    fn forget_pointers(&self, now_ms: f64) {
        let mut pointers = self.pointers.borrow_mut();
        if pointers.len() > MAX_POINTERS {
            pointers.retain(|pointer| {
                let mut clicks = pointer.clicks.iter();
                pointer.is_over || clicks.any(|(_, click)| now_ms - click.time_ms < CLICK_MS)
            });
        }
    }

    /// What the pointer was over before. Nodes that are gone in the meantime do not count, but those around them do.
    fn last_over(&self, scene: &Scene, id: i32) -> Option<NodeId> {
        self.with_pointer(id, |pointer| mounted(scene, &pointer.over))
    }

    fn pressed(&self, scene: &Scene, from: &FederatedEvent) -> Option<NodeId> {
        self.with_pointer(from.pointer.id, |pointer| {
            let mut presses = pointer.presses.iter();
            let (_, path) = presses.find(|(button, _)| *button == from.button)?;
            mounted(scene, path)
        })
    }

    fn forget_press(&self, from: &FederatedEvent) {
        self.with_pointer(from.pointer.id, |pointer| {
            pointer.presses.retain(|(button, _)| *button != from.button);
        });
    }

    fn set_cursor_of(&self, scene: &Scene, target: Option<NodeId>) {
        let listeners = scene.resources.get::<EventListeners>().ok();
        let new = target.and_then(|node| listeners.as_ref()?.cursor(node));
        let new = new.unwrap_or(&Cursor::Default);
        let mut cursor = self.cursor.borrow_mut();
        if *cursor != *new {
            *cursor = new.clone();
        }
    }

    /// Whether this is what the mouse should look like.
    pub(super) fn has_cursor(&self, cursor: Option<&Cursor>) -> bool {
        cursor == Some(&self.cursor.borrow())
    }

    fn map_down(&self, cx: &mut Context<'_>, from: &FederatedEvent) -> bool {
        let mut event = self.event(cx, from, from.kind);
        self.dispatch(cx, &mut event, EventType::PointerDown);
        let kind = match (from.pointer.kind, from.button) {
            (PointerKind::Touch, _) => EventType::TouchStart,
            (_, 2) => EventType::RightDown,
            _ => EventType::MouseDown,
        };
        self.dispatch(cx, &mut event, kind);
        self.with_pointer(from.pointer.id, |pointer| {
            let mut presses = pointer.presses.iter_mut();
            if let Some((_, path)) = presses.find(|(button, _)| *button == from.button) {
                path.clone_from(&event.path);
            } else {
                pointer.presses.push((from.button, event.path.clone()));
            }
        });
        self.release(event)
    }

    fn map_move(&self, cx: &mut Context<'_>, from: &FederatedEvent) -> bool {
        let (target, interactive) = self.test_move(cx, from.global);
        let mut event = self.event_at(cx, from, from.kind, target);
        let mut is_prevented = false;
        let id = from.pointer.id;
        let is_mouse = from.pointer.kind != PointerKind::Touch;
        let out = self.last_over(cx.scene, id);

        if let Some(out) = out
            && target != Some(out)
        {
            let mut out_event = self.event_at(cx, from, EventType::PointerOut, Some(out));
            self.dispatch(cx, &mut out_event, EventType::PointerOut);
            if is_mouse {
                self.dispatch(cx, &mut out_event, EventType::MouseOut);
            }
            is_prevented |= self.release(out_event);
            // The handlers may have moved the target. PixiJS looks for its path only now.
            event.path.clear();
            self.complete_path(cx.scene, &mut event);
            if !event.path.contains(&out) {
                let mut leave = self.event_at(cx, from, EventType::PointerLeave, Some(out));
                self.climb(cx, &mut leave, leave_kinds(is_mouse), |node| {
                    !event.path.contains(&node)
                });
                is_prevented |= self.release(leave);
            }
        }
        if out != target {
            let mut over = self.event_at(cx, from, EventType::PointerOver, target);
            over.path.clone_from(&event.path);
            self.dispatch(cx, &mut over, EventType::PointerOver);
            if is_mouse {
                self.dispatch(cx, &mut over, EventType::MouseOver);
            }
            is_prevented |= self.release(over);
            // Going back to a node around the last one is not entering it.
            let mut around = out.and_then(|out| self.above(cx.scene, out));
            while around.is_some() && around != target {
                around = around.and_then(|node| self.above(cx.scene, node));
            }
            if around.is_none() {
                let mut enter = self.event_at(cx, from, EventType::PointerEnter, target);
                enter.path.clone_from(&event.path);
                self.climb(cx, &mut enter, enter_kinds(is_mouse), |node| {
                    Some(node) != out
                });
                is_prevented |= self.release(enter);
            }
        }

        let kind = if is_mouse {
            EventType::MouseMove
        } else {
            EventType::TouchMove
        };
        let global = if is_mouse {
            EventType::GlobalMouseMove
        } else {
            EventType::GlobalTouchMove
        };
        if !self.moves_go_to_all.get() {
            self.dispatch(cx, &mut event, EventType::PointerMove);
            self.dispatch(cx, &mut event, kind);
        }
        if is_mouse {
            self.set_cursor_of(cx.scene, event.target);
        }
        let has_global = self.has_global_moves.get();
        let kinds: &[EventType] = match (self.moves_go_to_all.get(), has_global) {
            (false, false) => &[],
            (false, true) => &[EventType::GlobalPointerMove, global],
            (true, false) => &[EventType::PointerMove, kind],
            (true, true) => &[
                EventType::PointerMove,
                kind,
                EventType::GlobalPointerMove,
                global,
            ],
        };
        event.phase = EventPhase::Bubbling;
        self.notify_all(cx, interactive, kinds, &mut event);
        self.with_pointer(id, |pointer| {
            pointer.is_over = true;
            pointer.over.clone_from(&event.path);
        });
        is_prevented | self.release(event)
    }

    /// The target of a movement, and all nodes that want to know of every one. `None` if nobody asks for that.
    ///
    /// The target can differ from that of other events, because PixiJS goes on behind nodes that are not interactive.
    fn test_move(
        &self,
        cx: &mut Context<'_>,
        point: Point,
    ) -> (Option<NodeId>, Option<Vec<NodeId>>) {
        if !self.has_global_moves.get() {
            return (self.hit_test(cx.scene, point), None);
        }
        let Some(root) = self.root.get() else {
            return (None, None);
        };
        let collects = self.moves_go_to_all.get() || self.is_heard(cx, &GLOBAL_MOVES);
        let mut tester = self.tester.borrow_mut();
        let hit = if collects {
            tester.test_all(cx.scene, root, point)
        } else {
            tester.test_target(cx.scene, root, point)
        };
        let Ok(hit) = hit else {
            return (None, None);
        };
        let (target, has_dynamic) = (hit.target, hit.has_dynamic);
        let interactive = collects.then(|| std::mem::take(&mut hit.interactive));
        let is_known = has_dynamic || tester.is_complete();
        self.has_seen_dynamic.set(is_known.then_some(has_dynamic));
        (target, interactive)
    }

    fn is_heard(&self, cx: &Context<'_>, kinds: &[EventType]) -> bool {
        let listeners = cx.scene.resources.get::<EventListeners>();
        self.has_global_moves.get() && listeners.is_ok_and(|listeners| listeners.has_any(kinds))
    }

    /// Sends an event to all nodes that have listeners for it, parents before their children.
    fn notify_all(
        &self,
        cx: &mut Context<'_>,
        interactive: Option<Vec<NodeId>>,
        kinds: &[EventType],
        event: &mut FederatedEvent,
    ) {
        // Somebody may have started listening since the test.
        let mut nodes = match interactive {
            Some(nodes) => nodes,
            None if self.is_heard(cx, kinds) => {
                self.test_move(cx, event.global).1.unwrap_or_default()
            }
            None => return,
        };
        let mut count = nodes.len();
        loop {
            let next = match cx.scene.resources.get::<EventListeners>() {
                Ok(listeners) => listeners.last_hearing(&nodes[..count], kinds),
                Err(_) => None,
            };
            let Some(index) = next else {
                break;
            };
            count = index;
            notify(cx, nodes[index], kinds, event);
        }
        nodes.clear();
        self.tester.borrow_mut().reuse(nodes);
    }

    fn map_over(&self, cx: &mut Context<'_>, from: &FederatedEvent) -> bool {
        self.forget_pointers(cx.app.now_ms());
        let is_mouse = from.pointer.kind != PointerKind::Touch;
        let mut event = self.event(cx, from, from.kind);
        self.dispatch(cx, &mut event, EventType::PointerOver);
        if is_mouse {
            self.dispatch(cx, &mut event, EventType::MouseOver);
        }
        if from.pointer.kind == PointerKind::Mouse {
            self.set_cursor_of(cx.scene, event.target);
        }
        let mut enter = self.event_at(cx, from, EventType::PointerEnter, event.target);
        self.climb(cx, &mut enter, enter_kinds(is_mouse), |_| true);
        self.with_pointer(from.pointer.id, |pointer| {
            pointer.is_over = true;
            pointer.over.clone_from(&event.path);
        });
        self.release(event) | self.release(enter)
    }

    fn map_out(&self, cx: &mut Context<'_>, from: &FederatedEvent) -> bool {
        let id = from.pointer.id;
        let mut is_prevented = false;
        if self.with_pointer(id, |pointer| pointer.is_over) {
            let is_mouse = from.pointer.kind != PointerKind::Touch;
            let out = self.last_over(cx.scene, id);
            // PixiJS looks again if the pointer was over nothing.
            let target = out.or_else(|| self.hit_test(cx.scene, from.global));
            let mut event = self.event_at(cx, from, EventType::PointerOut, target);
            self.dispatch(cx, &mut event, EventType::PointerOut);
            if is_mouse {
                self.dispatch(cx, &mut event, EventType::MouseOut);
            }
            let target = out.or_else(|| self.hit_test(cx.scene, from.global));
            let mut leave = self.event_at(cx, from, EventType::PointerLeave, target);
            self.climb(cx, &mut leave, leave_kinds(is_mouse), |_| true);
            self.with_pointer(id, |pointer| {
                pointer.is_over = false;
                pointer.over.clear();
            });
            is_prevented = self.release(event) | self.release(leave);
        }
        *self.cursor.borrow_mut() = Cursor::Default;
        is_prevented
    }

    fn map_up(&self, cx: &mut Context<'_>, from: &FederatedEvent) -> bool {
        let now = cx.app.now_ms();
        let mut event = self.event(cx, from, from.kind);
        self.dispatch(cx, &mut event, EventType::PointerUp);
        let kind = match (from.pointer.kind, from.button) {
            (PointerKind::Touch, _) => EventType::TouchEnd,
            (_, 2) => EventType::RightUp,
            _ => EventType::MouseUp,
        };
        self.dispatch(cx, &mut event, kind);

        let pressed = self.pressed(cx.scene, from);
        // It was clicked at the closest node around both places.
        let mut clicked = pressed;
        if let Some(pressed) = pressed
            && !event.path.contains(&pressed)
        {
            clicked = Self::notify_outside(cx, pressed, &mut event, true);
            self.forget_press(from);
        }
        let mut is_prevented = false;
        if let Some(target) = clicked {
            let mut click = self.event_at(cx, from, EventType::Click, Some(target));
            click.detail = self.count_click(from, target, now);
            match from.pointer.kind {
                PointerKind::Mouse if from.button == 2 => {
                    self.dispatch(cx, &mut click, EventType::RightClick);
                }
                PointerKind::Mouse => self.dispatch(cx, &mut click, EventType::Click),
                PointerKind::Touch => self.dispatch(cx, &mut click, EventType::Tap),
                PointerKind::Pen => {}
            }
            self.dispatch(cx, &mut click, EventType::PointerTap);
            is_prevented = self.release(click);
        }
        is_prevented | self.release(event)
    }

    /// How often this node was clicked in a row, including this time.
    fn count_click(&self, from: &FederatedEvent, target: NodeId, now_ms: f64) -> u32 {
        self.with_pointer(from.pointer.id, |pointer| {
            let mut clicks = pointer.clicks.iter_mut();
            let last = clicks.find(|(button, _)| *button == from.button);
            let click = |count| Click {
                count,
                target,
                time_ms: now_ms,
            };
            match last {
                Some((_, last)) => {
                    let goes_on = last.target == target && now_ms - last.time_ms < CLICK_MS;
                    *last = click(if goes_on {
                        last.count.saturating_add(1)
                    } else {
                        1
                    });
                    last.count
                }
                None => {
                    pointer.clicks.push((from.button, click(1)));
                    1
                }
            }
        })
    }

    /// Tells a node where a button was pressed, and those around it, that it was released somewhere else. Returns the
    /// first one that contains the other place, and ends there if `ends_around` says so.
    fn notify_outside(
        cx: &mut Context<'_>,
        pressed: NodeId,
        event: &mut FederatedEvent,
        ends_around: bool,
    ) -> Option<NodeId> {
        let kind = match (event.pointer.kind, event.button) {
            (PointerKind::Touch, _) => EventType::TouchEndOutside,
            (_, 2) => EventType::RightUpOutside,
            _ => EventType::MouseUpOutside,
        };
        // Not for an event that went nowhere before, as in PixiJS.
        if event.phase != EventPhase::None {
            event.phase = EventPhase::Bubbling;
        }
        let mut node = Some(pressed);
        for _ in 0..PROPAGATION_LIMIT {
            let current = node?;
            if ends_around && event.path.contains(&current) {
                return node;
            }
            notify(cx, current, &[EventType::PointerUpOutside, kind], event);
            node = cx.scene.parent(current);
        }
        None
    }

    fn map_up_outside(&self, cx: &mut Context<'_>, from: &FederatedEvent) -> bool {
        let pressed = self.pressed(cx.scene, from);
        let mut event = self.event(cx, from, from.kind);
        if let Some(pressed) = pressed {
            Self::notify_outside(cx, pressed, &mut event, false);
            self.forget_press(from);
        }
        self.release(event)
    }
}

const fn leave_kinds(is_mouse: bool) -> &'static [EventType] {
    if is_mouse {
        &[EventType::PointerLeave, EventType::MouseLeave]
    } else {
        &[EventType::PointerLeave]
    }
}

const fn enter_kinds(is_mouse: bool) -> &'static [EventType] {
    if is_mouse {
        &[EventType::PointerEnter, EventType::MouseEnter]
    } else {
        &[EventType::PointerEnter]
    }
}

/// Runs the listeners of a node on the path. Returns whether the event goes on to the next one.
fn notify_at(
    cx: &mut Context<'_>,
    event: &mut FederatedEvent,
    index: usize,
    kind: EventType,
) -> bool {
    if let Some(&node) = event.path.get(index)
        && cx.scene.is_interactive(node)
    {
        notify_as(cx, node, kind, event);
    }
    !event.propagation_stopped()
}

/// Runs the listeners of a node for an event that does not go on by itself. Stopping it has no effect on other nodes.
fn notify(cx: &mut Context<'_>, node: NodeId, kinds: &[EventType], event: &mut FederatedEvent) {
    for &kind in kinds {
        event.restart();
        if cx.scene.is_interactive(node) {
            notify_as(cx, node, kind, event);
        }
    }
}

/// The last node of a path whose connection to the root still exists.
fn mounted(scene: &Scene, path: &[NodeId]) -> Option<NodeId> {
    let (&root, rest) = path.split_first()?;
    if !scene.contains(root) {
        return None;
    }
    let mut last = root;
    for &node in rest {
        if scene.parent(node) != Some(last) {
            break;
        }
        last = node;
    }
    Some(last)
}

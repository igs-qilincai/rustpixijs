use rpixi_core::interface::{MaintainContext, NodeId, SceneError, SharedResource};
use rpixi_core::scene::Scene;
use slotmap::SecondaryMap;

use super::{Cursor, EventPhase, EventType, FederatedEvent};
use crate::app::Context;

/// Reacts to an event. It can change the scene in any way, including its own node and listeners, and draw at once, see
/// [`Context`].
pub type EventHandler = Box<dyn FnMut(&mut Context<'_>, &mut FederatedEvent)>;

/// Identifies a listener. Never used twice in a scene.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ListenerId(u64);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ListenerOptions {
    /// Runs on the way down to the target instead of on the way back.
    pub capture: bool,
    /// Runs only for the first event.
    pub once: bool,
}

struct Listener {
    id: ListenerId,
    kind: EventType,
    options: ListenerOptions,
    /// Empty while it runs.
    handler: Option<EventHandler>,
}

/// The listeners and cursors of all nodes. They are a shared resource of the scene, so that handlers can reach them.
#[derive(Default)]
pub struct EventListeners {
    places: SecondaryMap<NodeId, usize>,
    entries: Vec<Entry>,
    /// How many listeners there are for each type.
    counts: Counts,
    last_id: u64,
    /// The entry that the next frame looks at first.
    next_check: usize,
}

/// What belongs to one node. There are none without any content.
struct Entry {
    node: NodeId,
    /// In the order of their ids.
    listeners: Vec<Listener>,
    /// `None` for [`Cursor::Default`].
    cursor: Option<Cursor>,
}

struct Counts([u32; EventType::COUNT]);

impl Default for Counts {
    fn default() -> Self {
        Self([0; EventType::COUNT])
    }
}

/// How many nodes each frame looks at, to forget those that were deleted. With thousands of them, looking at all would be
/// the only thing that happens in a frame without changes.
const CHECKS: usize = 64;

impl SharedResource for EventListeners {
    fn maintain(&mut self, ctx: &mut MaintainContext<'_>) {
        for _ in 0..CHECKS.min(self.entries.len()) {
            if self.next_check >= self.entries.len() {
                self.next_check = 0;
            }
            if ctx.node_exists(self.entries[self.next_check].node) {
                self.next_check += 1;
            } else {
                self.remove_entry(self.next_check);
            }
        }
    }
}

impl EventListeners {
    fn entry(&self, node: NodeId) -> Option<&Entry> {
        self.entries.get(*self.places.get(node)?)
    }

    fn entry_mut(&mut self, node: NodeId) -> Option<&mut Entry> {
        self.entries.get_mut(*self.places.get(node)?)
    }

    fn entry_or_new(&mut self, node: NodeId) -> &mut Entry {
        let end = self.entries.len();
        let place = self.places.get(node).copied().unwrap_or(end);
        if place == end {
            // This may be the slot of a deleted node, whose entry goes later.
            self.places.insert(node, end);
            self.entries.push(Entry {
                node,
                listeners: Vec::new(),
                cursor: None,
            });
        }
        &mut self.entries[place]
    }

    fn remove_entry(&mut self, place: usize) {
        let entry = self.entries.swap_remove(place);
        self.places.remove(entry.node);
        for listener in entry.listeners {
            self.counts.0[listener.kind as usize] -= 1;
        }
        if let Some(moved) = self.entries.get(place)
            && let Some(moved) = self.places.get_mut(moved.node)
        {
            *moved = place;
        }
    }

    fn remove_if_empty(&mut self, node: NodeId) {
        if let Some(&place) = self.places.get(node)
            && let Some(entry) = self.entries.get(place)
            && entry.listeners.is_empty()
            && entry.cursor.is_none()
        {
            self.remove_entry(place);
        }
    }

    fn add(
        &mut self,
        node: NodeId,
        kind: EventType,
        options: ListenerOptions,
        handler: EventHandler,
    ) -> ListenerId {
        self.last_id += 1;
        let id = ListenerId(self.last_id);
        self.counts.0[kind as usize] += 1;
        self.entry_or_new(node).listeners.push(Listener {
            id,
            kind,
            options,
            handler: Some(handler),
        });
        id
    }

    fn find(&mut self, node: NodeId, id: ListenerId) -> Option<&mut Listener> {
        let listeners = &mut self.entry_mut(node)?.listeners;
        listeners.iter_mut().find(|listener| listener.id == id)
    }

    fn remove(&mut self, node: NodeId, id: ListenerId) -> Option<Listener> {
        let listeners = &mut self.entry_mut(node)?.listeners;
        let index = listeners.iter().position(|listener| listener.id == id)?;
        let listener = listeners.remove(index);
        self.counts.0[listener.kind as usize] -= 1;
        self.remove_if_empty(node);
        Some(listener)
    }

    /// The next listener that is not running, with its handler, which is taken out to run it. Listeners that run once are
    /// removed. `after` and `until` limit its id.
    fn take_next(
        &mut self,
        node: NodeId,
        kind: EventType,
        capture: bool,
        after: ListenerId,
        until: ListenerId,
    ) -> Option<(ListenerId, EventHandler)> {
        let listeners = &mut self.entry_mut(node)?.listeners;
        let listener = listeners.iter_mut().find(|listener| {
            listener.id > after
                && listener.id <= until
                && listener.kind == kind
                && listener.options.capture == capture
                && listener.handler.is_some()
        })?;
        let (id, once) = (listener.id, listener.options.once);
        let handler = listener.handler.take()?;
        if once {
            self.remove(node, id);
        }
        Some((id, handler))
    }

    pub fn has_listeners(&self, node: NodeId, kind: EventType) -> bool {
        self.hears(node, &[kind])
    }

    fn hears(&self, node: NodeId, kinds: &[EventType]) -> bool {
        self.entry(node).is_some_and(|entry| {
            let mut listeners = entry.listeners.iter();
            listeners.any(|listener| kinds.contains(&listener.kind))
        })
    }

    pub(super) fn cursor(&self, node: NodeId) -> Option<&Cursor> {
        self.entry(node)?.cursor.as_ref()
    }

    fn set_cursor(&mut self, node: NodeId, cursor: Cursor) {
        if cursor != Cursor::Default {
            self.entry_or_new(node).cursor = Some(cursor);
        } else if let Some(entry) = self.entry_mut(node) {
            entry.cursor = None;
            self.remove_if_empty(node);
        }
    }

    /// Whether any node has a listener for one of the types.
    pub(super) fn has_any(&self, kinds: &[EventType]) -> bool {
        kinds.iter().any(|kind| self.counts.0[*kind as usize] > 0)
    }

    /// The place of the last node that listens to one of the types.
    pub(super) fn last_hearing(&self, nodes: &[NodeId], kinds: &[EventType]) -> Option<usize> {
        if !self.has_any(kinds) {
            return None;
        }
        nodes.iter().rposition(|node| self.hears(*node, kinds))
    }
}

/// Listening to events of nodes.
pub trait SceneEvents {
    /// Adds a listener for the way back up, after those that are there already. One that is added while an event is at
    /// the same node does not get this event any more.
    fn on(
        &mut self,
        node: NodeId,
        kind: EventType,
        handler: impl FnMut(&mut Context<'_>, &mut FederatedEvent) + 'static,
    ) -> Result<ListenerId, SceneError> {
        self.on_with(node, kind, ListenerOptions::default(), handler)
    }

    /// Like [`SceneEvents::on`], for the way down as well or for one event only.
    fn on_with(
        &mut self,
        node: NodeId,
        kind: EventType,
        options: ListenerOptions,
        handler: impl FnMut(&mut Context<'_>, &mut FederatedEvent) + 'static,
    ) -> Result<ListenerId, SceneError>;

    /// Replaces the handler and keeps the place among the listeners. Returns whether there was such a listener.
    fn replace_handler(
        &mut self,
        node: NodeId,
        id: ListenerId,
        handler: impl FnMut(&mut Context<'_>, &mut FederatedEvent) + 'static,
    ) -> bool;

    /// Removes a listener. It does not run any more, not even for the current event. Returns whether there was
    /// such a listener.
    fn off(&mut self, node: NodeId, id: ListenerId) -> bool;

    /// What the mouse looks like over a node, if the node is interactive. At first it is [`Cursor::Default`], whatever the
    /// nodes around it have.
    ///
    /// ```
    /// # use rpixi::events::{Cursor, SceneEvents};
    /// # fn set(scene: &mut rpixi_core::scene::Scene, button: rpixi_core::interface::NodeId) {
    /// _ = scene.set_cursor(button, Cursor::Pointer);
    /// // The same, by its name in CSS.
    /// _ = scene.set_cursor(button, "pointer");
    /// # }
    /// ```
    fn set_cursor(&mut self, node: NodeId, cursor: impl Into<Cursor>) -> Result<(), SceneError>;

    fn cursor(&self, node: NodeId) -> Cursor;
}

/// The resource, which is created for the first listener.
fn edit_listeners<R>(scene: &mut Scene, edit: impl FnOnce(&mut EventListeners) -> R) -> Option<R> {
    if scene.resources.get::<EventListeners>().is_err() {
        scene.resources.insert(EventListeners::default());
    }
    let listeners = scene.resources.get_mut::<EventListeners>();
    listeners.ok().map(|mut listeners| edit(&mut listeners))
}

impl SceneEvents for Scene {
    fn on_with(
        &mut self,
        node: NodeId,
        kind: EventType,
        options: ListenerOptions,
        handler: impl FnMut(&mut Context<'_>, &mut FederatedEvent) + 'static,
    ) -> Result<ListenerId, SceneError> {
        if !self.contains(node) {
            return Err(SceneError::UnknownNode(node));
        }
        let handler: EventHandler = Box::new(handler);
        let id = edit_listeners(self, |listeners| {
            listeners.add(node, kind, options, handler)
        });
        Ok(id.unwrap_or(ListenerId(0)))
    }

    fn replace_handler(
        &mut self,
        node: NodeId,
        id: ListenerId,
        handler: impl FnMut(&mut Context<'_>, &mut FederatedEvent) + 'static,
    ) -> bool {
        let Ok(mut listeners) = self.resources.get_mut::<EventListeners>() else {
            return false;
        };
        let listener = listeners.find(node, id);
        listener
            .map(|listener| listener.handler = Some(Box::new(handler)))
            .is_some()
    }

    fn off(&mut self, node: NodeId, id: ListenerId) -> bool {
        let Ok(mut listeners) = self.resources.get_mut::<EventListeners>() else {
            return false;
        };
        listeners.remove(node, id).is_some()
    }

    fn set_cursor(&mut self, node: NodeId, cursor: impl Into<Cursor>) -> Result<(), SceneError> {
        if !self.contains(node) {
            return Err(SceneError::UnknownNode(node));
        }
        edit_listeners(self, |listeners| listeners.set_cursor(node, cursor.into()));
        Ok(())
    }

    fn cursor(&self, node: NodeId) -> Cursor {
        let listeners = self.resources.get::<EventListeners>();
        let cursor = listeners.ok().and_then(|all| all.cursor(node).cloned());
        cursor.unwrap_or_default()
    }
}

/// Runs the listeners of a node for the phase that the event is in, in the order in which they were added.
/// At the target, those that capture come first.
///
/// While a handler runs, it is taken out of the scene. Afterwards it is put back, unless its listener or node is
/// gone or it was replaced in the meantime. A handler that causes the same event again is therefore not called
/// recursively.
pub fn notify_listeners(cx: &mut Context<'_>, node: NodeId, event: &mut FederatedEvent) {
    notify_as(cx, node, event.kind, event);
}

/// Runs the listeners for `kind`, which can differ from that of the event.
pub(super) fn notify_as(
    cx: &mut Context<'_>,
    node: NodeId,
    kind: EventType,
    event: &mut FederatedEvent,
) {
    let passes: &[bool] = match event.phase {
        EventPhase::Capturing => &[true],
        EventPhase::AtTarget => &[true, false],
        EventPhase::None | EventPhase::Bubbling => &[false],
    };
    event.current_target = Some(node);
    for &capture in passes {
        let mut last = ListenerId(0);
        let mut until = None;
        let mut done: Option<EventHandler> = None;
        // The node may have been deleted by the handler before.
        while cx.scene.contains(node) {
            let Ok(mut listeners) = cx.scene.resources.get_mut::<EventListeners>() else {
                return;
            };
            if let Some(handler) = done.take()
                && let Some(listener) = listeners.find(node, last)
            {
                listener.handler.get_or_insert(handler);
            }
            if event.immediate_propagation_stopped() {
                return;
            }
            let until = *until.get_or_insert(ListenerId(listeners.last_id));
            let next = listeners.take_next(node, kind, capture, last, until);
            drop(listeners);
            let Some((id, mut handler)) = next else {
                break;
            };
            handler(cx, event);
            last = id;
            done = Some(handler);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use rpixi_core::interface::{
        FrameInput, NodeKind, RenderOptions, RenderTarget, TextureDescriptor,
    };
    use rpixi_render::registry::ManualClock;

    use super::*;
    use crate::app::App;
    use crate::app::testing::TestRenderer;

    #[derive(Clone, Default)]
    struct Log(Rc<RefCell<Vec<&'static str>>>);

    impl Log {
        fn handler(&self, entry: &'static str) -> EventHandler {
            let log = self.0.clone();
            Box::new(move |_, _| log.borrow_mut().push(entry))
        }

        fn take(&self) -> Vec<&'static str> {
            self.0.take()
        }
    }

    const CAPTURE: ListenerOptions = ListenerOptions {
        capture: true,
        once: false,
    };

    fn with_node(test: impl FnOnce(&mut Context<'_>, NodeId, Log)) {
        let mut app = App::with_renderer(TestRenderer::new(), Rc::new(ManualClock::default()));
        app.with(|cx| {
            let node = cx.scene.create(NodeKind::Container);
            test(cx, node, Log::default());
        });
    }

    fn listen(cx: &mut Context<'_>, node: NodeId, handler: EventHandler) -> ListenerId {
        cx.scene.on(node, EventType::Click, handler).unwrap()
    }

    fn click(cx: &mut Context<'_>, node: NodeId, phase: EventPhase) -> FederatedEvent {
        let mut event = FederatedEvent::new(EventType::Click);
        event.phase = phase;
        notify_listeners(cx, node, &mut event);
        event
    }

    #[test]
    fn the_phase_decides_which_listeners_run() {
        with_node(|cx, node, log| {
            listen(cx, node, log.handler("bubble"));
            let handler = log.handler("capture");
            let id = cx.scene.on_with(node, EventType::Click, CAPTURE, handler);
            id.unwrap();
            let once = ListenerOptions {
                once: true,
                ..Default::default()
            };
            let handler = log.handler("once");
            cx.scene
                .on_with(node, EventType::Click, once, handler)
                .unwrap();
            let handler = log.handler("tap");
            cx.scene
                .on_with(node, EventType::Tap, once, handler)
                .unwrap();

            click(cx, node, EventPhase::Capturing);
            assert_eq!(log.take(), ["capture"]);
            click(cx, node, EventPhase::AtTarget);
            assert_eq!(log.take(), ["capture", "bubble", "once"]);
            click(cx, node, EventPhase::Bubbling);
            assert_eq!(log.take(), ["bubble"]);
            click(cx, node, EventPhase::None);
            assert_eq!(log.take(), ["bubble"]);
        });
    }

    #[test]
    fn changes_during_an_event_are_not_lost() {
        with_node(|cx, node, log| {
            let removed = Rc::new(RefCell::new(None));
            let (to_remove, new) = (removed.clone(), log.clone());
            let first = Rc::new(RefCell::new(None));
            let this = first.clone();
            let id = listen(
                cx,
                node,
                Box::new(move |cx, event| {
                    let node = event.current_target.unwrap();
                    assert!(cx.scene.off(node, to_remove.borrow_mut().take().unwrap()));
                    listen(cx, node, new.handler("added"));
                    let this = this.borrow_mut().take().unwrap();
                    let handler = new.handler("replaced");
                    assert!(cx.scene.replace_handler(node, this, handler));
                    // The same event again does not call this handler again.
                    click(cx, node, EventPhase::Bubbling);
                }),
            );
            *first.borrow_mut() = Some(id);
            *removed.borrow_mut() = Some(listen(cx, node, log.handler("removed")));
            listen(cx, node, log.handler("last"));

            click(cx, node, EventPhase::Bubbling);
            // The inner event already sees the replaced and the added one, the outer event does not.
            assert_eq!(log.take(), ["replaced", "last", "added", "last"]);
            click(cx, node, EventPhase::Bubbling);
            assert_eq!(log.take(), ["replaced", "last", "added"]);
            let listeners = cx.scene.resources.get::<EventListeners>().unwrap();
            assert_eq!(listeners.counts.0[EventType::Click as usize], 3);
        });
    }

    #[test]
    fn a_handler_can_delete_its_node() {
        with_node(|cx, node, log| {
            let handler: EventHandler = Box::new(|cx, event| {
                cx.scene.destroy(event.current_target.unwrap()).unwrap();
            });
            listen(cx, node, handler);
            listen(cx, node, log.handler("second"));
            click(cx, node, EventPhase::Bubbling);
            assert_eq!(log.take(), [""; 0]);
            let handler = log.handler("");
            let result = cx.scene.on_with(node, EventType::Click, CAPTURE, handler);
            assert_eq!(result, Err(SceneError::UnknownNode(node)));

            // The next frame forgets its listeners.
            cx.scene.update(&FrameInput {
                root: cx.app.stage(),
                resolution: 1.0,
                delta_ms: 0.0,
            });
            let listeners = cx.scene.resources.get::<EventListeners>().unwrap();
            assert!(!listeners.has_listeners(node, EventType::Click));
        });
    }

    /// Nodes get the places of deleted ones while the listeners of those are still there.
    #[test]
    fn deleted_nodes_are_forgotten_little_by_little() {
        with_node(|cx, kept, log| {
            listen(cx, kept, log.handler("kept"));
            cx.scene.set_cursor(kept, Cursor::Pointer).unwrap();
            let alive = Rc::new(());
            let mut nodes: Vec<_> = (0..300).map(|_| kept).collect();
            for _ in 0..3 {
                for node in &mut nodes {
                    if *node != kept {
                        cx.scene.destroy(*node).unwrap();
                    }
                    *node = cx.scene.create(NodeKind::Container);
                    let held = Rc::clone(&alive);
                    listen(cx, *node, Box::new(move |_, _| _ = &held));
                    cx.scene.set_cursor(*node, Cursor::Wait).unwrap();
                }
            }
            assert_eq!(Rc::strong_count(&alive), 901);
            let mut counts = Vec::new();
            for deletes in [false, true] {
                if deletes {
                    for node in &nodes {
                        cx.scene.destroy(*node).unwrap();
                    }
                }
                for _ in 0..30 {
                    cx.scene.update(&FrameInput {
                        root: cx.app.stage(),
                        resolution: 1.0,
                        delta_ms: 0.0,
                    });
                }
                let listeners = cx.scene.resources.get::<EventListeners>().unwrap();
                let clicks = listeners.counts.0[EventType::Click as usize];
                counts.push((listeners.entries.len(), clicks, Rc::strong_count(&alive)));
            }
            assert_eq!(counts, [(301, 301, 301), (1, 1, 1)]);
            click(cx, kept, EventPhase::Bubbling);
            assert_eq!(log.take(), ["kept"]);
            assert_eq!(cx.scene.cursor(kept), Cursor::Pointer);
            cx.scene.set_cursor(kept, Cursor::Default).unwrap();
            assert_eq!(cx.scene.cursor(kept), Cursor::Default);
        });
    }

    #[test]
    fn stopping_at_once_skips_the_other_listeners() {
        with_node(|cx, node, log| {
            let stop: EventHandler = Box::new(|_, event| event.stop_propagation());
            listen(cx, node, stop);
            let stop: EventHandler = Box::new(|_, event| event.stop_immediate_propagation());
            listen(cx, node, stop);
            listen(cx, node, log.handler("skipped"));
            let event = click(cx, node, EventPhase::Bubbling);
            assert!(event.propagation_stopped() && !event.default_prevented());
            assert_eq!(log.take(), [""; 0]);
        });
    }

    #[test]
    fn a_handler_can_draw_its_own_node() {
        with_node(|cx, node, _| {
            let descriptor = TextureDescriptor::new(8, 8);
            let target = cx.scene.textures.create_target(descriptor).unwrap();
            listen(
                cx,
                node,
                Box::new(move |cx, event| {
                    let options = RenderOptions {
                        target: RenderTarget::texture(target),
                        ..RenderOptions::default()
                    };
                    let node = event.current_target.unwrap();
                    cx.render(node, &options).unwrap();
                }),
            );
            click(cx, node, EventPhase::AtTarget);
            assert!(cx.scene.render_group(node).is_some());
        });
    }
}

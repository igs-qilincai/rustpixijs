use std::collections::HashMap;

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
    /// Those of a node are in the order of their ids.
    nodes: SecondaryMap<NodeId, Vec<Listener>>,
    /// How many listeners there are for each type.
    counts: Counts,
    cursors: HashMap<NodeId, Cursor>,
    last_id: u64,
}

struct Counts([u32; EventType::COUNT]);

impl Default for Counts {
    fn default() -> Self {
        Self([0; EventType::COUNT])
    }
}

impl SharedResource for EventListeners {
    fn maintain(&mut self, ctx: &mut MaintainContext<'_>) {
        let counts = &mut self.counts.0;
        self.nodes.retain(|node, listeners| {
            let exists = ctx.node_exists(node);
            if !exists {
                for listener in listeners {
                    counts[listener.kind as usize] -= 1;
                }
            }
            exists
        });
        self.cursors.retain(|node, _| ctx.node_exists(*node));
    }
}

impl EventListeners {
    fn find(&mut self, node: NodeId, id: ListenerId) -> Option<&mut Listener> {
        let listeners = self.nodes.get_mut(node)?;
        listeners.iter_mut().find(|listener| listener.id == id)
    }

    fn remove(&mut self, node: NodeId, id: ListenerId) -> Option<Listener> {
        let listeners = self.nodes.get_mut(node)?;
        let index = listeners.iter().position(|listener| listener.id == id)?;
        let listener = listeners.remove(index);
        if listeners.is_empty() {
            self.nodes.remove(node);
        }
        self.counts.0[listener.kind as usize] -= 1;
        Some(listener)
    }

    /// Takes the handler out to run it. Listeners that run once are removed.
    fn take(&mut self, node: NodeId, id: ListenerId) -> Option<EventHandler> {
        let listener = self.find(node, id)?;
        if listener.options.once {
            // It stays while it runs already, for an event that another handler sent.
            listener.handler.as_ref()?;
            self.remove(node, id)?.handler
        } else {
            listener.handler.take()
        }
    }

    /// The next listener that is not running, with its handler. `after` and `until` limit its id.
    fn take_next(
        &mut self,
        node: NodeId,
        kind: EventType,
        capture: bool,
        after: ListenerId,
        until: ListenerId,
    ) -> Option<(ListenerId, EventHandler)> {
        let listeners = self.nodes.get(node)?;
        let listener = listeners.iter().find(|listener| {
            listener.id > after
                && listener.id <= until
                && listener.kind == kind
                && listener.options.capture == capture
                && listener.handler.is_some()
        })?;
        let id = listener.id;
        Some((id, self.take(node, id)?))
    }

    pub fn has_listeners(&self, node: NodeId, kind: EventType) -> bool {
        self.hears(node, &[kind])
    }

    fn hears(&self, node: NodeId, kinds: &[EventType]) -> bool {
        let listeners = self.nodes.get(node);
        listeners.is_some_and(|listeners| {
            let mut listeners = listeners.iter();
            listeners.any(|listener| kinds.contains(&listener.kind))
        })
    }

    pub(super) fn cursor(&self, node: NodeId) -> Option<&Cursor> {
        self.cursors.get(&node)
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
        let id = edit_listeners(self, |listeners| {
            listeners.last_id += 1;
            let id = ListenerId(listeners.last_id);
            let listener = Listener {
                id,
                kind,
                options,
                handler: Some(Box::new(handler)),
            };
            if let Some(others) = listeners.nodes.get_mut(node) {
                others.push(listener);
            } else {
                listeners.nodes.insert(node, vec![listener]);
            }
            listeners.counts.0[kind as usize] += 1;
            id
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
        edit_listeners(self, |listeners| match cursor.into() {
            Cursor::Default => listeners.cursors.remove(&node),
            cursor => listeners.cursors.insert(node, cursor),
        });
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
        let until = match cx.scene.resources.get::<EventListeners>() {
            Ok(listeners) => ListenerId(listeners.last_id),
            Err(_) => return,
        };
        // The node may have been deleted by the handler before.
        while !event.immediate_propagation_stopped() && cx.scene.contains(node) {
            let next = match cx.scene.resources.get_mut::<EventListeners>() {
                Ok(mut listeners) => listeners.take_next(node, kind, capture, last, until),
                Err(_) => return,
            };
            let Some((id, mut handler)) = next else {
                break;
            };
            last = id;
            handler(cx, event);
            if cx.scene.contains(node)
                && let Ok(mut listeners) = cx.scene.resources.get_mut::<EventListeners>()
                && let Some(listener) = listeners.find(node, id)
            {
                listener.handler.get_or_insert(handler);
            }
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

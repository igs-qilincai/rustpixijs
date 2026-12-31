use super::Scene;
use super::node::Flags;
use crate::interface::{NodeId, SceneError};

/// Something that happened to a node. It is over when listeners hear of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum NodeEvent {
    /// The node got a parent.
    Added { parent: NodeId },
    /// The node lost its parent.
    Removed { parent: NodeId },
    /// The node got a child at an index.
    ChildAdded { child: NodeId, index: usize },
    /// The node lost a child. The index is where it was, or its place among the removed ones if several were removed at
    /// once.
    ChildRemoved { child: NodeId, index: usize },
    /// The node is gone, and its children do not have a parent.
    Destroyed,
    /// The node itself was hidden or shown, not something around it.
    VisibleChanged { visible: bool },
}

/// What a listener waits for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum NodeEventKind {
    Added,
    Removed,
    ChildAdded,
    ChildRemoved,
    Destroyed,
    VisibleChanged,
}

impl NodeEvent {
    pub const fn kind(&self) -> NodeEventKind {
        match self {
            Self::Added { .. } => NodeEventKind::Added,
            Self::Removed { .. } => NodeEventKind::Removed,
            Self::ChildAdded { .. } => NodeEventKind::ChildAdded,
            Self::ChildRemoved { .. } => NodeEventKind::ChildRemoved,
            Self::Destroyed => NodeEventKind::Destroyed,
            Self::VisibleChanged { .. } => NodeEventKind::VisibleChanged,
        }
    }
}

/// Is told what happened to a node. It can change the scene in any way.
pub type NodeEventHandler = Box<dyn FnMut(&mut Scene, NodeId, &NodeEvent)>;

/// Identifies a listener for [`NodeEvent`]s. Never used twice in a scene.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct NodeListenerId(u64);

struct Listener {
    id: NodeListenerId,
    kind: NodeEventKind,
    /// Empty while it runs.
    handler: Option<NodeEventHandler>,
}

#[derive(Default)]
pub(super) struct Listeners(Vec<Listener>);

impl Scene {
    /// Calls a handler whenever something happens to a node, after those that are there already.
    ///
    /// A handler that causes the same event again is not called for that one.
    pub fn listen(
        &mut self,
        node: NodeId,
        kind: NodeEventKind,
        handler: NodeEventHandler,
    ) -> Result<NodeListenerId, SceneError> {
        let id = NodeListenerId(self.last_listener + 1);
        let entry = self.node_mut(node)?;
        let is_first = !entry.has(Flags::LISTENERS);
        entry.flags.insert(Flags::LISTENERS);
        entry.extras_mut().listeners.0.push(Listener {
            id,
            kind,
            handler: Some(handler),
        });
        self.last_listener += 1;
        self.listening_nodes += usize::from(is_first);
        Ok(id)
    }

    /// Removes a listener. Returns whether there was one.
    pub fn unlisten(&mut self, node: NodeId, id: NodeListenerId) -> bool {
        let Some(entry) = self.nodes.get_mut(node) else {
            return false;
        };
        let Some(extras) = &mut entry.extras else {
            return false;
        };
        let listeners = &mut extras.listeners.0;
        let count = listeners.len();
        listeners.retain(|listener| listener.id != id);
        let is_removed = listeners.len() < count;
        if is_removed && listeners.is_empty() {
            entry.flags.remove(Flags::LISTENERS);
            self.listening_nodes -= 1;
        }
        is_removed
    }

    pub(super) const fn has_listeners(&self) -> bool {
        self.listening_nodes > 0
    }

    pub(super) fn notify(&mut self, node: NodeId, event: &NodeEvent) {
        let Some(entry) = self
            .nodes
            .get(node)
            .filter(|node| node.has(Flags::LISTENERS))
        else {
            return;
        };
        let Some(extras) = &entry.extras else {
            return;
        };
        let listeners = extras.listeners.0.iter();
        let waiting: Vec<_> = listeners
            .filter(|listener| listener.kind == event.kind())
            .map(|listener| listener.id)
            .collect();
        for id in waiting {
            let handler = self
                .listener(node, id)
                .and_then(|entry| entry.handler.take());
            let Some(mut handler) = handler else {
                continue;
            };
            handler(self, node, event);
            if let Some(listener) = self.listener(node, id) {
                listener.handler = Some(handler);
            }
        }
    }

    /// The node does not exist any more.
    pub(super) fn notify_destroyed(&mut self, node: NodeId, listeners: Listeners) {
        for listener in listeners.0 {
            if listener.kind == NodeEventKind::Destroyed
                && let Some(mut handler) = listener.handler
            {
                handler(self, node, &NodeEvent::Destroyed);
            }
        }
    }

    fn listener(&mut self, node: NodeId, id: NodeListenerId) -> Option<&mut Listener> {
        let extras = self.nodes.get_mut(node)?.extras.as_mut()?;
        let mut listeners = extras.listeners.0.iter_mut();
        listeners.find(|listener| listener.id == id)
    }
}

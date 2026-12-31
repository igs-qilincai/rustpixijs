use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::rc::{Rc, Weak};

use super::NodeId;

#[derive(Debug)]
struct Notice {
    node: NodeId,
    queued: Cell<bool>,
    queue: Weak<RefCell<Vec<Rc<Notice>>>>,
}

/// Nodes that were reported as changed by a [`ChangeNotifier`]. The scene empties it before it
/// collects changed views.
#[derive(Clone, Debug, Default)]
pub struct ChangeQueue(Rc<RefCell<Vec<Rc<Notice>>>>);

impl ChangeQueue {
    pub fn notifier(&self, node: NodeId) -> ChangeNotifier {
        ChangeNotifier(Rc::new(Notice {
            node,
            queued: Cell::new(false),
            queue: Rc::downgrade(&self.0),
        }))
    }

    pub fn is_empty(&self) -> bool {
        self.0.borrow().is_empty()
    }

    /// Returns the nodes in the order of their first report and empties the queue.
    pub fn take(&self) -> Vec<NodeId> {
        let notices = std::mem::take(&mut *self.0.borrow_mut());
        notices
            .iter()
            .map(|notice| {
                notice.queued.set(false);
                notice.node
            })
            .collect()
    }
}

/// Marks the view of one node as changed, from anywhere and at any time.
///
/// A view needs it for content that it shares with others and that can change without access to the
/// scene, such as a graphics context or a vertex buffer. It outlives the node and the scene harmlessly.
#[derive(Clone, Debug)]
pub struct ChangeNotifier(Rc<Notice>);

impl ChangeNotifier {
    pub fn node(&self) -> NodeId {
        self.0.node
    }

    pub fn notify(&self) {
        if let Some(queue) = self.0.queue.upgrade()
            && !self.0.queued.replace(true)
        {
            queue.borrow_mut().push(Rc::clone(&self.0));
        }
    }

    fn is_dead(&self) -> bool {
        self.0.queue.strong_count() == 0
    }

    /// The address of the queue stays taken as long as the notifier exists.
    fn target(&self) -> Target {
        (self.0.queue.as_ptr(), self.0.node)
    }
}

type Target = (*const RefCell<Vec<Rc<Notice>>>, NodeId);

/// The views that show a piece of shared content.
///
/// The content calls [`Observers::notify`] whenever it changes. Views subscribe in `prepare` and
/// unsubscribe in `removed`.
#[derive(Debug, Default)]
pub struct Observers(RefCell<Subscriptions>);

#[derive(Debug, Default)]
struct Subscriptions {
    /// In the order in which they subscribed. `None` has unsubscribed.
    entries: Vec<Option<ChangeNotifier>>,
    positions: HashMap<Target, usize>,
}

impl Subscriptions {
    /// Drops the gaps and the notifiers of scenes that are gone.
    fn compact(&mut self) {
        let is_used = |entry: &Option<ChangeNotifier>| {
            let notifier = entry.as_ref();
            notifier.is_some_and(|notifier| !notifier.is_dead())
        };
        if self.entries.iter().all(is_used) {
            return;
        }
        self.entries.retain(is_used);
        let notifiers = self.entries.iter().flatten().enumerate();
        self.positions = notifiers
            .map(|(position, notifier)| (notifier.target(), position))
            .collect();
    }
}

impl Observers {
    /// Does nothing if the node is subscribed already.
    pub fn subscribe(&self, notifier: &ChangeNotifier) {
        let list = &mut *self.0.borrow_mut();
        // Waiting until the list has doubled keeps the average cost constant.
        if list.entries.len() == list.entries.capacity() {
            list.compact();
            list.entries.reserve(list.entries.len() + 1);
        }
        if let Entry::Vacant(position) = list.positions.entry(notifier.target()) {
            position.insert(list.entries.len());
            list.entries.push(Some(notifier.clone()));
        }
    }

    pub fn unsubscribe(&self, notifier: &ChangeNotifier) {
        let list = &mut *self.0.borrow_mut();
        if let Some(position) = list.positions.remove(&notifier.target()) {
            list.entries[position] = None;
        }
    }

    pub fn notify(&self) {
        let list = &mut *self.0.borrow_mut();
        list.compact();
        for observer in list.entries.iter().flatten() {
            observer.notify();
        }
    }

    pub fn len(&self) -> usize {
        self.0.borrow().positions.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

#[cfg(test)]
mod tests {
    use slotmap::SlotMap;

    use super::*;

    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test as test;

    #[test]
    fn a_node_is_queued_once_until_the_queue_is_taken() {
        let mut nodes = SlotMap::<NodeId, ()>::with_key();
        let (a, b) = (nodes.insert(()), nodes.insert(()));
        let queue = ChangeQueue::default();
        let observers = Observers::default();
        observers.subscribe(&queue.notifier(a));
        observers.subscribe(&queue.notifier(b));
        observers.subscribe(&queue.notifier(a));
        assert_eq!(observers.len(), 2);

        observers.notify();
        observers.notify();
        assert_eq!(queue.take(), [a, b]);
        assert_eq!(queue.take(), []);

        observers.unsubscribe(&queue.notifier(a));
        observers.notify();
        assert_eq!(queue.take(), [b]);
    }

    #[test]
    fn many_nodes_keep_their_order() {
        let mut nodes = SlotMap::<NodeId, ()>::with_key();
        let nodes: Vec<_> = (0..100).map(|_| nodes.insert(())).collect();
        let (queue, other) = (ChangeQueue::default(), ChangeQueue::default());
        let observers = Observers::default();
        for node in &nodes {
            observers.subscribe(&queue.notifier(*node));
        }
        // The same node of another scene is another subscriber.
        observers.subscribe(&other.notifier(nodes[0]));
        for node in nodes.iter().step_by(2) {
            observers.unsubscribe(&queue.notifier(*node));
            observers.unsubscribe(&queue.notifier(*node));
        }
        observers.subscribe(&queue.notifier(nodes[0]));
        assert_eq!(observers.len(), 52);
        observers.notify();
        let odd = nodes.iter().skip(1).step_by(2);
        assert!(queue.take().iter().eq(odd.chain(&nodes[..1])));
        assert_eq!(other.take(), [nodes[0]]);
    }

    #[test]
    fn content_that_never_changes_forgets_dropped_scenes() {
        let observers = Observers::default();
        for _ in 0..1000 {
            let queue = ChangeQueue::default();
            observers.subscribe(&queue.notifier(NodeId::default()));
        }
        assert!(observers.len() < 10);
    }

    #[test]
    fn notifying_a_dropped_scene_is_harmless() {
        let queue = ChangeQueue::default();
        let observers = Observers::default();
        observers.subscribe(&queue.notifier(NodeId::default()));
        drop(queue);
        observers.notify();
        assert!(observers.is_empty());
    }
}

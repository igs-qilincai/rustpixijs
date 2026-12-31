use std::cell::{Cell, RefCell};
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

    fn same_target(&self, other: &Self) -> bool {
        self.0.node == other.0.node && Weak::ptr_eq(&self.0.queue, &other.0.queue)
    }
}

/// The views that show a piece of shared content.
///
/// The content calls [`Observers::notify`] whenever it changes. Views subscribe in `prepare` and
/// unsubscribe in `removed`.
#[derive(Debug, Default)]
pub struct Observers(RefCell<Vec<ChangeNotifier>>);

impl Observers {
    /// Does nothing if the node is subscribed already.
    pub fn subscribe(&self, notifier: &ChangeNotifier) {
        let mut observers = self.0.borrow_mut();
        if !observers.iter().any(|other| other.same_target(notifier)) {
            observers.push(notifier.clone());
        }
    }

    pub fn unsubscribe(&self, notifier: &ChangeNotifier) {
        self.0
            .borrow_mut()
            .retain(|other| !other.same_target(notifier));
    }

    pub fn notify(&self) {
        let mut observers = self.0.borrow_mut();
        observers.retain(|observer| !observer.is_dead());
        for observer in &*observers {
            observer.notify();
        }
    }

    pub fn len(&self) -> usize {
        self.0.borrow().len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.borrow().is_empty()
    }
}

#[cfg(test)]
mod tests {
    use slotmap::SlotMap;

    use super::*;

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
    fn notifying_a_dropped_scene_is_harmless() {
        let queue = ChangeQueue::default();
        let observers = Observers::default();
        observers.subscribe(&queue.notifier(NodeId::default()));
        drop(queue);
        observers.notify();
        assert!(observers.is_empty());
    }
}

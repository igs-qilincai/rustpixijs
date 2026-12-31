// Ported from PixiJS v8.24.0 src/scene/container/__tests__/Container.Events.test.ts and the cases about events of
// Container.test.ts (MIT, see THIRD_PARTY_NOTICES.md).

use std::cell::RefCell;
use std::rc::Rc;

use rpixi_core::interface::NodeId;
use rpixi_core::scene::{NodeEvent, NodeEventKind};

use crate::support::World;

const KINDS: [NodeEventKind; 6] = [
    NodeEventKind::Added,
    NodeEventKind::Removed,
    NodeEventKind::ChildAdded,
    NodeEventKind::ChildRemoved,
    NodeEventKind::Destroyed,
    NodeEventKind::VisibleChanged,
];

#[derive(Clone, Default)]
struct Events(Rc<RefCell<Vec<(NodeId, NodeEvent)>>>);

impl Events {
    /// Notes everything that happens to a node.
    fn of<const N: usize>(world: &mut World, nodes: [NodeId; N]) -> Self {
        let events = Self::default();
        for node in nodes {
            for kind in KINDS {
                let list = events.0.clone();
                let handler = Box::new(move |_: &mut _, node, event: &NodeEvent| {
                    list.borrow_mut().push((node, *event));
                });
                world.listen(node, kind, handler).unwrap();
            }
        }
        events
    }

    fn take(&self) -> Vec<(NodeId, NodeEvent)> {
        self.0.take()
    }

    fn count(&self, kind: NodeEventKind) -> usize {
        let events = self.take();
        events
            .iter()
            .filter(|(_, event)| event.kind() == kind)
            .count()
    }
}

/// "should trigger "added", "removed", "childAdded", and "childRemoved" events on itself and children"
#[test]
fn both_sides_hear_of_a_new_and_a_lost_child() {
    let mut world = World::new();
    let [container, child] = world.containers();
    let seen = Rc::new(RefCell::new(Vec::new()));
    for (node, kind) in [
        (child, NodeEventKind::Added),
        (child, NodeEventKind::Removed),
        (container, NodeEventKind::ChildAdded),
        (container, NodeEventKind::ChildRemoved),
    ] {
        let seen = seen.clone();
        let handler = Box::new(
            move |scene: &mut rpixi_core::scene::Scene, node, event: &_| {
                // It is over already.
                let state = (scene.children(container).len(), scene.parent(child));
                seen.borrow_mut().push((node, *event, state));
            },
        );
        world.listen(node, kind, handler).unwrap();
    }
    world.add(container, [child]);
    let after = (1, Some(container));
    let expected = [
        (container, NodeEvent::ChildAdded { child, index: 0 }, after),
        (child, NodeEvent::Added { parent: container }, after),
    ];
    assert_eq!(seen.take(), expected);
    world.detach(child).unwrap();
    let after = (0, None);
    let expected = [
        (
            container,
            NodeEvent::ChildRemoved { child, index: 0 },
            after,
        ),
        (child, NodeEvent::Removed { parent: container }, after),
    ];
    assert_eq!(seen.take(), expected);
}

/// "should trigger removed listeners"
#[test]
fn every_way_to_remove_a_child_is_heard() {
    let mut world = World::new();
    let [container, child] = world.containers();
    let events = Events::of(&mut world, [child]);
    let expected = (child, NodeEvent::Removed { parent: container });
    world.add(container, [child]);
    world.remove_children(container, 0..1).unwrap();
    assert_eq!(events.take()[1..], [expected]);
    world.add(container, [child]);
    world.detach(child).unwrap();
    assert_eq!(events.take()[1..], [expected]);
    world.add(container, [child]);
    world.destroy(child).unwrap();
    assert_eq!(
        events.take()[1..],
        [expected, (child, NodeEvent::Destroyed)]
    );
}

/// "should trigger removed listeners when addChildAt is used"
#[test]
fn only_a_new_parent_counts_as_a_removal() {
    let mut world = World::new();
    let [first, second, sibling, child] = world.containers();
    world.add(second, [sibling]);
    let events = Events::of(&mut world, [child]);
    world.add(first, [child]);
    world.add_child_at(second, child, 1).unwrap();
    assert_eq!(events.count(NodeEventKind::Removed), 1);
    world.add_child_at(second, child, 0).unwrap();
    world.set_child_index(second, child, 1).unwrap();
    assert_eq!(events.take(), []);
    world.add_child_at(first, child, 0).unwrap();
    assert_eq!(events.count(NodeEventKind::Removed), 1);
}

/// "should emit "removed" on child and "childRemoved" on old parent when addChildAt re-parents"
#[test]
fn the_old_parent_hears_first() {
    let mut world = World::new();
    let [first, second, child] = world.containers();
    let events = Events::of(&mut world, [first, second, child]);
    world.add(first, [child]);
    events.take();
    world.add_child_at(second, child, 0).unwrap();
    let expected = [
        (first, NodeEvent::ChildRemoved { child, index: 0 }),
        (child, NodeEvent::Removed { parent: first }),
        (second, NodeEvent::ChildAdded { child, index: 0 }),
        (child, NodeEvent::Added { parent: second }),
    ];
    assert_eq!(events.take(), expected);
    assert_eq!(world.parent(child), Some(second));
}

/// "should not emit "childAdded" or "added" when addChildAt is called with same index in same container",
/// "should not emit "childAdded" or "added" when addChildAt moves child within same container"
#[test]
fn moving_within_a_parent_is_silent() {
    let mut world = World::new();
    let [container, first, second] = world.containers();
    world.add(container, [first, second]);
    let events = Events::of(&mut world, [container, first, second]);
    world.add_child_at(container, first, 0).unwrap();
    assert_eq!(world.children(container), [first, second]);
    world.add_child_at(container, first, 1).unwrap();
    assert_eq!(world.children(container), [second, first]);
    world.add_child(container, second).unwrap();
    world.swap_children(container, first, second).unwrap();
    world.set_child_order(container, &[first, second]).unwrap();
    assert_eq!(events.take(), []);
}

/// "should trigger destroyed listeners", "should trigger destroyed listeners once destruction is complete"
#[test]
fn a_deleted_node_is_gone_when_listeners_hear_of_it() {
    let mut world = World::new();
    let [container, child] = world.containers();
    let seen = Rc::new(RefCell::new(Vec::new()));
    let list = seen.clone();
    let handler = Box::new(move |scene: &mut rpixi_core::scene::Scene, node, _: &_| {
        list.borrow_mut()
            .push((scene.contains(node), scene.parent(node)));
    });
    world
        .listen(child, NodeEventKind::Destroyed, handler)
        .unwrap();
    world.add(container, [child]);
    world.detach(child).unwrap();
    assert_eq!(seen.take(), []);
    world.add(container, [child]);
    world.destroy(child).unwrap();
    assert_eq!(seen.take(), [(false, None)]);
    assert!(world.children(container).is_empty());
}

/// The order follows `Container#destroy`.
#[test]
fn a_parent_is_deleted_before_its_children() {
    let mut world = World::new();
    let [root, parent, first, second] = world.containers();
    world.add(parent, [first, second]);
    world.add(root, [parent]);
    let events = Events::of(&mut world, [parent, first, second]);
    world.destroy(parent).unwrap();
    let removed = |child| (child, NodeEvent::Removed { parent });
    let expected = [
        (
            parent,
            NodeEvent::ChildRemoved {
                child: second,
                index: 0,
            },
        ),
        removed(second),
        (
            parent,
            NodeEvent::ChildRemoved {
                child: first,
                index: 1,
            },
        ),
        removed(first),
        (parent, NodeEvent::Removed { parent: root }),
        (parent, NodeEvent::Destroyed),
        (second, NodeEvent::Destroyed),
        (first, NodeEvent::Destroyed),
    ];
    assert_eq!(events.take(), expected);
}

/// "should emit a visibleChanged event when visibility is changed",
/// "should not emit a visibleChanged event when visibility is set to the same value"
#[test]
fn visibility_is_only_heard_of_when_it_changes() {
    let mut world = World::new();
    let [container, child] = world.containers();
    world.add(container, [child]);
    let events = Events::of(&mut world, [container, child]);
    world.set_visible(container, true).unwrap();
    assert_eq!(events.take(), []);
    for visible in [false, true] {
        world.set_visible(container, visible).unwrap();
        let expected = [(container, NodeEvent::VisibleChanged { visible })];
        assert_eq!(events.take(), expected);
        world.set_visible(container, visible).unwrap();
        assert_eq!(events.take(), []);
    }
}

#[test]
fn listeners_can_be_removed_while_they_run() {
    let mut world = World::new();
    let [container, child] = world.containers();
    let runs = Rc::new(RefCell::new(Vec::new()));
    let ids = Rc::new(RefCell::new(Vec::new()));
    for name in ["first", "second"] {
        let (runs, others) = (runs.clone(), ids.clone());
        let handler = Box::new(move |scene: &mut rpixi_core::scene::Scene, node, _: &_| {
            runs.borrow_mut().push(name);
            for id in others.borrow_mut().drain(..) {
                assert!(scene.unlisten(node, id));
                assert!(!scene.unlisten(node, id));
            }
        });
        let id = world.listen(child, NodeEventKind::Added, handler).unwrap();
        ids.borrow_mut().push(id);
    }
    world.add(container, [child]);
    world.detach(child).unwrap();
    world.add(container, [child]);
    assert_eq!(runs.take(), ["first"]);
}

#[test]
fn listeners_can_change_the_scene_they_hear_of() {
    let mut world = World::new();
    let [root, container, child, other] = world.containers();
    world.add(root, [container]);
    let handler = Box::new(move |scene: &mut rpixi_core::scene::Scene, node, _: &_| {
        scene.add_child(root, other).unwrap();
        // The event of the child comes later, but the child is gone by then.
        scene.destroy(child).unwrap();
        scene.destroy(node).unwrap();
    });
    world
        .listen(container, NodeEventKind::ChildAdded, handler)
        .unwrap();
    let events = Events::of(&mut world, [child]);
    // The scene did what was asked for before the listener ran.
    world.add_child(container, child).unwrap();
    assert_eq!(world.children(root), [other]);
    assert!(!world.contains(container) && !world.contains(child));
    assert_eq!(events.count(NodeEventKind::Added), 0);
    world.frame(root);
}

/// Deleting something while it is being deleted must not go wrong, whoever does it.
#[test]
fn listeners_can_interfere_with_a_deletion() {
    for kind in KINDS {
        let mut world = World::new();
        let [root, parent, child, grandchild, extra] = world.containers();
        world.add(child, [grandchild]);
        world.add(parent, [child]);
        world.add(root, [parent]);
        for node in [parent, child, grandchild] {
            let handler = Box::new(move |scene: &mut rpixi_core::scene::Scene, _, _: &_| {
                _ = scene.destroy(child);
                _ = scene.add_child(parent, extra);
                _ = scene.add_child(root, parent);
                _ = scene.destroy(parent);
            });
            world.listen(node, kind, handler).unwrap();
        }
        world.destroy(parent).unwrap();
        for node in [parent, child, grandchild] {
            assert!(!world.contains(node), "{kind:?}");
        }
        assert!(world.children(root).is_empty(), "{kind:?}");
        world.frame(root);
    }
}

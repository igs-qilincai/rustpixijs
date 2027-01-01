// Ported from PixiJS v8.24.0 src/scene/container/__tests__/getChildByLabel.test.ts (MIT, see THIRD_PARTY_NOTICES.md).

use rpixi_core::graphics::{Graphics, SmoothGraphics};
use rpixi_core::scene::Sprite;

use crate::support::World;

/// "should contain property"
#[test]
fn a_container_has_no_label() {
    let mut world = World::new();
    let node = world.container();
    assert_eq!(world.label(node), None);
    world.set_label(node, "foo").unwrap();
    assert_eq!(world.label(node), Some("foo"));
}

#[test]
fn views_have_a_label_by_default() {
    let mut world = World::new();
    let plain = world.block(0.0, 0.0, 1.0, 1.0);
    let sprite = world.create(Sprite::default());
    let graphics = world.create(Graphics::new());
    // Boxed, as views of other crates are.
    let others = [
        world.create_view(Graphics::new()),
        world.create_view(SmoothGraphics::new()),
    ];
    let nodes = [plain, sprite, graphics, others[0], others[1]];
    let labels = [
        None,
        Some("Sprite"),
        Some("Graphics"),
        Some("Graphics"),
        Some("SmoothGraphics"),
    ];
    assert_eq!(nodes.map(|node| world.label(node)), labels);

    let root = world.container();
    world.add(root, nodes);
    assert_eq!(
        world.child_by_label(root, "SmoothGraphics", false),
        Some(others[1])
    );
    assert_eq!(
        world.children_by_label(root, "Graphics", false),
        [graphics, others[0]]
    );
    world.set_label(graphics, "mine").unwrap();
    assert_eq!(world.label(graphics), Some("mine"));
    assert_eq!(
        world.children_by_label(root, "Graphics", false),
        [others[0]]
    );
}

/// "should correctly find a child by its Label", "should correctly find a indirect child by its Label in deep search"
#[test]
fn children_are_found_by_label() {
    let mut world = World::new();
    let [outer, parent, child] = world.containers();
    world.set_label(child, "foo").unwrap();
    world.add(parent, [child]);
    world.add(outer, [parent]);
    assert_eq!(world.child_by_label(parent, "foo", false), Some(child));
    assert_eq!(world.child_by_label(outer, "foo", false), None);
    assert_eq!(world.child_by_label(outer, "foo", true), Some(child));
}

/// "should return null if Label does not exist"
#[test]
fn other_labels_are_not_found() {
    let mut world = World::new();
    let [root, first, second] = world.containers();
    world.add(root, [first, second]);
    assert_eq!(world.child_by_label(root, "mock-label", true), None);
    world.set_label(root, "mock-label").unwrap();
    // The node itself does not count.
    assert_eq!(world.child_by_label(root, "mock-label", true), None);
}

/// "should return the match highest in the hierarchy"
#[test]
fn those_higher_up_come_first() {
    let mut world = World::new();
    let [stage, root, parent, uncle, target] = world.containers();
    world.add(stage, [root]);
    world.add(root, [parent, uncle]);
    world.add(parent, [target]);
    world.set_label(parent, "mock-parent").unwrap();
    for node in [uncle, target] {
        world.set_label(node, "mock-target").unwrap();
    }
    assert_eq!(
        world.child_by_label(stage, "mock-target", true),
        Some(uncle)
    );
}

/// The order is the one of `getChildrenByLabel`: every match right after its siblings before it, then what is below.
#[test]
fn all_children_with_a_label_can_be_found() {
    let mut world = World::new();
    let [root, a, b, c, below] = world.containers();
    world.add(root, [a, b, c]);
    world.add(a, [below]);
    for (node, label) in [
        (a, "item-1"),
        (b, "other"),
        (c, "item-2"),
        (below, "item-3"),
    ] {
        world.set_label(node, label).unwrap();
    }
    let is_item = |label: &str| label.starts_with("item");
    assert_eq!(world.find_children(root, false, is_item), [a, c]);
    assert_eq!(
        world.find_child(root, true, |label| label == "item-3"),
        Some(below)
    );
    let mut found = world.find_children(root, true, is_item);
    found.sort();
    assert_eq!(found, [a, c, below]);
    assert_eq!(world.children_by_label(root, "other", true), [b]);
}

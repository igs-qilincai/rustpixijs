// Ported from PixiJS v8.24.0 src/scene/container/__tests__/Container.Sort.test.ts, depthSorting.test.ts and the case
// about depth of Container.test.ts (MIT, see THIRD_PARTY_NOTICES.md).

use rpixi_core::interface::NodeId;
use rpixi_core::scene::ChildError;

use crate::support::World;

/// Children of a container with these depths.
fn start<const N: usize>(depths: [f32; N]) -> (World, NodeId, [NodeId; N]) {
    let mut world = World::new();
    let container = world.container();
    let children = depths.map(|z_index| {
        let child = world.container();
        if z_index != 0.0 {
            world.set_z_index(child, z_index).unwrap();
        }
        child
    });
    world.add(container, children);
    assert_eq!(world.children(container), children);
    (world, container, children)
}

/// "should set sortDirty flag to true when adding a new child"
/// The next frame only sorts what is still meant to be sorted.
#[test]
fn sorting_can_be_turned_off_before_the_frame() {
    let mut world = World::new();
    let root = world.container();
    let [first, second] = world.squares();
    world.add(root, [first, second]);
    world.set_z_index(first, 1.0).unwrap();
    world.set_sortable_children(root, false).unwrap();
    world.frame(root);
    assert_eq!(world.children(root), [first, second]);
    assert!(world.sort_dirty(root));
    world.set_sortable_children(root, true).unwrap();
    world.frame(root);
    assert_eq!(world.children(root), [second, first]);
    assert!(!world.sort_dirty(root));

    // Another z index turns it on again.
    world.set_z_index(second, 2.0).unwrap();
    world.set_sortable_children(root, false).unwrap();
    world.frame(root);
    world.set_z_index(second, 3.0).unwrap();
    world.frame(root);
    assert_eq!(world.children(root), [first, second]);
}

#[test]
fn a_new_child_has_to_be_sorted_in_if_the_parent_wants_it() {
    let mut world = World::new();
    let [parent, child] = world.containers();
    world.set_sortable_children(parent, true).unwrap();
    assert!(!world.sort_dirty(parent));
    world.add(parent, [child]);
    assert!(world.sort_dirty(parent));
}

/// "should set sortDirty flag to true when changing a child zIndex", "should reset sortDirty flag",
/// "should not set sortDirty flag to true when the assignment of a child zIndex does not change the zIndex"
#[test]
fn only_another_depth_asks_for_sorting() {
    let mut world = World::new();
    let [parent, child] = world.containers();
    world.add(parent, [child]);
    assert!(!world.sort_dirty(parent));
    world.set_z_index(child, 10.0).unwrap();
    assert!(world.sort_dirty(parent));
    world.sort_children(parent).unwrap();
    assert!(!world.sort_dirty(parent));
    world.set_z_index(child, 10.0).unwrap();
    assert!(!world.sort_dirty(parent));
}

/// "should call sort when at least one child has a zIndex"
#[test]
fn one_depth_is_enough_for_sorting() {
    let (mut world, container, [first, second]) = start([5.0, 0.0]);
    world.sort_children(container).unwrap();
    assert_eq!(world.children(container), [second, first]);
}

/// "should not call sort when children have no zIndex"
#[test]
fn nothing_is_sorted_without_depths() {
    let (mut world, container, children) = start([0.0, 0.0]);
    assert!(!world.sort_dirty(container));
    world.sort_children(container).unwrap();
    assert_eq!(world.children(container), children);
}

/// "should sort children by zIndex value"
#[test]
fn children_are_sorted_by_depth() {
    let (mut world, container, [a, b, c, d]) = start([20.0, 10.0, 15.0, 0.0]);
    world.sort_children(container).unwrap();
    assert_eq!(world.children(container), [d, b, c, a]);
}

/// "should sort children by current array order if zIndex values match"
#[test]
fn equal_depths_keep_their_order() {
    let (mut world, container, [a, b, c, d]) = start([20.0, 20.0, 10.0, 10.0]);
    world.sort_children(container).unwrap();
    assert_eq!(world.children(container), [c, d, a, b]);
}

/// "should sort children in the same way despite being called multiple times"
#[test]
fn sorting_again_changes_nothing() {
    let (mut world, container, children) = start([10.0, 15.0, 5.0, 0.0]);
    let [a, b, c, d] = children;
    for _ in 0..2 {
        world.sort_children(container).unwrap();
        assert_eq!(world.children(container), [d, c, a, b]);
    }
    for child in children {
        world.set_z_index(child, 1.0).unwrap();
    }
    world.sort_children(container).unwrap();
    assert_eq!(world.children(container), [d, c, a, b]);
}

/// "should sort new children added correctly"
#[test]
fn new_children_are_sorted_in() {
    let (mut world, container, [a, b, c]) = start([20.0, 10.0, 15.0]);
    world.sort_children(container).unwrap();
    assert_eq!(world.children(container), [b, c, a]);
    let d = world.container();
    world.add(container, [d]);
    assert_eq!(world.children(container), [b, c, a, d]);
    world.sort_children(container).unwrap();
    assert_eq!(world.children(container), [d, b, c, a]);
}

/// "should sort children after a removal correctly"
#[test]
fn a_removal_keeps_the_order() {
    let (mut world, container, [a, b, c, d]) = start([20.0, 10.0, 15.0, 0.0]);
    world.sort_children(container).unwrap();
    world.detach(c).unwrap();
    assert_eq!(world.children(container), [d, b, a]);
    world.sort_children(container).unwrap();
    assert_eq!(world.children(container), [d, b, a]);
}

/// "should depth sort children correctly", "should update the depth of a container if depth is modified"
#[test]
fn a_depth_makes_the_parent_sortable() {
    let mut world = World::new();
    let root = world.container();
    let [a, b, c] = world.squares();
    world.add(root, [a, b, c]);
    world.frame(root);
    assert!(!world.sortable_children(root) && !world.sort_dirty(root));
    world.set_z_index(c, -1.0).unwrap();
    assert!(world.sortable_children(root) && world.sort_dirty(root));
    world.sort_children(root).unwrap();
    assert!(world.sortable_children(root) && !world.sort_dirty(root));
    assert_eq!(world.children(root), [c, a, b]);
    assert!(world.rebuilds(root));
    world.set_z_index(a, 1.0).unwrap();
    // The next frame sorts by itself.
    assert!(world.rebuilds(root));
    assert_eq!(world.children(root), [c, b, a]);
    assert!(!world.sort_dirty(root));
}

/// "should activate depth sort if a child is added with a zIndex set"
#[test]
fn a_child_with_a_depth_makes_its_new_parent_sortable() {
    let (world, container, _) = start([4.0, 0.0, 0.0]);
    assert!(world.sortable_children(container));
    assert!(world.sort_dirty(container));
}

#[test]
fn children_can_be_sorted_by_anything() {
    let (mut world, container, [a, b, c, d]) = start([0.0; 4]);
    for (child, y) in [(a, 3.0), (b, 1.0), (c, 3.0), (d, 0.0)] {
        world.move_to(child, 0.0, y);
    }
    let by_y = |world: &rpixi_core::scene::Scene, child| world.position(child).y;
    let sort = |world: &mut World| {
        world
            .sort_children_by(container, |scene, a, b| {
                by_y(scene, a).total_cmp(&by_y(scene, b))
            })
            .unwrap();
    };
    sort(&mut world);
    // Those with the same key keep their order.
    assert_eq!(world.children(container), [d, b, a, c]);
    world.set_child_order(container, &[c, a, d, b]).unwrap();
    assert_eq!(world.children(container), [c, a, d, b]);
    world.sort_children_by_key(container, by_y).unwrap();
    assert_eq!(world.children(container), [d, b, c, a]);
    // It happens once and has nothing to do with the depth.
    assert!(!world.sortable_children(container));
}

/// Neither a comparison without sense nor one that is not a number may cause trouble.
#[test]
fn orders_that_contradict_themselves_are_harmless() {
    let (mut world, container, children) = start([0.0; 64]);
    let mut turn = 0_u32;
    world
        .sort_children_by(container, |_, _, _| {
            turn = turn.wrapping_mul(31).wrapping_add(7);
            (turn % 3).cmp(&1)
        })
        .unwrap();
    let mut found = world.children(container).to_vec();
    found.sort();
    assert_eq!(found, children);

    for (index, child) in children.into_iter().enumerate() {
        let depth = if index % 3 == 0 {
            f32::NAN
        } else {
            index as f32
        };
        world.set_z_index(child, depth).unwrap();
    }
    world.sort_children(container).unwrap();
    world.frame(container);
    let mut found = world.children(container).to_vec();
    found.sort();
    assert_eq!(found, children);
}

#[test]
fn a_whole_order_has_to_name_every_child_once() {
    let (mut world, container, [a, b, c]) = start([0.0; 3]);
    let stranger = world.container();
    let error = ChildError::Index { index: 2, count: 3 };
    assert_eq!(world.set_child_order(container, &[a, b]), Err(error));
    let error = ChildError::NotAChild(stranger);
    assert_eq!(
        world.set_child_order(container, &[a, stranger, b]),
        Err(error)
    );
    let result = world.set_child_order(container, &[c, b, c]);
    assert_eq!(result, Err(ChildError::NotAChild(c)));
    assert_eq!(world.children(container), [a, b, c]);
    // Nothing is left behind by the attempts.
    for (index, child) in [a, b, c].into_iter().enumerate() {
        assert_eq!(world.index_of(container, child), index);
    }
    world.set_child_order(container, &[c, a, b]).unwrap();
    assert_eq!(world.children(container), [c, a, b]);
}

/// Changing the order is one change of the structure, however many children move.
#[test]
fn an_order_costs_one_rebuild() {
    let mut world = World::new();
    let (root, group) = (world.container(), world.group());
    let children = world.squares::<5>();
    world.add(group, children);
    world.add(root, [group]);
    world.frame(root);
    let mut order = children;
    order.reverse();
    world.set_child_order(group, &order).unwrap();
    let report = world.frame(root);
    assert_eq!(report.rebuilt_groups, [world.render_group(group).unwrap()]);
    let id = world.render_group(group).unwrap();
    let group_nodes = world.render_groups().get(id).unwrap().instructions.nodes();
    let drawn: Vec<_> = group_nodes.iter().map(|state| state.node).collect();
    assert_eq!(drawn, order);
    // The same order again is no change.
    world.set_child_order(group, &order).unwrap();
    assert!(!world.rebuilds(root));
}

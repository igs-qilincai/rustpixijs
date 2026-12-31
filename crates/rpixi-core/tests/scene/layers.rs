// Ported from PixiJS v8.24.0 src/scene/layers/__tests__/RenderLayer.test.ts (MIT, see THIRD_PARTY_NOTICES.md).

use rpixi_core::interface::{Mask, NodeId, NodeKind, SceneError};
use rpixi_core::scene::RenderLayer;

use crate::support::World;

fn start() -> (World, NodeId, [NodeId; 2]) {
    let mut world = World::new();
    let layer = world.create(RenderLayer::new());
    let containers = world.containers();
    (world, layer, containers)
}

/// "should initialize with default options", "should accept custom options"
#[test]
fn a_layer_is_empty_and_not_sorted_at_first() {
    let layer = RenderLayer::new();
    assert!(!layer.is_sortable());
    assert!(layer.children().is_empty());
    assert!(layer.sortable().is_sortable());
}

/// Upstream replaces the function that would write them.
#[test]
fn a_mask_of_a_layer_does_nothing() {
    let (mut world, layer, [root, _]) = start();
    let [node, mask] = world.squares();
    world.add(root, [layer, node]);
    world.attach_to_layer(layer, node).unwrap();
    world.set_mask(layer, Some(Mask::new(mask))).unwrap();
    world.frame(root);
    assert_eq!(world.count_nodes(root), 1);
    assert_eq!(world.state(node).node, node);
}

/// "should add container to renderLayerChildren", "should not add same container twice",
/// "should remove container from previous layer when adding to new layer"
#[test]
fn a_node_is_in_one_layer_once() {
    let (mut world, layer, [node, _]) = start();
    for _ in 0..2 {
        world.attach_to_layer(layer, node).unwrap();
        assert_eq!(world.layer_children(layer), [node]);
        assert_eq!(world.layer_of(node), Some(layer));
    }
    let other = world.create(RenderLayer::new());
    world.attach_to_layer(other, node).unwrap();
    assert!(world.layer_children(layer).is_empty());
    assert_eq!(world.layer_children(other), [node]);
    assert_eq!(world.layer_of(node), Some(other));
}

/// "should remove container from renderLayerChildren", "should handle removing non-existent container"
#[test]
fn a_node_can_leave_its_layer() {
    let (mut world, layer, [node, _]) = start();
    world.detach_from_layer(node).unwrap();
    world.attach_to_layer(layer, node).unwrap();
    world.detach_from_layer(node).unwrap();
    assert!(world.layer_children(layer).is_empty());
    assert_eq!(world.layer_of(node), None);
}

/// "should remove container from a layer if the child is removed from a parent"
#[test]
fn a_removed_child_leaves_its_layer() {
    let (mut world, layer, [parent, child]) = start();
    world.attach_to_layer(layer, child).unwrap();
    world.add(parent, [child]);
    assert_eq!(world.layer_children(layer), [child]);
    world.detach(child).unwrap();
    assert!(world.layer_children(layer).is_empty());
}

/// "should remove all containers", "should remove all containers in an array"
#[test]
fn a_layer_can_be_emptied() {
    let (mut world, layer, nodes) = start();
    for node in nodes {
        world.attach_to_layer(layer, node).unwrap();
    }
    world.detach_all_from_layer(layer).unwrap();
    assert!(world.layer_children(layer).is_empty());
    assert_eq!(nodes.map(|node| world.layer_of(node)), [None; 2]);
}

/// See docs/DEVIATIONS.md
#[test]
fn nodes_of_an_emptied_layer_are_at_their_own_places_at_once() {
    let mut world = World::new();
    let (root, layer) = (world.group(), world.create(RenderLayer::new()));
    let [first, second] = world.squares();
    world.add(root, [first, second, layer]);
    world.attach_to_layer(layer, first).unwrap();
    world.frame(root);
    let order = |world: &mut World| -> Vec<NodeId> {
        let picture = world.record();
        picture.elements().map(|element| element.node).collect()
    };
    assert_eq!(order(&mut world), [second, first]);
    world.detach_all_from_layer(layer).unwrap();
    world.frame(root);
    assert_eq!(order(&mut world), [first, second]);
}

/// "should sort children by zIndex", "should use custom sort function when provided"
#[test]
fn a_layer_can_be_sorted() {
    let (mut world, layer, [first, second]) = start();
    let by_depth =
        RenderLayer::new().ordered_by(|scene, a, b| scene.z_index(b).total_cmp(&scene.z_index(a)));
    let reversed = world.create(by_depth);
    world.set_z_index(first, 2.0).unwrap();
    world.set_z_index(second, 1.0).unwrap();
    for (layer, order) in [(layer, [second, first]), (reversed, [first, second])] {
        for node in order.into_iter().rev() {
            world.attach_to_layer(layer, node).unwrap();
        }
        world.sort_layer(layer).unwrap();
        assert_eq!(world.layer_children(layer), order);
    }
}

fn drawn(world: &World, owner: NodeId) -> Vec<NodeId> {
    let id = world.render_group(owner).unwrap();
    let instructions = &world.render_groups().get(id).unwrap().instructions;
    instructions
        .nodes()
        .iter()
        .map(|state| state.node)
        .collect()
}

#[test]
fn nodes_are_drawn_where_their_layer_is() {
    let mut world = World::new();
    let [root, parent] = world.containers();
    let [below, a, b, above] = world.squares();
    let layer = world.create(RenderLayer::new());
    world.add(parent, [a, b]);
    world.add(root, [parent, below, layer, above]);
    world.move_to(parent, 5.0, 0.0);
    world.set_alpha(parent, 0.5).unwrap();
    world.attach_to_layer(layer, a).unwrap();
    world.frame(root);
    assert_eq!(drawn(&world, root), [b, below, a, above]);
    // Everything else still comes from the parent.
    assert_eq!(world.state(a).transform.tx, 5.0);
    assert_eq!(world.state(a).alpha, 0.5);
    world.set_visible(parent, false).unwrap();
    world.frame(root);
    assert_eq!(drawn(&world, root), [below, above]);
    world.set_visible(parent, true).unwrap();
    world.detach_from_layer(a).unwrap();
    world.frame(root);
    assert_eq!(drawn(&world, root), [a, b, below, above]);
}

#[test]
fn a_sortable_layer_sorts_itself() {
    let mut world = World::new();
    let root = world.container();
    let [a, b, c] = world.squares();
    let layer = world.create(RenderLayer::new().sortable());
    world.add(root, [a, b, c, layer]);
    for (node, z_index) in [(a, 3.0), (b, 1.0), (c, 2.0)] {
        world.attach_to_layer(layer, node).unwrap();
        world.set_z_index(node, z_index).unwrap();
    }
    world.frame(root);
    assert_eq!(drawn(&world, root), [b, c, a]);
    world.set_z_index(a, 0.0).unwrap();
    world.frame(root);
    assert_eq!(drawn(&world, root), [a, b, c]);
}

/// The setting is that of the layer, which has no children of its own.
#[test]
fn a_layer_can_become_sortable_later() {
    let mut world = World::new();
    let root = world.container();
    let [a, b, c] = world.squares();
    let sortable = world.create(RenderLayer::new().sortable());
    assert!(world.sortable_children(sortable));
    world.set_sortable_children(sortable, false).unwrap();
    assert!(!world.sortable_children(sortable));

    let layer = world.create(RenderLayer::new());
    assert!(!world.sortable_children(layer));
    world.add(root, [a, b, c, layer]);
    for (node, z_index) in [(a, 3.0), (b, 1.0), (c, 2.0)] {
        world.attach_to_layer(layer, node).unwrap();
        world.set_z_index(node, z_index).unwrap();
    }
    world.set_sortable_children(root, false).unwrap();
    world.frame(root);
    assert_eq!(drawn(&world, root), [a, b, c]);
    world.set_sortable_children(layer, true).unwrap();
    assert!(world.sortable_children(layer));
    // As in PixiJS, that happens with the next new instructions.
    assert!(!world.rebuilds(root));
    world.set_z_index(c, 0.0).unwrap();
    world.frame(root);
    assert_eq!(drawn(&world, root), [c, b, a]);
}

/// Without a check, the layer would be drawn again and again in itself.
#[test]
fn a_layer_cannot_contain_itself() {
    let mut world = World::new();
    let [root, parent] = world.containers();
    let layer = world.create(RenderLayer::new());
    let other = world.create(RenderLayer::new());
    world.add(parent, [layer]);
    world.add(root, [parent, other]);
    for node in [layer, parent, root] {
        let result = world.attach_to_layer(layer, node);
        assert_eq!(result, Err(SceneError::Cycle(node)));
    }
    world.attach_to_layer(other, parent).unwrap();
    // The other layer already draws this one.
    let result = world.attach_to_layer(layer, other);
    assert_eq!(result, Err(SceneError::Cycle(other)));
    let result = world.attach_to_layer(root, parent);
    assert_eq!(result, Err(SceneError::NoChildrenAllowed(root)));
    world.frame(root);
}

#[test]
fn a_layer_elsewhere_draws_nothing() {
    let mut world = World::new();
    let [root, elsewhere] = world.containers();
    let node = world.square();
    let layer = world.create(RenderLayer::new());
    world.add(root, [node]);
    world.add(elsewhere, [layer]);
    world.attach_to_layer(layer, node).unwrap();
    world.frame(root);
    assert_eq!(drawn(&world, root), []);
    assert!(matches!(world.kind(layer), Some(NodeKind::RenderLayer(_))));
}

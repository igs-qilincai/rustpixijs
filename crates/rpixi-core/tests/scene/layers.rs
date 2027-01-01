// Ported from PixiJS v8.24.0 src/scene/layers/__tests__/RenderLayer.test.ts (MIT, see THIRD_PARTY_NOTICES.md).

use rpixi_core::bounds::Bounds;
use rpixi_core::interface::{
    CacheOptions, Effects, Filter, FilterProgram, Mask, MaskMethod, NodeId, NodeKind, Payload,
    PipeId, SceneError, Section, SectionKind,
};
use rpixi_core::scene::{RenderLayer, Scene, Sprite};

use crate::support::World;

fn start() -> (World, NodeId, [NodeId; 2]) {
    let mut world = World::new();
    let layer = world.create(RenderLayer::new());
    let containers = world.containers();
    (world, layer, containers)
}

/// All sections of the last frame.
fn sections(world: &World) -> impl Iterator<Item = &Section> {
    let groups = world.render_groups().iter();
    groups.flat_map(|(_, group)| group.instructions.sections())
}

fn corners(bounds: &Bounds) -> [f32; 4] {
    let area = bounds.rectangle();
    [area.left(), area.top(), area.right(), area.bottom()]
}

/// The bounds of all sections with filters, in the coordinates of the group that draws them.
fn filtered(world: &World) -> Vec<[f32; 4]> {
    sections(world)
        .filter(|section| matches!(section.kind, SectionKind::Filter { .. }))
        .map(|section| corners(&section.bounds))
        .collect()
}

fn filter(world: &mut World, node: NodeId) {
    let pipe = FilterProgram::Pipe {
        pipe: PipeId("test"),
        parameters: Payload::new(()),
    };
    let effects = Effects {
        filters: Some([Filter::new(pipe)].into()),
        ..Effects::default()
    };
    world.set_effects(node, effects).unwrap();
}

/// The bounds of everything that has an alpha mask, and those of the masks.
fn masked(world: &World) -> Vec<[[f32; 4]; 2]> {
    sections(world)
        .filter(|section| matches!(section.kind, SectionKind::Mask { .. }))
        .map(|section| [corners(&section.bounds), corners(&section.mask_bounds)])
        .collect()
}

/// As in PixiJS, a filter covers what the layers in it draw, wherever that is.
#[test]
fn filters_around_layers_know_what_these_draw() {
    let (mut world, inner, [elsewhere, filtered_node]) = start();
    let (root, moved) = (world.group(), world.group());
    let outer = world.create(RenderLayer::new());
    let block = world.block(0.0, 0.0, 4.0, 4.0);
    world.add(elsewhere, [block]);
    world.add(filtered_node, [inner]);
    world.add(moved, [elsewhere, filtered_node]);
    world.add(root, [moved, outer]);
    world.move_to(moved, 8.0, 0.0);
    world.move_to(elsewhere, 0.0, 2.0);
    filter(&mut world, filtered_node);
    world.attach_to_layer(inner, block).unwrap();
    world.frame(root);
    assert_eq!(filtered(&world), [[0.0, 2.0, 4.0, 6.0]]);

    // Now it is drawn by another group, in which everything has another place.
    world.attach_to_layer(outer, filtered_node).unwrap();
    world.frame(root);
    assert_eq!(filtered(&world), [[8.0, 2.0, 12.0, 6.0]]);
    world.move_to(moved, 9.0, 0.0);
    world.frame(root);
    assert_eq!(filtered(&world), [[9.0, 2.0, 13.0, 6.0]]);
    world.move_to(elsewhere, 0.0, 3.0);
    world.frame(root);
    assert_eq!(filtered(&world), [[9.0, 3.0, 13.0, 7.0]]);

    // They are measured in every frame, but nobody has to read the instructions again.
    let revisions = |world: &World| -> Vec<_> {
        let groups = world.render_groups().iter();
        groups
            .map(|(_, group)| group.instructions.revision())
            .collect()
    };
    let before = revisions(&world);
    world.frame(root);
    assert_eq!(revisions(&world), before);
}

/// Attaching a node rewrites the instructions of its group and the layer's group. The filters in
/// the group above them also need to know where the node is drawn now.
#[test]
fn filter_bounds_follow_a_node_into_a_layer_and_back() {
    let (mut world, layer, [left, right]) = start();
    let (root, source, target) = (world.group(), world.group(), world.group());
    let first = world.block(0.0, 0.0, 4.0, 4.0);
    let middle = world.block(8.0, 0.0, 4.0, 4.0);
    let last = world.block(16.0, 0.0, 4.0, 4.0);
    world.add(root, [left, right]);
    world.add(left, [source]);
    world.add(right, [target]);
    world.add(source, [first, middle]);
    world.add(target, [layer, last]);
    filter(&mut world, left);
    filter(&mut world, right);
    let original = [[0.0, 0.0, 12.0, 4.0], [16.0, 0.0, 20.0, 4.0]];
    world.frame(root);
    assert_eq!(filtered(&world), original);
    world.attach_to_layer(layer, middle).unwrap();
    world.frame(root);
    assert_eq!(
        filtered(&world),
        [[0.0, 0.0, 4.0, 4.0], [8.0, 0.0, 20.0, 4.0]]
    );
    world.detach_from_layer(middle).unwrap();
    world.frame(root);
    assert_eq!(filtered(&world), original);
}

/// Hide the parent inside a separate group so showing it does not rebuild the filter's instructions.
#[test]
fn filter_bounds_notice_a_layer_child_becoming_visible_elsewhere() {
    let (mut world, layer, [parent, holder]) = start();
    let (root, source, target) = (world.group(), world.group(), world.group());
    let first = world.block(0.0, 0.0, 4.0, 4.0);
    let last = world.block(8.0, 0.0, 4.0, 4.0);
    world.add(root, [source, holder]);
    world.add(source, [parent]);
    world.add(parent, [last]);
    world.add(holder, [first, target]);
    world.add(target, [layer]);
    filter(&mut world, holder);
    world.attach_to_layer(layer, last).unwrap();
    world.set_visible(parent, false).unwrap();
    world.frame(root);
    assert_eq!(filtered(&world), [[0.0, 0.0, 4.0, 4.0]]);
    world.set_visible(parent, true).unwrap();
    world.frame(root);
    assert_eq!(filtered(&world), [[0.0, 0.0, 12.0, 4.0]]);
}

/// A layer or one of its nodes can be a mask for somebody outside the filter.
#[test]
fn filter_bounds_skip_layers_and_layer_children_used_as_masks() {
    for layer_is_mask in [false, true] {
        let (mut world, layer, [holder, _]) = start();
        let root = world.group();
        let first = world.block(0.0, 0.0, 4.0, 4.0);
        let shape = world.block(8.0, 0.0, 4.0, 4.0);
        let user = world.square();
        world.add(root, [holder, shape, user]);
        world.add(holder, [first, layer]);
        filter(&mut world, holder);
        world.attach_to_layer(layer, shape).unwrap();
        let mask = Mask::new(if layer_is_mask { layer } else { shape });
        world.set_mask(user, Some(mask)).unwrap();
        world.frame(root);
        assert_eq!(filtered(&world), [[0.0, 0.0, 4.0, 4.0]]);
    }
}

/// What has an alpha mask is drawn into a texture with the size of these bounds.
#[test]
fn alpha_masks_around_layers_know_what_these_draw() {
    let (mut world, layer, [elsewhere, user]) = start();
    let root = world.group();
    let block = world.block(0.0, 0.0, 4.0, 4.0);
    let texture = world.texture(32, 32);
    let mask = world.create(Sprite::new(texture));
    world.add(elsewhere, [block]);
    world.add(user, [layer]);
    world.add(root, [elsewhere, user, mask]);
    world.move_to(elsewhere, 8.0, 2.0);
    world.attach_to_layer(layer, block).unwrap();
    world.set_mask(user, Some(Mask::new(mask))).unwrap();
    world.frame(root);
    let area = [0.0, 0.0, 32.0, 32.0];
    assert_eq!(masked(&world), [[[8.0, 2.0, 12.0, 6.0], area]]);
    world.move_to(elsewhere, 9.0, 2.0);
    world.frame(root);
    assert_eq!(masked(&world), [[[9.0, 2.0, 13.0, 6.0], area]]);
}

/// Here, the layer draws a part of the mask.
#[test]
fn alpha_masks_can_contain_layers() {
    for layer_is_mask in [false, true] {
        let (mut world, layer, [holder, shapes]) = start();
        let root = world.group();
        let user = world.block(0.0, 0.0, 16.0, 16.0);
        let [inside, moved] = [(); 2].map(|()| world.block(0.0, 0.0, 4.0, 4.0));
        world.add(shapes, [moved]);
        world.add(holder, [inside, layer]);
        world.add(root, [user, shapes, holder]);
        world.move_to(shapes, 8.0, 8.0);
        world.attach_to_layer(layer, moved).unwrap();
        let mask = Mask {
            method: Some(MaskMethod::Alpha),
            ..Mask::new(if layer_is_mask { layer } else { holder })
        };
        world.set_mask(user, Some(mask)).unwrap();
        world.frame(root);
        let start = if layer_is_mask { 8.0 } else { 0.0 };
        let area = [start, start, 12.0, 12.0];
        assert_eq!(masked(&world), [[[0.0, 0.0, 16.0, 16.0], area]]);
    }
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

#[test]
fn filter_bounds_ignore_the_mask_of_a_layer() {
    let (mut world, layer, [root, holder]) = start();
    let node = world.square();
    let mask = world.block(0.0, 0.0, 4.0, 4.0);
    world.add(root, [holder, node, mask]);
    world.add(holder, [layer]);
    filter(&mut world, holder);
    world.attach_to_layer(layer, node).unwrap();
    world.set_mask(layer, Some(Mask::new(mask))).unwrap();
    world.frame(root);
    assert_eq!(filtered(&world), [[0.0, 0.0, 100.0, 100.0]]);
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

/// Unlike a new z index, moving a node is no reason to write any instructions.
fn from_left_to_right() -> RenderLayer {
    let place = |scene: &Scene, node| scene.position(node).x;
    let order = move |scene: &_, a, b| place(scene, a).total_cmp(&place(scene, b));
    RenderLayer::new().sortable().ordered_by(order)
}

/// What is in a layer can come from other render groups, and a mask is drawn in those of its users.
#[test]
fn a_sortable_layer_sorts_itself_wherever_it_is_drawn() {
    let mut world = World::new();
    let [root, mask] = world.containers();
    let [source, holder, first, second] = [(); 4].map(|()| world.group());
    let squares: [_; 4] = world.squares();
    let [below, a, b, content] = squares;
    let [own, shared] = [(); 2].map(|()| world.create(from_left_to_right()));
    let others: [_; 2] = world.squares();
    world.add(root, [source, holder, first, second]);
    world.add(source, squares);
    world.add(source, others);
    world.add(holder, [mask]);
    world.add(mask, [shared]);
    world.add(second, [own]);
    let [user, other_user] = world.squares();
    world.add(first, [user]);
    world.add(second, [other_user]);
    for user in [user, other_user] {
        world.set_mask(user, Some(Mask::new(mask))).unwrap();
    }
    for (layer, nodes) in [(shared, [a, b]), (own, others)] {
        for node in nodes {
            world.attach_to_layer(layer, node).unwrap();
        }
    }
    world.frame(root);
    let inside = |world: &World, owner| -> Vec<NodeId> {
        let nodes = drawn(world, owner).into_iter();
        nodes
            .filter(|node| *node != user && *node != other_user)
            .collect()
    };
    assert_eq!(inside(&world, first), [a, b]);
    assert_eq!(inside(&world, second), [others[0], others[1], a, b]);

    // The next new instructions of one user are enough. The others have to follow, with all of their layers.
    for node in [a, others[0]] {
        world.move_to(node, 1.0, 0.0);
    }
    let new = world.square();
    world.add(first, [new]);
    world.frame(root);
    assert_eq!(inside(&world, first), [b, a, new]);
    assert_eq!(inside(&world, second), [others[1], others[0], b, a]);
    assert_eq!(drawn(&world, source), [below, content]);
}

/// New instructions for what is around a mask do not concern its users.
#[test]
fn a_sortable_layer_waits_for_new_instructions_of_its_users() {
    for has_parent in [true, false] {
        let mut world = World::new();
        let root = world.container();
        let [first, second, mask] = [(); 3].map(|()| world.group());
        let nodes: [_; 2] = world.squares();
        let layer = world.create(from_left_to_right());
        world.add(root, [first, second]);
        world.add(root, nodes);
        world.add(mask, [layer]);
        if has_parent {
            world.set_render_group(mask, false).unwrap();
            world.add(root, [mask]);
        }
        for group in [first, second] {
            let user = world.square();
            world.add(group, [user]);
            world.set_mask(user, Some(Mask::new(mask))).unwrap();
        }
        for node in nodes {
            world.attach_to_layer(layer, node).unwrap();
        }
        world.frame(root);
        world.move_to(nodes[0], 1.0, 0.0);
        let new: [_; 2] = world.squares();
        world.add(root, [new[0]]);
        world.frame(root);
        assert_eq!(world.layer_children(layer), nodes);
        world.add(second, [new[1]]);
        world.frame(root);
        assert_eq!(world.layer_children(layer), [nodes[1], nodes[0]]);
    }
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
    assert_eq!(result, Err(SceneError::NotALayer(root)));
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

/// The layer is in another render group than the container, which only tells those around it.
#[test]
fn a_node_disappears_from_its_layer_with_everything_around_it() {
    let mut world = World::new();
    let root = world.container();
    let group = world.group();
    let container = world.container();
    let node = world.square();
    let layer = world.create(RenderLayer::new());
    world.add(root, [group, layer]);
    world.add(group, [container]);
    world.add(container, [node]);
    world.frame(root);
    world.attach_to_layer(layer, node).unwrap();
    for visible in [true, false, true, false] {
        world.set_visible(container, visible).unwrap();
        world.frame(root);
        assert_eq!(drawn(&world, root).contains(&node), visible);
        let bounds = world.fast_global_bounds(layer, true).unwrap();
        assert_eq!(bounds.is_empty(), !visible);
    }
}

/// As in PixiJS, only the nodes around the layer count.
#[test]
fn a_hidden_layer_draws_its_nodes() {
    let hide: [fn(&mut World, NodeId, bool); 3] = [
        |world, node, is_hidden| world.set_visible(node, !is_hidden).unwrap(),
        |world, node, is_hidden| world.set_renderable(node, !is_hidden).unwrap(),
        |world, node, is_hidden| world.set_culled(node, is_hidden).unwrap(),
    ];
    for hide in hide {
        for is_early in [false, true] {
            let mut world = World::new();
            let [root, holder] = world.containers();
            let node = world.square();
            let layer = world.create(RenderLayer::new());
            world.add(root, [node, holder]);
            world.add(holder, [layer]);
            world.attach_to_layer(layer, node).unwrap();
            if !is_early {
                world.frame(root);
            }
            hide(&mut world, layer, true);
            assert!(!world.is_renderable(layer));
            assert_eq!(world.rebuilds(root), is_early);
            assert_eq!(drawn(&world, root), [node]);
            for is_hidden in [true, false] {
                hide(&mut world, holder, is_hidden);
                world.frame(root);
                assert_eq!(drawn(&world, root).is_empty(), is_hidden);
            }
            hide(&mut world, node, true);
            world.frame(root);
            assert_eq!(drawn(&world, root), []);
        }
    }
}

/// PixiJS also draws them at the place of the inner layer.
#[test]
fn a_layer_in_a_layer_draws_its_nodes_once() {
    let mut world = World::new();
    let [root, holder] = world.containers();
    let [node, other] = world.squares();
    let [inner, outer] = [(); 2].map(|()| world.create(RenderLayer::new()));
    world.add(root, [node, holder, other, outer]);
    world.add(holder, [inner]);
    world.attach_to_layer(inner, node).unwrap();
    world.attach_to_layer(outer, inner).unwrap();
    world.set_visible(inner, false).unwrap();
    world.frame(root);
    assert_eq!(drawn(&world, root), [other, node]);
    // For these bounds, it is at both places, as in PixiJS.
    for around in [holder, outer] {
        let bounds = world.fast_global_bounds(around, true).unwrap();
        assert!(!bounds.is_empty());
    }
}

/// PixiJS draws the child a second time with its parent.
#[test]
fn a_child_in_the_layer_of_its_parent_is_drawn_once() {
    for is_first in [false, true] {
        for has_group in [false, true] {
            let mut world = World::new();
            let [root, between] = world.containers();
            let [parent, child, other] = world.squares();
            let layer = world.create(RenderLayer::new());
            world.add(root, [parent, layer, other]);
            world.add(parent, [between]);
            world.add(between, [child]);
            world.set_render_group(child, has_group).unwrap();
            let mut expected = [parent, child];
            if is_first {
                expected.reverse();
            }
            for node in expected {
                world.attach_to_layer(layer, node).unwrap();
            }
            world.frame(root);
            let order = |world: &mut World| -> Vec<_> {
                let order = world.record().order();
                order.into_iter().map(|(node, _)| node).collect()
            };
            assert_eq!(order(&mut world), [expected[0], expected[1], other]);

            world.detach_from_layer(child).unwrap();
            world.frame(root);
            assert_eq!(order(&mut world), [parent, child, other]);
        }
    }
}

/// Layers in layers, with a square and its parent in each of them. Returns the root and the squares.
fn nested(world: &mut World, levels: usize) -> (NodeId, Vec<NodeId>) {
    let root = world.container();
    let mut around = root;
    let squares = (0..levels).map(|_| {
        let parent = world.container();
        let square = world.square();
        let layer = world.create(RenderLayer::new());
        world.add(around, [parent, layer]);
        world.add(parent, [square]);
        world.move_to(square, 1.0, 0.0);
        for node in [parent, square] {
            world.attach_to_layer(layer, node).unwrap();
        }
        around = square;
        square
    });
    let squares = squares.collect();
    (root, squares)
}

/// In PixiJS, every level doubles what is drawn and measured.
#[test]
fn layers_in_layers_do_not_multiply_their_nodes() {
    let mut world = World::new();
    let (root, squares) = nested(&mut world, 18);
    world.frame(root);
    assert_eq!(world.count_nodes(root), squares.len());
    assert_eq!(drawn(&world, root), squares);

    // This would take forever.
    let mut world = World::new();
    let (root, squares) = nested(&mut world, 64);
    world.frame(root);
    assert_eq!(drawn(&world, root), squares);
    for node in [root, squares[0]] {
        let bounds = world.fast_global_bounds(node, true).unwrap();
        assert_eq!(bounds, world.global_bounds(node).unwrap());
        assert!(bounds.width() > 64.0);
    }
}

/// As in PixiJS, both places of the child count. The layer draws the child where it is, and not where its render group
/// would be around it.
#[test]
fn fast_bounds_count_a_child_with_its_parent_and_in_their_layer() {
    let mut world = World::new();
    let root = world.container();
    let parent = world.container();
    let group = world.group();
    let holder = world.container();
    let square = world.square();
    let layer = world.create(RenderLayer::new());
    world.add(root, [parent, layer]);
    world.add(parent, [group]);
    world.add(group, [holder]);
    world.add(holder, [square]);
    world.move_to(group, 100.0, 0.0);
    let bounds = |world: &World, node| {
        let bounds = world.fast_global_bounds(node, true).unwrap();
        (bounds.min_x, bounds.max_x)
    };
    world.attach_to_layer(layer, holder).unwrap();
    world.frame(root);
    let expected = bounds(&world, layer);
    assert!(expected.0 >= 100.0);
    world.attach_to_layer(layer, parent).unwrap();
    world.frame(root);
    for node in [root, layer] {
        assert_eq!(bounds(&world, node), expected);
    }
}

/// A layer draws nodes of other render groups where they are, so a filter around it has to cover them there.
#[test]
fn filters_around_layers_find_nodes_of_other_groups() {
    let (mut world, layer, [holder, _]) = start();
    let (root, source, target) = (world.group(), world.group(), world.group());
    let block = world.block(0.0, 0.0, 4.0, 4.0);
    world.add(root, [source, target]);
    world.add(source, [block]);
    world.add(target, [holder]);
    world.add(holder, [layer]);
    world.move_to(source, 16.0, 0.0);
    world.move_to(target, 0.0, 8.0);
    filter(&mut world, holder);
    world.attach_to_layer(layer, block).unwrap();
    world.frame(root);
    assert_eq!(filtered(&world), [[16.0, -8.0, 20.0, -4.0]]);
    world.move_to(source, 17.0, 0.0);
    world.frame(root);
    assert_eq!(filtered(&world), [[17.0, -8.0, 21.0, -4.0]]);
}

/// Its nodes are only drawn as a part of the mask.
#[test]
fn a_hidden_layer_is_a_mask() {
    for has_parent in [false, true] {
        let mut world = World::new();
        let [root, holder] = world.containers();
        let [node, shape] = world.squares();
        let layer = world.create(RenderLayer::new());
        world.add(root, [node, holder]);
        world.add(holder, [shape]);
        if has_parent {
            world.add(holder, [layer]);
        }
        world.attach_to_layer(layer, shape).unwrap();
        world.set_visible(layer, false).unwrap();
        world.set_mask(node, Some(Mask::new(layer))).unwrap();
        world.frame(root);
        assert_eq!(drawn(&world, root), [node, shape]);
    }
}

/// As in PixiJS, the group is ignored. It would hide the nodes here, because nothing of the layer itself can be seen.
#[test]
fn a_layer_is_no_render_group() {
    let mut world = World::new();
    let root = world.container();
    let node = world.square();
    let layer = world.create(RenderLayer::new());
    world.add(root, [node, layer]);
    world.attach_to_layer(layer, node).unwrap();
    world.set_scale(layer, (0.0, 0.0)).unwrap();
    world.set_alpha(layer, 0.0).unwrap();
    let check = |world: &mut World| {
        world.frame(root);
        assert!(world.render_group(layer).is_none());
        assert_eq!(world.group_of(node), world.render_group(root).unwrap());
        assert_eq!(world.state(node).alpha, 1.0);
    };
    world.set_render_group(layer, true).unwrap();
    check(&mut world);
    let options = CacheOptions::default();
    world.set_cache(layer, Some(options)).unwrap();
    check(&mut world);

    // It needs one as the root of a frame, but only there.
    world.frame(layer);
    assert_eq!(drawn(&world, layer), []);
    world.set_cache(layer, Some(options)).unwrap();
    assert!(world.cache(layer).is_none());
    check(&mut world);
}

/// It draws itself where the other one is.
#[test]
fn a_sortable_layer_in_a_layer() {
    let mut world = World::new();
    let root = world.container();
    let [source, first, second] = [(); 3].map(|()| world.group());
    let [a, b] = world.squares();
    let inner = world.create(from_left_to_right());
    let outer = world.create(RenderLayer::new());
    let holder = world.container();
    world.add(root, [source, first, second]);
    world.add(source, [a, b]);
    world.add(first, [holder]);
    world.add(holder, [inner]);
    world.add(second, [outer]);
    world.attach_to_layer(outer, holder).unwrap();
    for node in [a, b] {
        world.attach_to_layer(inner, node).unwrap();
    }
    world.frame(root);
    assert_eq!(drawn(&world, second), [a, b]);
    world.move_to(a, 1.0, 0.0);
    let new = world.square();
    world.add(second, [new]);
    world.frame(root);
    assert_eq!(drawn(&world, second), [b, a, new]);
}

/// Everything in a layer counts for the depth of what is around the layer, even if it was attached before.
#[test]
fn what_grows_in_a_layer_counts() {
    let mut world = World::new();
    let top = world.container();
    let layer = world.create(RenderLayer::new());
    let source = world.container();
    world.add(top, [layer]);
    let mut last = world.container();
    world.add(source, [last]);
    world.attach_to_layer(layer, last).unwrap();
    let mut above = top;
    for _ in 0..200 {
        let outer = world.group();
        world.add(outer, [above]);
        above = outer;
    }
    let is_refused = (0..200).any(|_| {
        let inner = world.group();
        let result = world.add_child(last, inner);
        last = inner;
        result.is_err()
    });
    assert!(is_refused);
}

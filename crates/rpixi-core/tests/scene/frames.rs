//! What frames cost, and what they refuse.

use std::time::{Duration, Instant};

use rpixi_core::interface::{Mask, NodeId, SceneError};
use rpixi_core::scene::{MAX_DEPTH, RenderLayer};

use crate::support::World;

/// 300 containers with 100 squares each.
fn large_scene() -> (World, NodeId, Vec<NodeId>) {
    let mut world = World::new();
    let root = world.container();
    let containers: [_; 300] = world.containers();
    world.add(root, containers);
    for container in containers {
        let squares: [_; 100] = world.squares();
        world.add(container, squares);
    }
    (world, root, containers.to_vec())
}

fn time(run: impl FnOnce()) -> Duration {
    let start = Instant::now();
    run();
    start.elapsed()
}

/// Handlers of events and of the ticker can draw a part of the scene, or something else, between two frames.
#[test]
fn roots_can_take_turns_without_any_work() {
    for is_inside in [true, false] {
        let (mut world, root, containers) = large_scene();
        let small = if is_inside {
            containers[7]
        } else {
            let node = world.container();
            let square = world.square();
            world.add(node, [square]);
            node
        };
        let first = time(|| {
            world.frame(root);
        });
        world.frame(small);
        // The small root got a render group of its own.
        world.frame(root);
        let turns = time(|| {
            for _ in 0..50 {
                for root in [small, root] {
                    let report = world.frame(root);
                    assert!(report.rebuilt_groups.is_empty());
                    assert!(report.updated_views.is_empty());
                }
            }
        });
        // Walking over the large scene once per turn would take many times as long.
        assert!(turns < first, "{turns:?} {first:?}");

        // Changes reach both, whoever comes first.
        let square = world.children(small)[0];
        world.move_to(square, 5.0, 0.0);
        assert!(!world.rebuilds(small));
        assert_eq!(world.state(square).transform.tx, 5.0);
        assert!(!world.rebuilds(root));
        assert_eq!(world.state(square).transform.tx, 5.0);
        world.set_visible(square, false).unwrap();
        assert_eq!(
            world.frame(root).rebuilt_groups.len(),
            usize::from(is_inside)
        );
        assert_eq!(
            world.frame(small).rebuilt_groups.len(),
            usize::from(!is_inside)
        );
    }
}

#[test]
fn a_static_scene_is_not_walked() {
    let (mut world, root, containers) = large_scene();
    let first = time(|| {
        world.frame(root);
    });
    let frames = time(|| {
        for step in 0..50 {
            world.move_to(containers[0], step as f32, 0.0);
            assert!(!world.rebuilds(root));
        }
    });
    assert!(frames < first, "{frames:?} {first:?}");
}

/// Nodes inside each other, starting with the outermost.
fn chain(world: &mut World, length: u32) -> Vec<NodeId> {
    let nodes: Vec<_> = (0..length).map(|_| world.container()).collect();
    for pair in nodes.windows(2) {
        world.add(pair[0], [pair[1]]);
    }
    nodes
}

#[test]
fn children_masks_and_layers_cannot_be_nested_without_end() {
    // This many levels can be below a node.
    let mut world = World::new();
    let nodes = chain(&mut world, MAX_DEPTH + 1);
    let last = nodes[nodes.len() - 1];
    let other = world.container();
    assert_eq!(
        world.add_child(last, other),
        Err(SceneError::TooDeep(other))
    );
    assert_eq!(world.parent(other), None);
    let mask = Some(Mask::new(other));
    assert_eq!(world.set_mask(last, mask), Err(SceneError::TooDeep(other)));
    assert!(world.mask(last).is_none());
    world.frame(nodes[0]);

    // Chains do not have to be built from one end to the other.
    let half = chain(&mut world, MAX_DEPTH / 2);
    let top = world.container();
    world.add(top, [half[0]]);
    let middle = nodes[nodes.len() / 2];
    assert_eq!(world.add_child(middle, top), Err(SceneError::TooDeep(top)));
    world.detach(half[0]).unwrap();
    world.add(top, [other]);
    world.add(middle, [top]);
    world.frame(nodes[0]);

    // Everything in a layer counts as being in it.
    let layer = world.create(RenderLayer::new());
    let user = world.container();
    world.set_mask(user, Some(Mask::new(layer))).unwrap();
    let long = chain(&mut world, MAX_DEPTH - 1);
    world.attach_to_layer(layer, long[0]).unwrap();
    let too_long = chain(&mut world, MAX_DEPTH);
    let result = world.attach_to_layer(layer, too_long[0]);
    assert!(matches!(result, Err(SceneError::TooDeep(_))), "{result:?}");
    assert_eq!(world.layer_children(layer), [long[0]]);

    // What is gone does not count any more.
    world.detach(nodes[1]).unwrap();
    world.add(nodes[0], [other]);
    world.add(other, [half[0]]);
    world.destroy(nodes[0]).unwrap();
    world.destroy(nodes[1]).unwrap();
}

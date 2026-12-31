// Ported from PixiJS v8.24.0 src/scene/container/__tests__/getGlobalFastBounds.test.ts (MIT, see
// THIRD_PARTY_NOTICES.md).

use rpixi_core::interface::{Mask, NodeId};
use rpixi_core::scene::RenderLayer;
use rpixi_core::shapes::Rectangle;

use crate::support::{Random, World, assert_bounds, assert_near};

const NOTHING: Option<[f32; 4]> = None;
const SQUARE: [f32; 4] = [0.0, 0.0, 100.0, 100.0];

#[track_caller]
fn assert_fast(
    world: &World,
    node: NodeId,
    with_layers: bool,
    expected: impl Into<Option<[f32; 4]>>,
) {
    let bounds = world.fast_global_bounds(node, with_layers).unwrap();
    assert_bounds(&bounds, expected);
}

/// A square in a container in a render group.
fn start(nested_group: bool) -> (World, [NodeId; 3]) {
    let mut world = World::new();
    let (root, container, child) = (world.group(), world.container(), world.square());
    world.set_render_group(container, nested_group).unwrap();
    world.add(container, [child]);
    world.add(root, [container]);
    (world, [root, container, child])
}

/// "should measure correctly", "should measure correctly with transforms",
/// "should measure correctly with nested layer groups transforms"
#[test]
fn fast_bounds_include_all_transforms() {
    for nested_group in [false, true] {
        let (mut world, [root, container, child]) = start(nested_group);
        world.frame(root);
        assert_fast(&world, root, false, SQUARE);
        world.move_to(container, 100.0, 0.0);
        world.frame(root);
        for node in [root, container, child] {
            assert_fast(&world, node, false, [100.0, 0.0, 200.0, 100.0]);
        }
        world.move_to(child, -100.0, 0.0);
        world.frame(root);
        for node in [root, container, child] {
            assert_fast(&world, node, false, SQUARE);
        }
    }
}

/// "should measure correctly multiple children", with the corrected values of docs/DEVIATIONS.md
#[test]
fn a_nested_render_group_counts_once() {
    let (mut world, [root, container, _]) = start(true);
    let [second, third] = world.squares();
    world.move_to(second, 0.0, 100.0);
    world.move_to(container, 100.0, 0.0);
    world.add(container, [second]);
    world.frame(root);
    assert_fast(&world, container, false, [100.0, 0.0, 200.0, 200.0]);
    world.move_to(third, -200.0, 0.0);
    world.add(container, [third]);
    world.frame(root);
    assert_fast(&world, root, false, [-100.0, 0.0, 200.0, 200.0]);
}

/// "should measure correctly with visibility"
#[test]
fn hidden_nodes_have_no_fast_bounds() {
    let (mut world, [root, container, child]) = start(true);
    world.set_visible(child, false).unwrap();
    world.frame(root);
    for node in [root, container, child] {
        assert_fast(&world, node, false, NOTHING);
    }
}

/// "should measure with effects correctly". The effect of PixiJS that enlarges bounds has no counterpart.
#[test]
fn masks_limit_fast_bounds() {
    let (mut world, [root, container, child]) = start(false);
    let large = world.block(-10.0, -10.0, 120.0, 120.0);
    world.add(container, [large]);
    world.frame(root);
    assert_fast(&world, root, false, [-10.0, -10.0, 110.0, 110.0]);
    world.set_mask(large, Some(Mask::new(child))).unwrap();
    world.frame(root);
    assert_fast(&world, root, false, SQUARE);
}

/// "should addMaskBounds correctly with existing bounds"
#[test]
fn a_masked_node_does_not_limit_its_siblings() {
    let mut world = World::new();
    let (root, masked) = (world.group(), world.container());
    let background = world.block(0.0, 0.0, 500.0, 500.0);
    let mask = world.block(100.0, 100.0, 100.0, 100.0);
    world.add(root, [background, masked, mask]);
    world.move_to(masked, 50.0, 50.0);
    world.set_mask(masked, Some(Mask::new(mask))).unwrap();
    world.frame(root);
    assert_fast(&world, root, false, [0.0, 0.0, 500.0, 500.0]);
}

/// "should get global bounds correctly with a render group"
#[test]
fn fast_bounds_include_the_scale_of_render_groups() {
    let mut world = World::new();
    let (root, middle, group) = (world.group(), world.container(), world.group());
    let child = world.square();
    world.set_scale(group, (2.0, 2.0)).unwrap();
    world.move_to(group, 50.0, 0.0);
    world.move_to(child, 100.0, 0.0);
    world.add(group, [child]);
    world.add(middle, [group]);
    world.add(root, [middle]);
    world.frame(root);
    assert_eq!(world.drawn_at(child), [250.0, 0.0]);
    for node in [root, middle, group, child] {
        assert_fast(&world, node, false, [250.0, 0.0, 450.0, 200.0]);
    }
}

/// "should get global bounds correctly if a container has boundsArea specified",
/// "should get global bounds correctly if a containers children has boundsArea specified"
#[test]
fn a_bounds_area_replaces_the_content() {
    let mut world = World::new();
    let (root, child) = (world.group(), world.container());
    let area = Some(Rectangle::new(0.0, 0.0, 500.0, 500.0));
    world.set_bounds_area(root, area).unwrap();
    world.frame(root);
    assert_fast(&world, root, false, [0.0, 0.0, 500.0, 500.0]);
    world.set_bounds_area(root, None).unwrap();
    world.set_bounds_area(child, area).unwrap();
    world.set_scale(child, (0.5, 0.5)).unwrap();
    world.add(root, [child]);
    world.frame(root);
    assert_fast(&world, root, false, [0.0, 0.0, 250.0, 250.0]);
}

/// "should respect render layers when factorRenderLayers is true"
#[test]
fn nodes_in_layers_can_be_left_out() {
    let mut world = World::new();
    let (root, container) = (world.group(), world.container());
    let layers = [(); 2].map(|()| world.create(RenderLayer::new()));
    let [first, second] = world.squares();
    world.move_to(second, 200.0, 0.0);
    world.add(container, [first, second]);
    world.add(root, [container, layers[0], layers[1]]);
    world.frame(root);
    for with_layers in [false, true] {
        assert_fast(&world, container, with_layers, [0.0, 0.0, 300.0, 100.0]);
    }
    world.attach_to_layer(layers[0], first).unwrap();
    world.attach_to_layer(layers[1], second).unwrap();
    assert_fast(&world, container, true, NOTHING);
    assert_fast(&world, container, false, [0.0, 0.0, 300.0, 100.0]);
}

/// "should handle nested render layers correctly"
#[test]
fn layers_have_the_bounds_of_their_nodes() {
    let mut world = World::new();
    let (root, container) = (world.group(), world.container());
    let [outer, inner] = [(); 2].map(|()| world.create(RenderLayer::new()));
    let [first, second] = world.squares();
    world.move_to(second, 200.0, 0.0);
    world.add(root, [container, first, second, outer]);
    world.add(container, [inner]);
    world.attach_to_layer(inner, first).unwrap();
    world.attach_to_layer(outer, second).unwrap();
    world.frame(root);
    assert_fast(&world, root, true, [0.0, 0.0, 300.0, 100.0]);
    assert_fast(&world, inner, true, SQUARE);
}

/// "should handle removing objects from render layers"
#[test]
fn an_empty_layer_has_no_bounds() {
    let mut world = World::new();
    let (root, child) = (world.group(), world.square());
    let layer = world.create(RenderLayer::new());
    world.add(root, [layer, child]);
    world.attach_to_layer(layer, child).unwrap();
    world.frame(root);
    assert_fast(&world, layer, true, SQUARE);
    world.detach_from_layer(child).unwrap();
    assert_fast(&world, layer, true, NOTHING);
    assert_fast(&world, root, false, SQUARE);
}

/// "should handle nested objects in render layers"
#[test]
fn a_node_in_a_layer_has_its_own_bounds() {
    let mut world = World::new();
    let (root, front, child) = (world.group(), world.container(), world.square());
    let layer = world.create(RenderLayer::new());
    world.add(front, [child]);
    world.add(root, [layer, front]);
    world.attach_to_layer(layer, front).unwrap();
    world.frame(root);
    assert_fast(&world, front, true, SQUARE);
}

/// See docs/DEVIATIONS.md
#[test]
fn effects_and_bounds_areas_keep_the_place_of_a_nested_render_group() {
    for has_area in [false, true] {
        let mut world = World::new();
        let (root, outer, inner) = (world.group(), world.group(), world.group());
        let (child, mask) = (world.square(), world.block(0.0, 0.0, 50.0, 50.0));
        world.move_to(outer, 100.0, 0.0);
        world.move_to(inner, 0.0, 10.0);
        world.add(inner, [child, mask]);
        world.add(outer, [inner]);
        world.add(root, [outer]);
        let expected = if has_area {
            let area = Rectangle::new(0.0, 0.0, 30.0, 40.0);
            world.set_bounds_area(inner, Some(area)).unwrap();
            [100.0, 10.0, 130.0, 50.0]
        } else {
            world.set_mask(inner, Some(Mask::new(mask))).unwrap();
            [100.0, 10.0, 150.0, 60.0]
        };
        world.frame(root);
        for node in [root, outer, inner] {
            assert_fast(&world, node, false, expected);
        }
    }
}

/// Without rotation, there is no reason for a difference.
#[test]
fn fast_bounds_are_the_same_as_the_others() {
    let mut compared = 0;
    for seed in 0..1000 {
        let mut world = World::new();
        let random = &mut Random::new(seed);
        let mut nodes = vec![world.group()];
        for _ in 0..12 {
            let parent = random.pick(&nodes);
            let node = if random.one_in(2) {
                world.container()
            } else {
                world.block(0.0, 0.0, 10.0, 20.0)
            };
            let [x, y] = [(); 2].map(|()| random.below(100) as f32);
            world.move_to(node, x, y);
            let scale = random.pick(&[0.5, 1.0, 2.0]);
            world.set_scale(node, (scale, scale)).unwrap();
            world.set_render_group(node, random.one_in(3)).unwrap();
            if random.one_in(6) {
                let area = Rectangle::new(-5.0, -5.0, 40.0, 30.0);
                world.set_bounds_area(node, Some(area)).unwrap();
            }
            world.add(parent, [node]);
            if random.one_in(4) {
                let mask = world.block(-50.0, -50.0, 200.0, 200.0);
                world.add(random.pick(&nodes), [mask]);
                world.set_mask(node, Some(Mask::new(mask))).unwrap();
            }
            nodes.push(node);
        }
        world.frame(nodes[0]);
        // As in PixiJS, both are odd if a mask is nowhere above the content.
        let is_odd = nodes.iter().any(|&node| {
            world.mask(node).is_some() && !world.global_bounds(node).unwrap().is_positive()
        });
        if is_odd {
            continue;
        }
        compared += 1;
        for &node in &nodes {
            let fast = world.fast_global_bounds(node, false).unwrap().rectangle();
            let exact = world.global_bounds(node).unwrap().rectangle();
            assert_near((fast.x, fast.y), (exact.x, exact.y));
            assert_near(
                (fast.right(), fast.bottom()),
                (exact.right(), exact.bottom()),
            );
        }
    }
    assert!(compared > 100, "{compared}");
}

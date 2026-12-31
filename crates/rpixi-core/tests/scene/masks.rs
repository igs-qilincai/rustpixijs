//! Masks that are drawn away from their own place.

use rpixi_core::interface::testing::Step;
use rpixi_core::interface::{CacheOptions, FrameErrorKind, Mask, NodeId, SceneError};
use rpixi_core::math::Matrix;
use rpixi_core::scene::RenderLayer;

use crate::support::World;

#[derive(Debug, PartialEq)]
enum Drawn {
    /// Position of the node in a list, corners and colors.
    Element(usize, Vec<[f32; 2]>, Vec<[f32; 4]>),
    Cache(Matrix),
}

/// Everything that is drawn.
fn draw(world: &mut World, root: NodeId, nodes: &[NodeId]) -> Vec<Drawn> {
    world.frame(root);
    let recording = world.record();
    let steps = recording.steps.iter().filter_map(|step| match step {
        Step::Element(element) => {
            let index = nodes.iter().position(|node| *node == element.node);
            let (positions, colors) = (element.positions.clone(), element.colors.clone());
            Some(Drawn::Element(index.unwrap(), positions, colors))
        }
        Step::Cache { transform, .. } => Some(Drawn::Cache(*transform)),
        _ => None,
    });
    steps.collect()
}

/// Runs the same steps in a scene without render groups and in one with them, and expects the same picture.
fn compare(
    build: impl Fn(&mut World) -> (NodeId, Vec<NodeId>),
    groups: &[usize],
    steps: &[&dyn Fn(&mut World, &[NodeId])],
) {
    let mut worlds = [World::new(), World::new()];
    let built = [0, 1].map(|index| build(&mut worlds[index]));
    let [plain, grouped] = &mut worlds;
    for &index in groups {
        grouped.set_render_group(built[1].1[index], true).unwrap();
    }
    let mut last = Vec::new();
    for step in 0..=steps.len() {
        if let Some(step) = step.checked_sub(1) {
            steps[step](plain, &built[0].1);
            steps[step](grouped, &built[1].1);
        }
        let expected = draw(plain, built[0].0, &built[0].1);
        assert_ne!(expected, last, "step {step} does nothing");
        let actual = draw(grouped, built[1].0, &built[1].1);
        assert_eq!(actual, expected, "step {step}");
        last = expected;
    }
}

/// Two containers with a square that both have the same mask, which has two containers and a square inside.
fn shared_mask(world: &mut World) -> (NodeId, Vec<NodeId>) {
    let [root, left, right, mask, outer, inner] = world.containers();
    let [first, second, shape] = world.squares();
    world.add(root, [left, right]);
    world.add(left, [first]);
    world.add(right, [second]);
    world.add(mask, [outer]);
    world.add(outer, [inner]);
    world.add(inner, [shape]);
    world.move_to(left, 100.0, 0.0);
    world.move_to(right, 300.0, 0.0);
    world.set_scale(right, (2.0, 2.0)).unwrap();
    world.move_to(outer, 20.0, 0.0);
    world.set_alpha(outer, 0.5).unwrap();
    world.set_tint(left, [128, 255, 255]).unwrap();
    for square in [first, second] {
        world.set_mask(square, Some(Mask::new(mask))).unwrap();
    }
    let nodes = vec![left, right, mask, outer, inner, first, second, shape];
    (root, nodes)
}

fn cached(world: &mut World) -> (NodeId, Vec<NodeId>) {
    let (root, nodes) = shared_mask(world);
    for node in &nodes[..2] {
        let options = CacheOptions::default();
        world.set_cache(*node, Some(options)).unwrap();
    }
    (root, nodes)
}

const STEPS: [&dyn Fn(&mut World, &[NodeId]); 9] = [
    &|world, nodes| world.move_to(nodes[3], 30.0, 0.0),
    &|world, nodes| world.move_to(nodes[2], 0.0, 40.0),
    &|world, nodes| world.move_to(nodes[1], 310.0, 0.0),
    &|world, nodes| world.set_alpha(nodes[4], 0.5).unwrap(),
    &|world, nodes| world.set_tint(nodes[3], [255, 128, 0]).unwrap(),
    &|world, nodes| world.set_visible(nodes[4], false).unwrap(),
    &|world, nodes| world.set_visible(nodes[4], true).unwrap(),
    &|world, nodes| world.set_mask(nodes[6], None).unwrap(),
    &|world, nodes| {
        let mask = Mask::new(nodes[2]);
        world.set_mask(nodes[6], Some(mask)).unwrap();
        world.set_scale(nodes[0], (0.5, 1.0)).unwrap();
    },
];

/// A render group has one transform, so its content is written into the instructions of those who use the mask.
#[test]
fn render_groups_in_masks_of_several_cached_groups_are_drawn_at_every_place() {
    compare(cached, &[3], &STEPS);
    compare(cached, &[3, 4], &STEPS);
    compare(cached, &[2, 3, 4], &STEPS);
}

/// The nodes that use the mask are no render groups here: as in PixiJS, a mask without a parent is relative to the
/// render group that contains its user.
#[test]
fn render_groups_in_shared_masks_make_no_difference() {
    compare(shared_mask, &[3], &STEPS);
    compare(shared_mask, &[3, 4], &STEPS);
    compare(shared_mask, &[2, 3, 4], &STEPS);
}

#[test]
fn a_group_in_a_mask_is_drawn_as_a_group_again_if_that_is_possible() {
    let mut world = World::new();
    let (root, nodes) = cached(&mut world);
    world.set_render_group(nodes[3], true).unwrap();
    world.frame(root);
    // Each of the caches has the square, the shape and no group in it.
    assert_eq!(world.count_nodes(nodes[0]), 2);
    assert_eq!(world.count_groups(nodes[0]), 0);
    assert_eq!(world.count_nodes(nodes[1]), 2);
    world.set_mask(nodes[6], None).unwrap();
    world.frame(root);
    assert_eq!(world.count_nodes(nodes[0]), 1);
    assert_eq!(world.count_groups(nodes[0]), 1);
    assert_eq!(world.count_nodes(nodes[1]), 1);
}

/// A square in one container, and its mask in another one.
fn foreign_mask(world: &mut World) -> (NodeId, Vec<NodeId>) {
    let [root, left, right] = world.containers();
    let [square, mask] = world.squares();
    world.add(root, [left, right]);
    world.add(left, [square]);
    world.add(right, [mask]);
    world.move_to(left, 100.0, 0.0);
    world.set_scale(left, (2.0, 2.0)).unwrap();
    world.set_alpha(left, 0.5).unwrap();
    world.move_to(right, 130.0, 0.0);
    world.set_tint(right, [255, 0, 255]).unwrap();
    world.set_mask(square, Some(Mask::new(mask))).unwrap();
    (root, vec![left, right, square, mask])
}

#[test]
fn a_mask_from_another_group_is_drawn_where_it_belongs() {
    let steps: [&dyn Fn(&mut World, &[NodeId]); 6] = [
        &|world, nodes| world.move_to(nodes[1], 150.0, 0.0),
        &|world, nodes| world.move_to(nodes[0], 90.0, 0.0),
        &|world, nodes| world.set_alpha(nodes[1], 0.25).unwrap(),
        &|world, nodes| world.set_alpha(nodes[0], 1.0).unwrap(),
        &|world, nodes| world.set_tint(nodes[1], [0, 255, 255]).unwrap(),
        &|world, nodes| world.move_to(nodes[3], 7.0, 0.0),
    ];
    compare(foreign_mask, &[0], &steps);
    compare(foreign_mask, &[1], &steps);
    compare(foreign_mask, &[0, 1], &steps);

    let mut world = World::new();
    let (root, nodes) = foreign_mask(&mut world);
    world.set_render_group(nodes[0], true).unwrap();
    world.set_render_group(nodes[1], true).unwrap();
    let left = |world: &mut World| {
        let drawn = draw(world, root, &nodes);
        let mask = drawn.iter().find_map(|drawn| match drawn {
            Drawn::Element(3, corners, _) => Some(corners[0][0]),
            _ => None,
        });
        mask.unwrap()
    };
    assert_eq!(left(&mut world), 130.0);
    // This only takes new transforms.
    world.move_to(nodes[1], 150.0, 0.0);
    assert!(!world.rebuilds(root));
    assert_eq!(left(&mut world), 150.0);
    world.move_to(nodes[0], 0.0, 0.0);
    assert!(!world.rebuilds(root));
    assert_eq!(left(&mut world), 150.0);
}

/// A mask whose own content has a mask from the tree in which the first one is used.
#[test]
fn a_mask_within_a_mask_is_at_its_own_place_too() {
    let build = |world: &mut World| {
        let [root, outer, user] = world.containers();
        let [first, second, inner, loose] = world.squares();
        world.add(root, [outer]);
        world.add(outer, [user, second]);
        world.add(user, [first]);
        world.add(loose, [inner]);
        world.move_to(outer, 8.0, -24.0);
        world.move_to(second, 8.0, 32.0);
        world.move_to(user, 50.0, 0.0);
        world.move_to(loose, 5.0, 0.0);
        world.set_mask(first, Some(Mask::new(loose))).unwrap();
        world.set_mask(inner, Some(Mask::new(second))).unwrap();
        (root, vec![outer, user, first, second, inner, loose])
    };
    let steps: [&dyn Fn(&mut World, &[NodeId]); 3] = [
        &|world, nodes| world.move_to(nodes[0], 0.0, 10.0),
        &|world, nodes| world.move_to(nodes[3], 0.0, 0.0),
        &|world, nodes| world.move_to(nodes[4], 7.0, 7.0),
    ];
    for groups in [&[4][..], &[3, 4], &[3, 4, 5]] {
        compare(build, groups, &steps);
    }

    // The mask without a parent follows the group of its user, but the other one does not.
    let mut world = World::new();
    let (root, nodes) = build(&mut world);
    for index in [0, 4] {
        world.set_render_group(nodes[index], true).unwrap();
    }
    let drawn = draw(&mut world, root, &nodes);
    let corner = drawn.iter().find_map(|drawn| match drawn {
        Drawn::Element(3, corners, _) => Some(corners[0]),
        _ => None,
    });
    assert_eq!(corner, Some([16.0, 8.0]));
}

#[test]
fn a_mask_without_a_parent_is_told_when_nobody_uses_it_any_more() {
    let mut world = World::new();
    let root = world.container();
    let [first, second, mask, other] = world.squares();
    world.add(root, [first, second]);
    for node in [first, second] {
        world.set_mask(node, Some(Mask::new(mask))).unwrap();
    }
    world.frame(root);
    let runs = world.runs(mask);
    world.set_mask(first, Some(Mask::new(other))).unwrap();
    world.frame(root);
    assert_eq!(runs.removed.get(), 0);
    world.destroy(second).unwrap();
    world.frame(root);
    assert_eq!(runs.removed.get(), 1);
    let runs = world.runs(other);
    world.set_mask(first, None).unwrap();
    world.frame(root);
    assert_eq!(runs.removed.get(), 1);
    // It starts over when it is needed again.
    world.set_mask(first, Some(Mask::new(other))).unwrap();
    world.frame(root);
    assert_eq!(draw(&mut world, root, &[first, other]).len(), 2);
    world.detach(first).unwrap();
    world.frame(root);
    assert_eq!(runs.removed.get(), 2);
}

/// Every level is drawn twice for the one above it, so this would be 2^60 squares.
#[test]
fn masks_in_masks_end_at_some_point() {
    for in_layer in [false, true] {
        let mut world = World::new();
        let [root, mut below] = world.containers();
        for _ in 0..60 {
            let level = world.container();
            let squares: [_; 2] = world.squares();
            world.add(level, squares);
            for square in squares {
                world.set_mask(square, Some(Mask::new(below))).unwrap();
            }
            below = level;
        }
        world.add(root, [below]);
        if in_layer {
            let layer = world.create(RenderLayer::new());
            world.add(root, [layer]);
            world.attach_to_layer(layer, below).unwrap();
        }
        let report = world.frame_with_errors(root);
        assert_eq!(report.errors.len(), 1);
        let kind = &report.errors[0].kind;
        assert!(matches!(
            kind,
            FrameErrorKind::Scene(SceneError::TooDeep(_))
        ));
    }
}

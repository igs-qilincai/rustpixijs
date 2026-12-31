// Ported from PixiJS v8.24.0 src/scene/container/__tests__/toGlobal.test.ts, toLocal.test.ts,
// getGlobalPosition.test.ts, getGlobalTransform.test.ts, getGlobalAlpha.test.ts, getGlobalTint.test.ts and the cases
// about coordinates of Container.test.ts (MIT, see THIRD_PARTY_NOTICES.md).
//
// Where PixiJS skips the update of transforms, these ask for what was drawn in the last frame.

use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, PI};

use rpixi_core::interface::NodeId;
use rpixi_core::math::{Matrix, Point};

use crate::support::{World, assert_near};

/// Containers that are each a child of the one before.
fn chain<const N: usize>() -> (World, [NodeId; N]) {
    let mut world = World::new();
    let nodes = world.containers::<N>();
    for pair in nodes.windows(2) {
        world.add_child(pair[0], pair[1]).unwrap();
    }
    (world, nodes)
}

const HUNDRED: Point = Point::splat(100.0);

/// "should handle basic positioning without parent", "should handle basic positioning with parent"
#[test]
fn coordinates_are_the_same_without_transforms() {
    let (mut world, nodes) = chain::<2>();
    for node in nodes {
        assert_eq!(world.to_global(node, HUNDRED), Ok(HUNDRED));
    }
}

/// "should handle container position and scale", "should handle parent transforms", "should handle negative scale",
/// "should handle zero point", "should handle pivot point transforms"
#[test]
fn global_coordinates_include_all_transforms() {
    let (mut world, [_, child]) = chain();
    world.move_to(child, 20.0, 20.0);
    world.set_scale(child, (2.0, 2.0)).unwrap();
    assert_eq!(world.to_global(child, HUNDRED), Ok(Point::splat(220.0)));
    assert_eq!(world.to_global(child, Point::ZERO), Ok(Point::splat(20.0)));

    let (mut world, [parent, child]) = chain();
    world.move_to(parent, 100.0, 100.0);
    world.set_scale(parent, (2.0, 2.0)).unwrap();
    assert_eq!(world.to_global(child, HUNDRED), Ok(Point::splat(300.0)));

    let (mut world, [_, child]) = chain();
    world.set_scale(child, (-1.0, -1.0)).unwrap();
    assert_eq!(world.to_global(child, HUNDRED), Ok(Point::splat(-100.0)));

    let (mut world, [_, child]) = chain();
    world.set_pivot(child, (50.0, 50.0)).unwrap();
    world.move_to(child, 100.0, 100.0);
    assert_eq!(world.to_global(child, HUNDRED), Ok(Point::splat(150.0)));
}

/// "should handle rotation"
#[test]
fn global_coordinates_include_rotations() {
    let (mut world, [_, child]) = chain();
    world.set_rotation(child, FRAC_PI_2).unwrap();
    assert_near(world.to_global(child, HUNDRED).unwrap(), (-100.0, 100.0));
}

/// "should handle nested transforms", which has no expected values in PixiJS
#[test]
fn global_coordinates_include_nested_transforms() {
    let (mut world, [outer, parent, child]) = chain();
    world.move_to(outer, 50.0, 50.0);
    world.set_scale(outer, (2.0, 2.0)).unwrap();
    world.move_to(parent, 100.0, 100.0);
    world.set_scale(parent, (0.5, 0.5)).unwrap();
    world.set_rotation(parent, FRAC_PI_4).unwrap();
    world.move_to(child, 20.0, 20.0);
    world.set_scale(child, (2.0, 2.0)).unwrap();
    // (220, 220) in the parent, halved and turned onto the vertical axis, then doubled.
    let expected = (250.0, 250.0 + 220.0 * 2.0_f32.sqrt());
    assert_near(world.to_global(child, HUNDRED).unwrap(), expected);
}

/// "should handle skew transforms", which has no expected values in PixiJS
#[test]
fn global_coordinates_include_skews() {
    let (mut world, [_, child]) = chain();
    world.set_skew(child, (0.5, 0.5)).unwrap();
    // x' = x cos(skew.y) + y sin(skew.x), y' = x sin(skew.y) + y cos(skew.x)
    let (sin, cos) = 0.5_f32.sin_cos();
    let expected = (100.0 * (cos + sin), 100.0 * (sin + cos));
    assert_near(world.to_global(child, HUNDRED).unwrap(), expected);
}

/// "should handle nested translations correctly", "should handle nested translations with scale correctly", both for
/// `toGlobal` and `toLocal`
#[test]
fn coordinates_can_be_converted_back() {
    let (mut world, [outer, parent, child]) = chain();
    for node in [outer, parent, child] {
        world.move_to(node, 100.0, 0.0);
    }
    assert_eq!(
        world.to_global(child, Point::ZERO),
        Ok(Point::new(300.0, 0.0))
    );
    assert_eq!(world.to_local(child, (300.0, 0.0), None), Ok(Point::ZERO));

    world.set_scale(outer, (2.0, 2.0)).unwrap();
    world.move_to(child, 50.0, 0.0);
    assert_eq!(
        world.to_global(child, Point::ZERO),
        Ok(Point::new(400.0, 0.0))
    );
    assert_eq!(world.to_local(child, (400.0, 0.0), None), Ok(Point::ZERO));
}

/// "should a global position correctly", "should a global position correctly after an update"
#[test]
fn drawn_coordinates_are_those_of_the_last_frame() {
    let mut world = World::new();
    let root = world.group();
    let [container, child] = world.containers();
    world.add(root, [container]);
    world.add(container, [child]);
    world.move_to(container, 10.0, 10.0);
    world.move_to(child, 10.0, 10.0);
    assert_eq!(world.to_global(child, Point::ZERO), Ok(Point::splat(20.0)));
    assert_eq!(world.drawn_transform(child), None);
    world.frame(root);
    assert_eq!(world.drawn_at(child), [20.0, 20.0]);
    world.move_to(child, 30.0, 10.0);
    assert_eq!(world.drawn_at(child), [20.0, 20.0]);
    assert_eq!(
        world.to_global(child, Point::ZERO),
        Ok(Point::new(40.0, 20.0))
    );
}

/// "should a local position correctly", "should return correct local coordinates of a displayObject"
#[test]
fn global_coordinates_can_be_made_local() {
    let mut world = World::new();
    let node = world.container();
    world.move_to(node, 10.0, 10.0);
    assert_eq!(
        world.to_local(node, Point::ZERO, None),
        Ok(Point::splat(-10.0))
    );

    let (mut world, [_, child]) = chain();
    assert_eq!(world.to_local(child, HUNDRED, None), Ok(HUNDRED));
    world.move_to(child, 20.0, 20.0);
    world.set_scale(child, (2.0, 2.0)).unwrap();
    assert_eq!(world.to_local(child, HUNDRED, None), Ok(Point::splat(40.0)));
}

/// "should a local position correctly when nested", "should a local position correctly after an update",
/// "should map the correct local coordinates of a displayObject to another"
#[test]
fn coordinates_of_another_node_can_be_made_local() {
    let mut world = World::new();
    let root = world.group();
    let [container, other, child] = world.containers();
    world.add(root, [container, other]);
    world.add(container, [child]);
    world.move_to(container, 10.0, 10.0);
    world.move_to(child, 10.0, 10.0);
    let point = world.to_local(child, Point::ZERO, Some(other));
    assert_eq!(point, Ok(Point::splat(-20.0)));
    // Without an update, PixiJS uses the transforms of the last frame. Here, there is none before the first one.
    let drawn_point = |world: &World| {
        let [from, to] = [other, child].map(|node| world.drawn_transform(node).unwrap_or_default());
        to.apply_inverse(from.apply(Point::ZERO))
    };
    assert_eq!(world.drawn_transform(child), None);
    assert_eq!(drawn_point(&world), Point::ZERO);
    world.frame(root);
    assert_eq!(drawn_point(&world), Point::splat(-20.0));

    world.move_to(container, 0.0, 0.0);
    world.set_scale(container, (2.0, 2.0)).unwrap();
    world.move_to(other, 100.0, 100.0);
    let point = world.to_local(container, HUNDRED, Some(other));
    assert_eq!(point, Ok(HUNDRED));
}

/// "should return correct global coordinates of a container, without depending on its pivot"
#[test]
fn the_global_position_ignores_the_pivot() {
    let (mut world, [parent, child]) = chain();
    world.move_to(parent, 100.0, 100.0);
    world.set_rotation(parent, PI).unwrap();
    world.set_scale(parent, (2.0, 2.0)).unwrap();
    world.move_to(child, 10.0, -30.0);
    world.set_pivot(child, (1000.0, 1000.0)).unwrap();
    assert_near(world.global_position(child).unwrap(), (80.0, 160.0));
    // Without an update, PixiJS uses the transforms of the last frame, which are the identity before the first one. That
    // leaves the local position. Here, there is none before the first frame.
    let drawn_position = |world: &World| {
        let transform = world.drawn_transform(parent).unwrap_or_default();
        transform.apply(world.position(child))
    };
    assert_eq!(world.drawn_transform(parent), None);
    world.move_to(parent, 200.0, 200.0);
    assert_eq!(drawn_position(&world), Point::new(10.0, -30.0));
    assert_near(world.global_position(child).unwrap(), (180.0, 260.0));
    world.frame(parent);
    world.move_to(parent, 300.0, 300.0);
    assert_near(drawn_position(&world), (180.0, 260.0));
    assert_near(world.global_position(child).unwrap(), (280.0, 360.0));
}

/// "should return a new Matrix instance", "should return local transform when no parent exists",
/// "should combine transforms with single parent", "should combine transforms through multiple parents",
/// "should handle deeply nested containers", "should handle identity transforms"
#[test]
fn a_global_transform_combines_those_of_all_parents() {
    let mut world = World::new();
    let node = world.container();
    assert_eq!(world.global_transform(node), Ok(Matrix::IDENTITY));
    world.move_to(node, 100.0, 100.0);
    let expected = Matrix::new(1.0, 0.0, 0.0, 1.0, 100.0, 100.0);
    assert_eq!(world.global_transform(node), Ok(expected));

    let (mut world, nodes) = chain::<11>();
    for node in &nodes[..10] {
        world.move_to(*node, 10.0, 0.0);
    }
    for (count, node) in nodes.into_iter().enumerate() {
        let expected = 10.0 * (count + 1).min(10) as f32;
        assert_eq!(world.global_transform(node).unwrap().tx, expected);
    }
}

/// "should handle rotation", "should handle scale", "should handle scale of 0"
#[test]
fn a_global_transform_includes_rotation_and_scale() {
    let (mut world, [parent, child]) = chain();
    world.set_rotation(parent, FRAC_PI_2).unwrap();
    world.move_to(child, 100.0, 0.0);
    let transform = world.global_transform(child).unwrap();
    assert_near((transform.a, transform.b), (0.0, 1.0));
    assert_near((transform.c, transform.d), (-1.0, 0.0));
    assert_near((transform.tx, transform.ty), (0.0, 100.0));

    for (x, y) in [(2.0, 3.0), (0.0, 0.0)] {
        let node = world.container();
        world.set_scale(node, (x, y)).unwrap();
        let transform = world.global_transform(node).unwrap();
        assert_eq!((transform.a, transform.d), (x, y));
    }
}

/// "should return worldTransform directly"
#[test]
fn a_drawn_transform_is_not_updated() {
    let mut world = World::new();
    let node = world.container();
    world.move_to(node, 200.0, 300.0);
    world.frame(node);
    world.move_to(node, 0.0, 0.0);
    assert_eq!(world.drawn_at(node), [200.0, 300.0]);
}

/// "should default to skipUpdate = false", "should return container alpha when no parent exists",
/// "should multiply alpha with single parent", "should multiply alpha through multiple parents",
/// "should handle alpha value of 0", "should handle alpha value of 1", "should handle deeply nested containers"
#[test]
fn a_global_alpha_is_a_product() {
    let mut world = World::new();
    let node = world.container();
    for alpha in [0.5, 0.0, 1.0] {
        world.set_alpha(node, alpha).unwrap();
        assert_eq!(world.global_alpha(node), Ok(alpha));
    }

    let (mut world, nodes) = chain::<3>();
    for (node, expected) in nodes.into_iter().zip([0.5, 0.25, 0.125]) {
        world.set_alpha(node, 0.5).unwrap();
        assert_eq!(world.global_alpha(node), Ok(expected));
    }

    let (mut world, nodes) = chain::<12>();
    for node in &nodes[1..] {
        world.set_alpha(*node, 0.9).unwrap();
    }
    let alpha = world.global_alpha(nodes[11]).unwrap();
    assert!((alpha - 0.9_f32.powi(11)).abs() < 1e-3);
}

/// "should return renderGroup worldAlpha when container has renderGroup",
/// "should multiply parentRenderGroup worldAlpha with container alpha". The last one asks without an update, where PixiJS
/// leaves out the parents in the same render group, see docs/DEVIATIONS.md.
#[test]
fn render_groups_do_not_change_the_global_alpha() {
    let mut world = World::new();
    let (parent, group) = (world.container(), world.group());
    world.add(parent, [group]);
    world.set_alpha(group, 0.75).unwrap();
    assert_eq!(world.global_alpha(group), Ok(0.75));
    world.set_alpha(parent, 0.5).unwrap();
    assert_eq!(world.global_alpha(group), Ok(0.375));
    assert_eq!(world.drawn_alpha(group), None);
    world.frame(parent);
    assert_eq!(world.drawn_alpha(group), Some(0.375));
    world.set_alpha(parent, 1.0).unwrap();
    assert_eq!(world.drawn_alpha(group), Some(0.375));
}

const RED: [u8; 3] = [0xFF, 0, 0];
const GREEN: [u8; 3] = [0, 0xFF, 0];
const BLACK: [u8; 3] = [0; 3];
const WHITE: [u8; 3] = [0xFF; 3];

/// "should return container tint when no parent exists", "should multiply tint with single parent",
/// "should multiply tint through multiple parents", "should handle black tint (0x000000)",
/// "should handle white tint (0xFFFFFF)", "should handle deeply nested containers"
#[test]
fn a_global_tint_is_a_product() {
    let mut world = World::new();
    let node = world.container();
    for tint in [RED, BLACK, WHITE] {
        world.set_tint(node, tint).unwrap();
        assert_eq!(world.global_tint(node), Ok(tint));
    }

    let (mut world, [outer, parent, child]) = chain();
    world.set_tint(parent, RED).unwrap();
    world.set_tint(child, GREEN).unwrap();
    assert_eq!(world.global_tint(child), Ok(BLACK));
    world.set_tint(outer, WHITE).unwrap();
    world.set_tint(parent, [0x80; 3]).unwrap();
    world.set_tint(child, RED).unwrap();
    assert_eq!(world.global_tint(child), Ok([0x80, 0, 0]));

    let (mut world, nodes) = chain::<12>();
    world.set_tint(nodes[11], RED).unwrap();
    assert_eq!(world.global_tint(nodes[11]), Ok(RED));
}

/// "should return renderGroup worldColor when container has renderGroup" with and without an update,
/// "should multiply parentRenderGroup worldColor with container localColor",
/// "should return container tint when no render groups exist". Without an update, PixiJS leaves out the parents in the
/// same render group, see docs/DEVIATIONS.md.
#[test]
fn a_drawn_tint_includes_that_of_the_render_group() {
    let mut world = World::new();
    let (group, child) = (world.group(), world.container());
    world.add(group, [child]);
    world.set_tint(group, RED).unwrap();
    assert_eq!(world.global_tint(group), Ok(RED));
    assert_eq!(world.drawn_tint(group), None);
    world.frame(group);
    assert_eq!(world.drawn_tint(group), Some(RED));
    assert_eq!(world.drawn_tint(child), Some(RED));
    world.set_tint(group, WHITE).unwrap();
    world.set_tint(child, GREEN).unwrap();
    assert_eq!(world.drawn_tint(child), Some(RED));
    world.frame(group);
    assert_eq!(world.drawn_tint(child), Some(GREEN));
}

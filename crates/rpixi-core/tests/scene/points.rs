// Ported from PixiJS v8.24.0 src/maths/__tests__/ObservablePoint.test.ts and Transform.test.ts
// (MIT, see THIRD_PARTY_NOTICES.md).
//
// PixiJS tells an observer about new values. Here, the setters of the scene do, and what they mark as changed shows up
// in the revision of the instructions.

use std::f32::consts::PI;

use rpixi_core::interface::{NodeId, SceneError};
use rpixi_core::math::Point;
use rpixi_core::scene::Scene;

use crate::support::World;

type Get = fn(&Scene, NodeId) -> Point;
type Set = fn(&mut Scene, NodeId, Point) -> Result<(), SceneError>;

/// All points of a node.
const POINTS: [(&str, Get, Set); 5] = [
    ("position", Scene::position, |scene, node, point| {
        scene.set_position(node, point)
    }),
    ("scale", Scene::scale, |scene, node, point| {
        scene.set_scale(node, point)
    }),
    ("skew", Scene::skew, |scene, node, point| {
        scene.set_skew(node, point)
    }),
    ("pivot", Scene::pivot, |scene, node, point| {
        scene.set_pivot(node, point)
    }),
    ("origin", Scene::origin, |scene, node, point| {
        scene.set_origin(node, point)
    }),
];

/// A scene with one drawn node that has a rotation, so that the origin matters.
fn start() -> (World, NodeId, NodeId) {
    let mut world = World::new();
    let (root, node) = (world.container(), world.square());
    world.add(root, [node]);
    world.set_rotation(node, 1.0).unwrap();
    world.frame(root);
    (world, root, node)
}

/// Runs a frame and returns whether anything in the instructions changed.
fn is_changed(world: &mut World, root: NodeId) -> bool {
    let id = world.render_group(root).unwrap();
    let revision = |world: &World| {
        world
            .render_groups()
            .get(id)
            .unwrap()
            .instructions
            .revision()
    };
    let before = revision(world);
    world.frame(root);
    revision(world) != before
}

/// "should create a new observable point"
#[test]
fn only_a_new_value_counts_as_a_change() {
    for (name, get, set) in POINTS {
        let (mut world, root, node) = start();
        for (x, y) in [(2.0, 5.0), (2.0, 6.0), (2.0, 0.0), (0.0, 0.0)] {
            let point = Point::new(x, y);
            set(&mut world, node, point).unwrap();
            assert_eq!(get(&world, node), point, "{name}");
            assert!(is_changed(&mut world, root), "{name}");
            set(&mut world, node, point).unwrap();
            assert!(!is_changed(&mut world, root), "{name}");
        }
    }
}

#[test]
fn points_start_with_the_values_of_pixi() {
    let mut world = World::new();
    let node = world.container();
    for (name, get, _) in POINTS {
        let expected = if name == "scale" { 1.0 } else { 0.0 };
        assert_eq!(get(&world, node), Point::splat(expected), "{name}");
    }
}

/// "should copy a new observable point"
#[test]
fn a_point_can_be_copied_from_another_node() {
    for (name, get, set) in POINTS {
        let mut world = World::new();
        let [first, second, third] = world.containers();
        for (node, x, y) in [(first, 10.0, 20.0), (second, 5.0, 2.0), (third, 5.0, 6.0)] {
            set(&mut world, node, Point::new(x, y)).unwrap();
        }
        for source in [second, third] {
            let point = get(&world, source);
            set(&mut world, first, point).unwrap();
            assert_eq!(get(&world, first), get(&world, source), "{name}");
        }
    }
}

/// "should produce a debug string with coordinates"
#[test]
fn points_can_be_printed() {
    let mut world = World::new();
    let node = world.container();
    world.move_to(node, 3.0, 4.0);
    assert_eq!(
        format!("{:?}", world.position(node)),
        "Point { x: 3.0, y: 4.0 }"
    );
    world.move_to(node, 5.0, 1.0);
    assert_eq!(
        format!("{:?}", world.position(node)),
        "Point { x: 5.0, y: 1.0 }"
    );
}

/// "should update when rotation changes"
#[test]
fn a_new_rotation_counts_as_a_change() {
    let (mut world, root, node) = start();
    world.set_rotation(node, PI / 6.0).unwrap();
    assert!(is_changed(&mut world, root));
    world.set_rotation(node, PI / 6.0).unwrap();
    assert!(!is_changed(&mut world, root));
}

// Ported from PixiJS v8.24.0 src/scene/__tests__/allowChildren.test.ts,
// src/scene/container/__tests__/Container.Hierarchy.test.ts, scene.test.ts and the cases about children of
// Container.test.ts (MIT, see THIRD_PARTY_NOTICES.md).

use std::cell::Cell;
use std::f32::consts::PI;

use rpixi_core::bounds::Bounds;
use rpixi_core::graphics::Graphics;
use rpixi_core::interface::{
    EmitContext, NodeId, SceneError, Structure, UpdateContext, ValidateContext, View,
};
use rpixi_core::scene::{ChildError, RenderLayer, Scene, Sprite};

use crate::support::{World, assert_bounds, assert_near};

/// Has no opinion about children.
struct Leaf;

impl View for Leaf {
    fn bounds(&self) -> Bounds {
        Bounds::default()
    }

    fn validate(&mut self, _ctx: &mut ValidateContext<'_>) -> Structure {
        Structure::Unchanged
    }

    fn emit(&self, _ctx: &mut EmitContext<'_>) {}

    fn update(&self, _ctx: &mut UpdateContext<'_>) {}
}

/// "should accept children"
#[test]
fn only_containers_are_meant_to_have_children_unless_a_view_says_so() {
    let mut world = World::new();
    let [container, square] = [world.container(), world.square()];
    let leaves = [
        world.create(Sprite::default()),
        world.create(Graphics::default()),
        world.create_view(Leaf),
        world.create(RenderLayer::new()),
    ];
    let accepts = |node| world.kind(node).unwrap().accepts_children();
    assert_eq!([container, square].map(accepts), [true; 2]);
    assert_eq!(leaves.map(accepts), [false; 4]);

    // As in PixiJS, only render layers refuse them.
    for node in leaves {
        let child = world.container();
        let result = world.add_child(node, child);
        if node == leaves[3] {
            assert_eq!(result, Err(SceneError::NoChildrenAllowed(node)));
            assert_eq!(
                world.add_child_at(node, child, 0),
                result.map_err(Into::into)
            );
        } else {
            assert_eq!(result, Ok(()));
            assert_eq!(world.children(node), [child]);
        }
    }
}

#[test]
fn children_of_sprites_are_drawn_after_them() {
    let mut world = World::new();
    let root = world.container();
    let texture = world.texture(10, 10);
    let [below, first, second, above] =
        [(); 4].map(|()| world.create(Sprite::new(texture.clone())));
    world.add(root, [below, above]);
    world.add(below, [first]);
    world.add(first, [second]);
    let order = |world: &mut World| {
        world.frame(root);
        let recording = world.record();
        let elements = recording.elements();
        elements.map(|element| element.node).collect::<Vec<_>>()
    };
    assert_eq!(order(&mut world), [below, first, second, above]);

    world.set_tint(below, [0, 255, 255]).unwrap();
    world.set_alpha(below, 0.5).unwrap();
    for node in [below, first, second] {
        world.move_to(node, 5.0, 1.0);
    }
    assert!(!world.rebuilds(root));
    let state = world.state(second);
    assert_eq!((state.transform.tx, state.transform.ty), (15.0, 3.0));
    assert_eq!((state.tint, state.alpha), ([0, 255, 255], 0.5));
    let bounds = world.local_bounds(root).unwrap();
    assert_bounds(&bounds, [0.0, 0.0, 25.0, 13.0]);
    // The size of a sprite is that of its texture.
    world.set_width(below, 20.0).unwrap();
    assert_eq!(world.scale(below).x, 2.0);

    world.set_visible(first, false).unwrap();
    assert_eq!(order(&mut world), [below, above]);
    world.set_visible(first, true).unwrap();
    world.add(first, [above]);
    assert_eq!(order(&mut world), [below, first, second, above]);
    world.destroy(first).unwrap();
    assert_eq!(order(&mut world), [below]);
}

/// Counts the warnings about children of the current thread.
struct Warnings;

thread_local! {
    static COUNT: Cell<usize> = const { Cell::new(0) };
}

impl log::Log for Warnings {
    fn enabled(&self, metadata: &log::Metadata<'_>) -> bool {
        metadata.level() == log::Level::Warn
    }

    fn log(&self, record: &log::Record<'_>) {
        if self.enabled(record.metadata()) && record.args().to_string().contains("children") {
            COUNT.set(COUNT.get() + 1);
        }
    }

    fn flush(&self) {}
}

#[test]
fn unexpected_children_are_reported_once() {
    log::set_logger(&Warnings).unwrap();
    log::set_max_level(log::LevelFilter::Warn);
    let mut world = World::new();
    let [root, outer, inner] = world.containers();
    let square = world.square();
    world.add(root, [outer, square]);
    world.add(outer, [inner]);
    assert_eq!(COUNT.get(), 0);
    for _ in 0..3 {
        let sprite = world.create(Sprite::default());
        world.add(sprite, [root]);
        world.detach(root).unwrap();
        assert_eq!(COUNT.get(), 1);
    }
}

/// "should be present when adding children to Container", "should add a child", "should assign to parent correctly is
/// passed to constructor"
#[test]
fn a_child_knows_its_parent() {
    let mut world = World::new();
    let [container, child] = world.containers();
    assert!(world.children(container).is_empty());
    world.add(container, [child]);
    assert_eq!(world.children(container), [child]);
    assert_eq!(world.parent(child), Some(container));
}

/// "should remove from current parent" for `addChild`, `addChildAt` and `removeChildAt`
#[test]
fn a_child_leaves_its_old_parent() {
    type Move = fn(&mut World, old: NodeId, new: NodeId, child: NodeId);
    let moves: [(Move, bool); 3] = [
        (
            |world, _, new, child| world.add_child(new, child).unwrap(),
            true,
        ),
        (
            |world, _, new, child| world.add_child_at(new, child, 0).unwrap(),
            true,
        ),
        (
            |world, old, _, child| {
                assert_eq!(world.child_at(old, 0), Ok(child));
                assert_eq!(world.remove_children(old, 0..1), Ok(vec![child]));
            },
            false,
        ),
    ];
    for (change, has_new_parent) in moves {
        let mut world = World::new();
        let [parent, container, child] = world.containers();
        world.add(parent, [child]);
        change(&mut world, parent, container, child);
        assert!(world.children(parent).is_empty());
        assert_eq!(world.parent(child), has_new_parent.then_some(container));
    }
}

/// "should flag child needs update once"
#[test]
fn a_moved_node_is_drawn_at_its_new_place() {
    let mut world = World::new();
    let container = world.container();
    world.frame(container);
    world.move_to(container, 100.0, 100.0);
    world.frame(container);
    assert_eq!(world.drawn_at(container), [100.0, 100.0]);
}

/// "should allow placements at start", "should allow placements at end", "should throw on out-of-bounds"
#[test]
fn children_can_be_added_at_an_index() {
    let mut world = World::new();
    let [container, other, first, last, child] = world.containers();
    world.add(container, [other]);
    world.add_child_at(container, first, 0).unwrap();
    assert_eq!(world.children(container), [first, other]);
    world.add_child_at(container, last, 2).unwrap();
    assert_eq!(world.children(container), [first, other, last]);
    let error = ChildError::Index { index: 4, count: 3 };
    assert_eq!(world.add_child_at(container, child, 4), Err(error));
    assert_eq!(world.parent(child), None);
}

/// "should be no-op when child is already in container at same index",
/// "should move child to new index when child is already in container"
#[test]
fn a_child_can_be_added_again_at_another_index() {
    let mut world = World::new();
    let [container, a, b, c] = world.containers();
    world.add(container, [b, a]);
    world.add_child_at(container, a, 1).unwrap();
    assert_eq!(world.children(container), [b, a]);
    assert_eq!(world.parent(a), Some(container));

    world.add(container, [a, b, c]);
    assert_eq!(world.children(container), [a, b, c]);
    world.add_child_at(container, b, 0).unwrap();
    assert_eq!(world.children(container), [b, a, c]);
    world.add_child_at(container, b, 2).unwrap();
    assert_eq!(world.children(container), [a, c, b]);
    assert_eq!(world.parent(b), Some(container));
}

/// "should ignore non-children", "should not remove a child if it does not belong to the parent container"
///
/// A node is detached without naming a parent, so only an index can name something that is not there.
#[test]
fn only_children_are_removed() {
    let mut world = World::new();
    let [container, actual, child, stranger] = world.containers();
    world.add(actual, [child]);
    world.detach(stranger).unwrap();
    assert!(world.children(container).is_empty());
    assert_eq!(world.children(actual), [child]);
    assert_eq!(world.parent(child), Some(actual));
}

/// "should remove all children supplied", "should remove from parent", "should do nothing if no parent",
/// "should remove a child"
#[test]
fn children_can_be_detached() {
    let mut world = World::new();
    let [container, first, second] = world.containers();
    world.detach(first).unwrap();
    assert_eq!(world.parent(first), None);
    world.add(container, [first, second]);
    for child in [first, second] {
        world.detach(child).unwrap();
        assert_eq!(world.parent(child), None);
    }
    assert!(world.children(container).is_empty());
}

/// "should re-parent a child"
#[test]
fn a_child_can_move_below_its_sibling() {
    let mut world = World::new();
    let [container, first, second] = world.containers();
    world.add(container, [first, second]);
    world.add(first, [second]);
    assert_eq!(world.children(container), [first]);
    assert_eq!(world.children(first), [second]);
}

/// "should add a child twice with no duplication"
#[test]
fn a_child_can_be_added_twice() {
    let mut world = World::new();
    let [container, child] = world.containers();
    world.add(container, [child, child]);
    assert_eq!(world.children(container), [child]);
    world.detach(child).unwrap();
    assert!(world.children(container).is_empty());
    assert_eq!(world.parent(child), None);
}

/// "should return the correct index", "should throw when child does not exist", "should throw when out-of-bounds"
#[test]
fn children_are_found_by_index() {
    let mut world = World::new();
    let [container, before, child, after, stranger] = world.containers();
    let error = ChildError::Index { index: 1, count: 0 };
    assert_eq!(world.child_at(container, 1), Err(error));
    world.add(container, [before, child, after]);
    assert_eq!(world.child_index(container, child), Ok(1));
    assert_eq!(world.child_at(container, 1), Ok(child));
    let error = ChildError::NotAChild(stranger);
    assert_eq!(world.child_index(container, stranger), Err(error));
}

/// "should throw on out-of-bounds", "should throw when child does not belong", "should set index"
#[test]
fn the_index_of_a_child_can_be_set() {
    let mut world = World::new();
    let [container, child, second, third, stranger] = world.containers();
    world.add(container, [child]);
    let error = ChildError::Index { index: 1, count: 1 };
    assert_eq!(world.set_child_index(container, child, 1), Err(error));
    let error = ChildError::NotAChild(stranger);
    assert_eq!(world.set_child_index(container, stranger, 0), Err(error));

    world.add(container, [second, third]);
    let orders = [
        (1, [second, child, third]),
        (2, [second, third, child]),
        (0, [child, second, third]),
    ];
    for (index, order) in orders {
        world.set_child_index(container, child, index).unwrap();
        assert_eq!(world.children(container), order);
        assert_eq!(world.index_of(container, child), index);
    }
}

/// "should throw if children do not belong", "should result in swapped child positions"
#[test]
fn children_can_be_swapped() {
    let mut world = World::new();
    let [container, first, second, stranger] = world.containers();
    world.add(container, [first, second]);
    for (a, b) in [(first, stranger), (stranger, first)] {
        let error = ChildError::NotAChild(stranger);
        assert_eq!(world.swap_children(container, a, b), Err(error));
    }
    world.swap_children(container, first, second).unwrap();
    assert_eq!(world.children(container), [second, first]);
}

/// "should remove all children when no arguments supplied", "should return empty array if no children",
/// "should remove only children in a nonzero range", "should handle a range greater than length",
/// "should throw outside acceptable range"
#[test]
fn ranges_of_children_can_be_removed() {
    let mut world = World::new();
    let [container, a, b, c, d, e] = world.containers();
    assert_eq!(world.remove_children(container, 0..0), Ok(vec![]));

    world.add(container, [a, b, c, d, e]);
    assert_eq!(world.remove_children(container, 1..3), Ok(vec![c, b]));
    assert_eq!(world.children(container), [a, d, e]);
    let parents = [a, b, c, d, e].map(|child| world.parent(child).is_some());
    assert_eq!(parents, [true, false, false, true, true]);

    assert_eq!(world.remove_children(container, 0..3), Ok(vec![e, d, a]));
    assert!(world.children(container).is_empty());

    world.add(container, [a]);
    assert_eq!(world.remove_children(container, 0..2), Ok(vec![a]));
    world.add(container, [a]);
    // The end is the number of children if PixiJS gets none.
    for (start, end) in [(2, 1), (1, 1), (0, 0)] {
        let error = ChildError::Index {
            index: start,
            count: 1,
        };
        assert_eq!(world.remove_children(container, start..end), Err(error));
    }
    assert_eq!(world.remove_children(container, 2..3), Ok(vec![]));
    assert_eq!(world.children(container), [a]);
}

/// "should remove from current parent" for `reparent`
#[test]
fn a_reparented_child_stays_where_it_is() {
    let mut world = World::new();
    let [stage, parent, new_parent, child] = world.containers();
    world.move_to(new_parent, 100.0, 0.0);
    world.move_to(child, -100.0, 0.0);
    world.add(parent, [child]);
    world.add(stage, [parent, new_parent]);
    world.frame(stage);
    world.reparent_child(new_parent, child).unwrap();
    world.frame(stage);
    assert_eq!(world.children(new_parent), [child]);
    assert_eq!(world.drawn_at(child), [-100.0, 0.0]);
}

/// See docs/DEVIATIONS.md
#[test]
fn a_reparented_child_stays_where_it_is_now() {
    let mut world = World::new();
    let [stage, parent, new_parent, child] = world.containers();
    world.add(parent, [child]);
    world.add(stage, [parent, new_parent]);
    world.frame(stage);
    world.move_to(parent, 10.0, 0.0);
    world.move_to(new_parent, 100.0, 0.0);
    world.reparent_child(new_parent, child).unwrap();
    world.frame(stage);
    assert_eq!(world.drawn_at(child), [10.0, 0.0]);
}

/// See docs/DEVIATIONS.md
#[test]
fn a_reparented_child_with_an_origin_stays_where_it_is() {
    let mut world = World::new();
    let [stage, new_parent] = world.containers();
    let child = world.square();
    world.set_scale(new_parent, (2.0, 2.0)).unwrap();
    world.set_origin(child, (50.0, 50.0)).unwrap();
    world.set_rotation(child, 1.0).unwrap();
    world.add(stage, [child, new_parent]);
    world.frame(stage);
    let before = world.drawn_transform(child).unwrap();
    world.reparent_child(new_parent, child).unwrap();
    world.frame(stage);
    let after = world.drawn_transform(child).unwrap();
    for corner in [(0.0, 0.0), (100.0, 0.0), (0.0, 100.0)] {
        assert_near(after.apply(corner.into()), before.apply(corner.into()));
    }
    assert_near(world.origin(child), (50.0, 50.0));
}

/// "should reparent if container does not have a parent"
#[test]
fn reparenting_undoes_the_scale_of_the_new_parent() {
    let mut world = World::new();
    let [stage, new_parent, child] = world.containers();
    world.move_to(new_parent, 100.0, 0.0);
    world.set_scale(new_parent, (4.0, 4.0)).unwrap();
    world.move_to(child, -100.0, 0.0);
    world.set_scale(child, (2.0, 2.0)).unwrap();
    world.add(stage, [child, new_parent]);
    world.frame(stage);
    world.reparent_child(new_parent, child).unwrap();
    world.frame(stage);
    let transform = world.drawn_transform(child).unwrap();
    assert_eq!([transform.tx, transform.ty], [-100.0, 0.0]);
    assert_eq!([transform.a, transform.d], [2.0, 2.0]);
}

/// "should replace child at the same index", "should remove old child from container",
/// "should add new child to container"
#[test]
fn a_child_can_be_replaced() {
    let mut world = World::new();
    let [container, first, old, last, new] = world.containers();
    world.add(container, [first, old, last]);
    world.replace_child(old, new).unwrap();
    assert_eq!(world.children(container), [first, new, last]);
    assert_eq!(world.parent(old), None);
    assert_eq!(world.parent(new), Some(container));
}

/// "should copy transform from old child to new child", "should update local transform before copying",
/// "should call setFromMatrix on new child"
#[test]
fn a_replacement_gets_the_transform() {
    let mut world = World::new();
    let [container, old, new] = world.containers();
    world.move_to(old, 100.0, 50.0);
    world.set_rotation(old, PI / 4.0).unwrap();
    world.set_scale(old, (2.0, 1.5)).unwrap();
    world.set_scale(new, (7.0, 7.0)).unwrap();
    world.add(container, [old]);
    let transform = world.transform(old);
    world.replace_child(old, new).unwrap();
    assert_eq!(world.transform(new), transform);
    assert_eq!(world.position(new), (100.0, 50.0).into());
    assert_near(world.scale(new), (2.0, 1.5));
    assert!((world.rotation(new) - PI / 4.0).abs() < 1e-5);
}

/// "should throw error if old child is not in container", "should handle case where new child already has a parent"
#[test]
fn a_replacement_leaves_its_old_parent() {
    let mut world = World::new();
    let [container, other, old, new, stranger] = world.containers();
    let error = ChildError::NotAChild(stranger);
    assert_eq!(world.replace_child(stranger, new), Err(error));
    // PixiJS would remove it, see docs/DEVIATIONS.md.
    let children = world.children(container).to_vec();
    world.replace_child(old, old).unwrap();
    assert_eq!(world.children(container), children);
    world.add(container, [old]);
    world.add(other, [new]);
    world.replace_child(old, new).unwrap();
    assert_eq!(world.children(container), [new]);
    assert_eq!(world.parent(new), Some(container));
    assert!(world.children(other).is_empty());
}

/// "should allow children destroy with option", "should allow children destroy with boolean",
/// "should allow children destroy", "should destroy children if children option is true"
#[test]
fn children_are_deleted_with_their_parent() {
    let mut world = World::new();
    let [container, child] = world.containers();
    world.add(container, [child]);
    world.destroy(container).unwrap();
    for node in [container, child] {
        assert!(!world.contains(node));
        assert!(world.children(node).is_empty());
        let error = SceneError::UnknownNode(node);
        assert_eq!(world.set_position(node, (1.0, 1.0)), Err(error));
    }
}

/// "should not destroy children by default"
#[test]
fn children_can_outlive_their_parent() {
    let mut world = World::new();
    let [container, child] = world.containers();
    world.add(container, [child]);
    world.move_to(child, 3.0, 4.0);
    world.destroy_keeping_children(container).unwrap();
    assert!(!world.contains(container));
    assert!(world.contains(child));
    assert_eq!(world.parent(child), None);
    assert_eq!(world.position(child), (3.0, 4.0).into());
}

/// "should destroy render groups"
#[test]
fn render_groups_are_deleted_with_their_nodes() {
    let mut world = World::new();
    let (container, child) = (world.group(), world.group());
    let grandchild = world.square();
    world.add(child, [grandchild]);
    world.add(container, [child]);
    world.frame(container);
    assert_eq!(world.render_groups().len(), 2);
    world.destroy(container).unwrap();
    assert!(world.render_groups().is_empty());
    assert_eq!(world.render_group(container), None);
    assert_eq!(world.render_group(child), None);
}

/// "should detach destroyed children from their render layer"
#[test]
fn children_leave_their_layer_when_the_parent_is_deleted() {
    let mut world = World::new();
    let [parent, child] = world.containers();
    let layer = world.create(RenderLayer::new());
    world.add(parent, [child]);
    world.attach_to_layer(layer, child).unwrap();
    assert_eq!(world.layer_children(layer), [child]);
    assert_eq!(world.layer_of(child), Some(layer));
    world.destroy_keeping_children(parent).unwrap();
    assert!(world.layer_children(layer).is_empty());
    assert_eq!(world.layer_of(child), None);
}

#[test]
fn nothing_can_be_inside_of_itself() {
    let mut world = World::new();
    let [root, middle, leaf] = world.containers();
    world.add(root, [middle]);
    world.add(middle, [leaf]);
    for node in [root, middle, leaf] {
        let error = Err(SceneError::Cycle(node));
        assert_eq!(world.add_child(leaf, node), error);
        assert_eq!(
            world.add_child_at(leaf, node, 0),
            error.map_err(ChildError::from)
        );
        assert_eq!(world.reparent_child(leaf, node), error);
    }
    assert_eq!(world.children(root), [middle]);
    assert_eq!(world.children(middle), [leaf]);
}

#[test]
fn unknown_nodes_are_errors() {
    let mut world = World::new();
    let [container, gone] = world.containers();
    world.destroy(gone).unwrap();
    let error = SceneError::UnknownNode(gone);
    let scene: &mut Scene = &mut world;
    assert_eq!(scene.add_child(container, gone), Err(error));
    assert_eq!(scene.add_child(gone, container), Err(error));
    assert_eq!(scene.detach(gone), Err(error));
    assert_eq!(scene.destroy(gone), Err(error));
    assert_eq!(scene.destroy_keeping_children(gone), Err(error));
    assert_eq!(scene.reparent_child(container, gone), Err(error));
    let error = ChildError::Scene(error);
    assert_eq!(scene.remove_children(gone, 0..0), Err(error));
    assert_eq!(scene.child_at(gone, 0), Err(error));
    assert_eq!(scene.child_index(container, gone), Err(error));
    assert_eq!(scene.set_child_index(container, gone, 0), Err(error));
    assert_eq!(scene.swap_children(container, gone, gone), Err(error));
    assert_eq!(scene.replace_child(gone, container), Err(error));
    assert_eq!(scene.set_child_order(gone, &[]), Err(error));
}

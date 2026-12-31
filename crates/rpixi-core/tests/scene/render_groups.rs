// Ported from PixiJS v8.24.0 src/scene/container/__tests__/RenderGroup.test.ts, root-visibility.test.ts,
// renderable.test.ts, transform.test.ts, transform-alpha.test.ts, transform-blend.test.ts, transform-tint.test.ts,
// transform-visibility.test.ts and three cases of display-status.test.ts (MIT, see THIRD_PARTY_NOTICES.md).
//
// PixiJS looks into lists of what has to be updated. Here, the instructions say what became of it.

use std::cell::Cell;
use std::rc::Rc;

use rpixi_core::interface::{BlendMode, CacheOptions, NodeId, RenderGroupId};

use crate::support::{Block, World};

fn drawn_group(world: &World, owner: NodeId) -> &rpixi_core::interface::RenderGroup {
    let id = world.render_group(owner).unwrap();
    world.render_groups().get(id).unwrap()
}

fn id(world: &World, owner: NodeId) -> RenderGroupId {
    world.render_group(owner).unwrap()
}

/// "should set correct render group a child"
#[test]
fn a_render_group_draws_all_its_children() {
    let mut world = World::new();
    let container = world.container();
    let [before, after] = world.squares();
    world.add(container, [before]);
    world.set_render_group(container, true).unwrap();
    world.add(container, [after]);
    world.frame(container);
    assert_eq!(world.count_nodes(container), 2);
    let group = id(&world, container);
    assert_eq!([before, after].map(|node| world.group_of(node)), [group; 2]);
}

/// "should not enable a render group twice"
#[test]
fn a_render_group_stays_when_it_is_asked_for_again() {
    let mut world = World::new();
    let container = world.group();
    let group = world.render_group(container);
    world.set_render_group(container, true).unwrap();
    assert_eq!(world.render_group(container), group);
    assert_eq!(world.render_groups().len(), 1);
}

/// "should set correct render groups a child with a more complex scene graph"
#[test]
fn a_render_group_draws_nested_children() {
    let mut world = World::new();
    let root = world.group();
    let [first, second, a, b] = world.squares();
    world.add(root, [first, second]);
    world.add(second, [a, b]);
    world.frame(root);
    assert_eq!(world.count_nodes(root), 4);
    assert_eq!(world.group_of(a), id(&world, root));
    assert_eq!(world.render_group(second), None);
}

/// Two render groups, one in the other, both with squares: `[root, inner, child, inner_child, inner_child]`.
fn nested() -> (World, [NodeId; 5]) {
    let mut world = World::new();
    let (root, inner) = (world.group(), world.group());
    let [a, b, c] = world.squares();
    world.add(root, [a, inner]);
    world.add(inner, [b, c]);
    (world, [root, inner, a, b, c])
}

/// "should set multiple correct layer group a child with a more complex scene graph"
#[test]
fn a_nested_render_group_is_drawn_as_a_whole() {
    let (mut world, [root, inner, a, b, c]) = nested();
    world.frame(root);
    let [outer_id, inner_id] = [root, inner].map(|node| id(&world, node));
    assert_ne!(outer_id, inner_id);
    assert_eq!([world.count_nodes(root), world.count_groups(root)], [1, 1]);
    assert_eq!(
        [world.count_nodes(inner), world.count_groups(inner)],
        [2, 0]
    );
    let groups = [a, b, c].map(|node| world.group_of(node));
    assert_eq!(groups, [outer_id, inner_id, inner_id]);
}

/// "should set reparent from one render group to another group"
#[test]
fn a_child_can_move_to_another_render_group() {
    let (mut world, [root, inner, a, _, c]) = nested();
    world.frame(root);
    world.add(inner, [a]);
    world.frame(root);
    assert_eq!([world.count_nodes(root), world.count_nodes(inner)], [0, 3]);
    assert_eq!(world.group_of(a), id(&world, inner));
    assert_eq!(
        [world.count_groups(root), world.count_groups(inner)],
        [1, 0]
    );
    world.add(root, [c]);
    world.frame(root);
    assert_eq!([world.count_nodes(root), world.count_nodes(inner)], [1, 2]);
    assert_eq!(world.group_of(c), id(&world, root));
}

/// "should set reparent on render group to another"
#[test]
fn a_render_group_can_move_to_another_one() {
    let (mut world, [root, inner, a, b, _]) = nested();
    world.add(a, [inner]);
    let counts = |world: &World, node| [world.count_nodes(node), world.count_groups(node)];
    world.frame(root);
    assert_eq!(counts(&world, root), [1, 1]);
    assert_eq!(counts(&world, inner), [2, 0]);
    world.set_render_group(a, true).unwrap();
    world.frame(root);
    assert_eq!(counts(&world, root), [0, 1]);
    assert_eq!(counts(&world, a), [1, 1]);
    assert_eq!(counts(&world, inner), [2, 0]);
    world.add(root, [inner]);
    world.frame(root);
    assert_eq!(counts(&world, root), [0, 2]);
    assert_eq!(counts(&world, a), [1, 0]);
    assert_eq!(counts(&world, inner), [2, 0]);
    assert_eq!(world.group_of(b), id(&world, inner));
}

/// "should register update in the update array.."
#[test]
fn every_moved_node_is_updated_once() {
    let mut world = World::new();
    let root = world.group();
    let [child, parent, a, b] = world.squares();
    world.add(root, [child, parent]);
    world.add(parent, [a, b]);
    world.move_to(root, 100.0, 0.0);
    world.move_to(child, 100.0, 0.0);
    world.move_to(child, 110.0, 0.0);
    world.move_to(b, 30.0, 0.0);
    world.frame(root);
    let positions = [child, parent, a, b].map(|node| world.state(node).transform.tx);
    assert_eq!(positions, [110.0, 0.0, 0.0, 30.0]);
    // The transform of the render group itself does not concern what is in it.
    assert_eq!(drawn_group(&world, root).transform.tx, 100.0);
    world.move_to(parent, 5.0, 0.0);
    assert!(!world.rebuilds(root));
    let positions = [child, parent, a, b].map(|node| world.state(node).transform.tx);
    assert_eq!(positions, [110.0, 5.0, 5.0, 35.0]);
}

/// "should appear in update array correctly if it changes layer group"
#[test]
fn a_moved_child_is_updated_in_its_new_render_group() {
    let (mut world, [root, inner, a, b, _]) = nested();
    world.move_to(a, 100.0, 0.0);
    world.move_to(b, 1.0, 0.0);
    world.add(b, [a]);
    world.frame(root);
    assert_eq!(world.group_of(a), id(&world, inner));
    assert_eq!(world.state(a).transform.tx, 101.0);
}

/// "should appear in update array correctly if it changes layer group parents"
#[test]
fn a_moved_render_group_keeps_its_transform() {
    let (mut world, [root, inner, ..]) = nested();
    let (innermost, leaf) = (world.group(), world.square());
    world.add(innermost, [leaf]);
    world.add(inner, [innermost]);
    world.move_to(inner, 5.0, 0.0);
    world.move_to(innermost, 100.0, 0.0);
    world.frame(root);
    assert_eq!(drawn_group(&world, innermost).transform.tx, 105.0);
    world.add(root, [innermost]);
    world.frame(root);
    assert_eq!(drawn_group(&world, innermost).transform.tx, 100.0);
    world.move_to(innermost, 110.0, 0.0);
    assert!(!world.rebuilds(root));
    assert_eq!(drawn_group(&world, innermost).transform.tx, 110.0);
    assert_eq!(world.state(leaf).transform.tx, 0.0);
}

/// "should update layers correctly if you attach a render group and it has updated children..",
/// "should add and then remove the render group correctly"
#[test]
fn a_node_can_become_a_render_group_and_stop_being_one() {
    let mut world = World::new();
    let root = world.group();
    let [first, second, a, b] = world.squares();
    world.add(root, [first, second]);
    world.add(second, [a, b]);
    world.move_to(second, 10.0, 0.0);
    world.move_to(a, 100.0, 0.0);
    for _ in 0..2 {
        world.set_render_group(second, true).unwrap();
        world.frame(root);
        assert_eq!([world.count_nodes(root), world.count_groups(root)], [1, 1]);
        assert_eq!(world.count_nodes(second), 3);
        assert_eq!(world.state(a).transform.tx, 100.0);
        world.set_render_group(second, false).unwrap();
        world.frame(root);
        assert_eq!([world.count_nodes(root), world.count_groups(root)], [4, 0]);
        assert_eq!(world.render_group(second), None);
        assert_eq!(world.group_of(b), id(&world, root));
        assert_eq!(world.state(a).transform.tx, 110.0);
    }
    world.set_render_group(second, true).unwrap();
    world.detach(second).unwrap();
    world.frame(root);
    assert_eq!([world.count_nodes(root), world.count_groups(root)], [1, 0]);
}

/// "should flag a render group as dirty if a order is changed"
#[test]
fn a_new_order_is_a_new_structure() {
    let mut world = World::new();
    let root = world.group();
    let [a, b] = world.squares();
    world.add(root, [a, b]);
    world.frame(root);
    assert!(!world.rebuilds(root));
    world.add(root, [a]);
    assert!(world.rebuilds(root));
}

/// "should update the children on the first pass after conversion to render group"
#[test]
fn children_are_updated_when_their_parent_becomes_a_render_group() {
    let mut world = World::new();
    let (root, container, child) = (world.group(), world.container(), world.square());
    world.add(container, [child]);
    world.add(root, [container]);
    world.move_to(container, 10.0, 0.0);
    world.set_tint(container, [100; 3]).unwrap();
    world.frame(root);
    world.set_render_group(container, true).unwrap();
    world.frame(root);
    let state = world.state(child);
    assert_eq!((state.transform.tx, state.tint), (0.0, [255; 3]));
    let group = drawn_group(&world, container);
    assert_eq!((group.transform.tx, group.tint), (10.0, [100; 3]));
}

fn count_calls(world: &mut World, node: NodeId) -> Rc<Cell<u32>> {
    let calls = Rc::new(Cell::new(0));
    let counter = calls.clone();
    let run = Box::new(move |_: &mut _, _: &_| counter.set(counter.get() + 1));
    world.set_on_render(node, Some(run)).unwrap();
    calls
}

/// "should not duplicate onRender containers when reordering via addChildAt",
/// "should not duplicate onRender containers when reordering via setChildIndex",
/// "should flag a render group as dirty and reorder children via addChildAt",
/// "should unregister onRender via removeChild after reorders"
#[test]
fn callbacks_run_once_whatever_the_order() {
    let mut world = World::new();
    let root = world.group();
    let [a, b] = world.squares();
    world.add(root, [a, b]);
    let calls = count_calls(&mut world, a);
    world.frame(root);
    assert_eq!(calls.take(), 1);
    assert!(!world.rebuilds(root));
    assert_eq!(calls.take(), 1);
    world.add_child_at(root, a, 1).unwrap();
    assert_eq!(world.children(root), [b, a]);
    assert!(world.rebuilds(root));
    assert_eq!(calls.take(), 1);
    world.add_child_at(root, a, 0).unwrap();
    world.set_child_index(root, a, 1).unwrap();
    world.set_child_index(root, a, 0).unwrap();
    world.frame(root);
    assert_eq!(calls.take(), 1);
    world.detach(a).unwrap();
    world.frame(root);
    assert_eq!(calls.take(), 0);
}

/// See docs/DEVIATIONS.md
#[test]
fn callbacks_also_run_within_cached_groups() {
    let mut world = World::new();
    let (root, cached, group) = (world.group(), world.container(), world.group());
    let child = world.square();
    world.add(root, [cached]);
    world.add(cached, [group]);
    world.add(group, [child]);
    let cache = Some(CacheOptions::default());
    world.set_cache(cached, cache).unwrap();
    let calls = [cached, group, child].map(|node| count_calls(&mut world, node));
    for _ in 0..3 {
        world.frame(root);
    }
    assert_eq!(calls.map(|calls| calls.get()), [3; 3]);
}

/// "removeOnRender should leave the list unchanged when the container is not registered"
#[test]
fn removing_a_callback_leaves_the_others() {
    let mut world = World::new();
    let root = world.group();
    let [a, b, c] = world.containers();
    world.add(root, [a, b]);
    let calls = [a, b, c].map(|node| count_calls(&mut world, node));
    world.frame(root);
    world.set_on_render(c, None).unwrap();
    world.set_on_render(root, None).unwrap();
    world.frame(root);
    assert_eq!(calls.map(|calls| calls.get()), [2, 2, 0]);
}

/// "should not render when root container visibility is false", "should handle visibility inheritance correctly",
/// "should handle render group with mixed visible/invisible children", "should handle alpha = 0 properly for root
/// containers", "should show render group isRenderable works correctly"
#[test]
fn a_root_is_renderable_if_it_is_visible_and_not_transparent() {
    let mut world = World::new();
    let root = world.group();
    let [first, second] = world.containers();
    world.add(root, [first, second]);
    world.set_visible(second, false).unwrap();
    for _ in 0..2 {
        world.frame(root);
        assert!(world.is_renderable(root));
        world.set_visible(root, false).unwrap();
        assert!(!world.is_renderable(root));
        world.frame(root);
        assert!(!world.is_renderable(root));
        assert!(world.render_frame().is_none());
        world.set_visible(root, true).unwrap();
        world.set_alpha(root, 0.0).unwrap();
        assert!(!world.is_renderable(root));
        world.frame(root);
        // It is drawn anyway, which clears the target.
        assert!(world.render_frame().is_some());
        world.set_alpha(root, 1.0).unwrap();
    }
    world.set_visible(first, false).unwrap();
    assert!(world.is_renderable(root));
}

/// "should handle extreme alpha values with visibility"
#[test]
fn only_a_positive_alpha_is_renderable() {
    let mut world = World::new();
    let root = world.group();
    for (alpha, expected) in [(0.001, true), (0.0, false), (-0.5, false), (1.5, true)] {
        world.set_alpha(root, alpha).unwrap();
        world.frame(root);
        assert_eq!(world.is_renderable(root), expected);
    }
}

/// "should handle render group creation and destruction"
#[test]
fn a_render_group_can_come_and_go() {
    let mut world = World::new();
    let container = world.container();
    assert_eq!(world.render_group(container), None);
    world.set_render_group(container, true).unwrap();
    assert!(world.render_group(container).is_some());
    assert!(world.is_renderable(container));
    world.set_visible(container, false).unwrap();
    assert!(!world.is_renderable(container));
    world.set_render_group(container, false).unwrap();
    assert_eq!(world.render_group(container), None);
    assert!(world.render_groups().is_empty());
}

/// "should update display status correctly for root containers", "should demonstrate the actual bug: Application stage
/// visibility", "should traverse parents"
#[test]
fn a_hidden_parent_does_not_change_its_children() {
    let mut world = World::new();
    let root = world.group();
    let [parent, child] = world.containers();
    world.add(root, [parent]);
    world.add(parent, [child]);
    world.frame(root);
    assert!(
        [root, parent, child]
            .iter()
            .all(|node| world.is_shown(*node))
    );
    for hidden in [parent, root] {
        world.set_visible(hidden, false).unwrap();
        world.frame(root);
        assert!(!world.visible(hidden));
        assert!(world.visible(child));
        assert!(!world.is_shown(child));
    }
}

/// "should register a renderable update correctly in the render group",
/// "should register a renderable update only once on the render group"
#[test]
fn a_changed_view_is_updated_once() {
    let mut world = World::new();
    let (root, child) = (world.group(), world.square());
    world.add(root, [child]);
    world.frame(root);
    let runs = world.runs(child);
    for changes in 1..3 {
        for _ in 0..changes {
            world.view_mut::<Block>(child).unwrap();
        }
        let report = world.frame(root);
        assert_eq!(report.updated_views, [child]);
        assert_eq!(runs.update.take(), 1);
    }
    world.frame(root);
    assert_eq!(runs.update.get(), 0);
}

/// "should calculate local transform correctly", "should calculate local transform correctly after re-parenting",
/// "should not affect transform of removed container"
#[test]
fn transforms_are_relative_to_the_render_group() {
    let mut world = World::new();
    let root = world.group();
    let [container, child] = world.squares();
    world.add(root, [container]);
    world.add(container, [child]);
    world.move_to(container, 10.0, 0.0);
    world.move_to(child, 20.0, 0.0);
    let check = |world: &mut World, expected: [f32; 2]| {
        world.frame(root);
        let actual = [container, child].map(|node| world.state(node).transform.tx);
        assert_eq!(actual, expected);
    };
    check(&mut world, [10.0, 30.0]);
    world.move_to(root, 20.0, 0.0);
    check(&mut world, [10.0, 30.0]);
    world.add(root, [child]);
    check(&mut world, [10.0, 20.0]);
    world.detach(child).unwrap();
    world.move_to(container, 100.0, 0.0);
    world.frame(root);
    assert_eq!(world.state(container).transform.tx, 100.0);
    assert_eq!(world.emitted(child), None);
    assert_eq!(world.transform(child).tx, 20.0);
}

/// "should give a correct render group transform", "should give a correct world transform",
/// "should give the correct group transform for a renderGroup"
#[test]
fn a_new_render_group_takes_over_the_transform() {
    let mut world = World::new();
    let root = world.group();
    let [container, child] = world.squares();
    world.add(root, [container]);
    world.add(container, [child]);
    world.move_to(container, 10.0, 0.0);
    world.move_to(child, 20.0, 0.0);
    world.frame(root);
    let places = |world: &World| [container, child].map(|node| world.state(node).transform.tx);
    assert_eq!(places(&world), [10.0, 30.0]);
    assert_eq!(world.drawn_at(child), [30.0, 0.0]);
    world.set_render_group(container, true).unwrap();
    world.move_to(container, 20.0, 0.0);
    world.frame(root);
    assert_eq!(places(&world), [0.0, 20.0]);
    assert_eq!(drawn_group(&world, container).transform.tx, 20.0);
    assert_eq!(world.drawn_at(container), [20.0, 0.0]);
    assert_eq!(world.drawn_at(child), [40.0, 0.0]);
}

/// "should give a correct renderGroup transform"
#[test]
fn nested_render_groups_follow_what_is_around_them() {
    let mut world = World::new();
    let (root, container) = (world.group(), world.container());
    let (outer, inner) = (world.group(), world.group());
    world.add(root, [container]);
    world.add(container, [outer]);
    world.add(outer, [inner]);
    world.move_to(outer, 15.0, 0.0);
    world.move_to(inner, 10.0, 0.0);
    for (x, expected) in [(10.0, [25.0, 35.0]), (0.0, [15.0, 25.0])] {
        world.move_to(container, x, 0.0);
        world.frame(root);
        let actual = [outer, inner].map(|node| drawn_group(&world, node).transform.tx);
        assert_eq!(actual, expected);
    }
}

/// "should not update a container with a view if it is not visible"
#[test]
fn a_hidden_view_is_not_updated() {
    let mut world = World::new();
    let (root, child) = (world.group(), world.square());
    let [container, hidden] = world.containers();
    world.add(root, [container]);
    world.add(container, [hidden]);
    world.add(hidden, [child]);
    world.set_visible(hidden, false).unwrap();
    let runs = world.runs(child);
    for x in [10.0, 20.0, 20.0] {
        world.move_to(child, x, 0.0);
        world.view_mut::<Block>(child).unwrap();
        world.frame(root);
    }
    assert_eq!((runs.update.get(), runs.emit.get()), (0, 0));
    world.set_visible(hidden, true).unwrap();
    world.frame(root);
    assert_eq!(world.state(child).transform.tx, 20.0);
}

/// "should cap render group alpha to between zero and one", "should update cap alpha to 1"
#[test]
fn alpha_is_limited_when_it_is_drawn() {
    let mut world = World::new();
    let (root, parent, child) = (world.group(), world.container(), world.square());
    world.add(root, [parent]);
    world.add(parent, [child]);
    world.set_alpha(parent, 20.0).unwrap();
    world.set_alpha(child, 3.0).unwrap();
    assert!(world.alpha(child) > 0.99);
    world.frame(root);
    assert_eq!(world.state(child).alpha, 1.0);
    world.set_alpha(parent, -10.0).unwrap();
    assert!(world.alpha(parent) < 0.02);
    world.frame(root);
    assert_eq!(world.state(child).alpha, 0.0);
}

/// "should traverse alpha", "should update global alpha correctly"
#[test]
fn alpha_is_inherited() {
    let mut world = World::new();
    let (root, parent, child) = (world.group(), world.container(), world.square());
    world.add(root, [parent]);
    world.add(parent, [child]);
    world.set_alpha(parent, 0.5).unwrap();
    world.frame(root);
    assert_eq!(world.state(child).alpha, 0.5);
    world.set_alpha(child, 0.5).unwrap();
    world.frame(root);
    assert_eq!(world.state(child).alpha, 0.25);
    assert_eq!(world.state(child).tint, [255; 3]);
}

/// "should set and return alpha correctly", "should set and return tints correctly",
/// "should set and return both alpha and tint correctly"
#[test]
fn an_equal_alpha_or_tint_is_no_change() {
    let mut world = World::new();
    let (root, child) = (world.group(), world.square());
    world.add(root, [child]);
    let paint = |world: &mut World| {
        world.set_alpha(child, 0.5).unwrap();
        world.set_tint(child, [0xFF, 0, 0xFF]).unwrap();
        assert_eq!(world.alpha(child), 0.5);
        assert_eq!(world.tint(child), [0xFF, 0, 0xFF]);
        world.frame(root);
        drawn_group(world, root).instructions.revision()
    };
    let revision = paint(&mut world);
    assert_eq!(paint(&mut world), revision);
}

/// "should update global color (parent set only) correctly", "should update global color (child set only) correctly",
/// "should update global color (parent and child set) correctly"
#[test]
fn tints_are_inherited() {
    const RED: [u8; 3] = [0xFF, 0, 0];
    for (outer, inner, expected) in [
        (Some(RED), None, RED),
        (None, Some(RED), RED),
        (Some([0xFF, 0xFF, 0]), Some([0, 0x99, 0]), [0, 0x99, 0]),
    ] {
        let mut world = World::new();
        let (root, parent, child) = (world.group(), world.container(), world.square());
        world.add(root, [parent]);
        world.add(parent, [child]);
        for (node, tint) in [(parent, outer), (child, inner)] {
            if let Some(tint) = tint {
                world.set_tint(node, tint).unwrap();
            }
        }
        world.frame(root);
        assert_eq!(world.state(child).tint, expected);
        assert_eq!(world.state(child).alpha, 1.0);
    }
}

/// "should update  alpha and color with nested layer group correctly", "should update set world layer correctly"
#[test]
fn render_groups_keep_their_paint_to_themselves() {
    let mut world = World::new();
    let (root, inner, child) = (world.group(), world.group(), world.square());
    world.add(root, [inner]);
    world.add(inner, [child]);
    world.set_tint(inner, [0xFF, 0, 0]).unwrap();
    world.set_tint(child, [0, 0xFF, 0]).unwrap();
    world.set_alpha(root, 0.5).unwrap();
    world.frame(root);
    let state = world.state(child);
    assert_eq!((state.tint, state.alpha), ([0, 0xFF, 0], 1.0));
    let group = drawn_group(&world, inner);
    assert_eq!((group.tint, group.alpha), ([0xFF, 0, 0], 0.5));
}

/// "should not cause a rebuild if blend mode is changed on a layer", "should not cause a rebuild if visibility is changed
/// on a layer", "should not cause a rebuild if renderable is changed on a layer"
#[test]
fn a_root_can_change_without_a_new_structure() {
    let changes: [fn(&mut World, NodeId); 3] = [
        |world, root| world.set_blend(root, BlendMode::Add).unwrap(),
        |world, root| world.set_visible(root, false).unwrap(),
        |world, root| world.set_renderable(root, false).unwrap(),
    ];
    for (index, change) in changes.into_iter().enumerate() {
        let mut world = World::new();
        let (root, child) = (world.group(), world.square());
        // PixiJS has no child there, but then nothing could be different.
        world.add(root, [child]);
        world.frame(root);
        change(&mut world, root);
        assert!(!world.rebuilds(root), "change {index}");
        assert_eq!(world.state(child).blend, BlendMode::Normal);
    }
}

/// "should cause a rebuild if blend mode is changed on a child", "should cause a rebuild if visibility is changed on a
/// child", "should cause a rebuild if visibility is changed on a child before it is added"
#[test]
fn children_that_change_need_a_new_structure() {
    let mut world = World::new();
    let (root, container, child) = (world.group(), world.container(), world.square());
    world.set_visible(child, false).unwrap();
    world.set_visible(container, false).unwrap();
    world.add(container, [child]);
    world.add(root, [container]);
    assert!(world.rebuilds(root));
    assert_eq!(world.count_nodes(root), 0);
    world.set_visible(container, true).unwrap();
    world.frame(root);
    assert_eq!(world.count_nodes(root), 0);
    world.set_visible(child, true).unwrap();
    assert!(world.rebuilds(root));
    assert_eq!(world.count_nodes(root), 1);
    world.set_blend(child, BlendMode::Add).unwrap();
    assert!(world.rebuilds(root));
    assert_eq!(world.state(child).blend, BlendMode::Add);
    world.set_visible(child, false).unwrap();
    assert!(world.rebuilds(root));
    assert_eq!(world.count_nodes(root), 0);
}

/// As in PixiJS, a render group and its view have the blend mode from around it, but its content starts from normal.
#[test]
fn only_the_group_itself_is_blended_with_what_is_around_it() {
    let mut world = World::new();
    let (root, container, group) = (world.group(), world.container(), world.square());
    let child = world.square();
    world.set_render_group(group, true).unwrap();
    world.add(root, [container]);
    world.add(container, [group]);
    world.add(group, [child]);
    let blends = |world: &mut World, root: NodeId| {
        world.frame(root);
        let blend = |node| world.state(node).blend;
        (blend(group), blend(child), drawn_group(world, group).blend)
    };
    let normal = BlendMode::Normal;
    assert_eq!(blends(&mut world, root), (normal, normal, normal));
    for blend in [BlendMode::Add, BlendMode::Screen] {
        world.set_blend(container, blend).unwrap();
        assert_eq!(blends(&mut world, root), (blend, normal, blend));
    }
    world.set_blend(group, BlendMode::Multiply).unwrap();
    let multiply = BlendMode::Multiply;
    assert_eq!(blends(&mut world, root), (multiply, normal, multiply));
    // There is nothing around the root of a frame, whatever it has itself.
    assert_eq!(blends(&mut world, group), (normal, normal, normal));
    assert_eq!(blends(&mut world, root), (multiply, normal, multiply));
    world.set_blend(root, BlendMode::Add).unwrap();
    assert!(!world.rebuilds(root));
    // Without a group, it is inherited again.
    world.set_render_group(group, false).unwrap();
    world.frame(root);
    assert_eq!(world.state(child).blend, multiply);
}

/// "should inherit blend modes on the scene graph",
/// "should inherit blend modes when children swapped around on the scene graph"
#[test]
fn blend_modes_are_inherited() {
    let mut world = World::new();
    let (root, child) = (world.group(), world.square());
    let [normal, add] = world.containers();
    world.add(root, [normal, add]);
    world.set_blend(add, BlendMode::Add).unwrap();
    for (parent, expected) in [(normal, BlendMode::Normal), (add, BlendMode::Add)] {
        world.add(parent, [child]);
        world.frame(root);
        assert_eq!(world.state(child).blend, expected);
    }
}

/// "should inherit visibility on the scene graph", "should set both renderable and visible correctly in
/// layerVisibleRenderable prop"
#[test]
fn everything_that_hides_is_inherited() {
    let mut world = World::new();
    let (root, container, child) = (world.group(), world.container(), world.square());
    world.add(root, [container]);
    world.add(container, [child]);
    let hide: [fn(&mut World, NodeId, bool); 3] = [
        |world, node, hide| world.set_visible(node, !hide).unwrap(),
        |world, node, hide| world.set_renderable(node, !hide).unwrap(),
        |world, node, hide| world.set_culled(node, hide).unwrap(),
    ];
    for flags in 1..8 {
        for hidden in [true, false] {
            for (index, hide) in hide.iter().enumerate() {
                if flags & 1 << index != 0 {
                    hide(&mut world, container, hidden);
                }
            }
            world.frame(root);
            assert_eq!(world.is_shown(child), !hidden);
            assert_eq!(world.emitted(child).is_none(), hidden);
        }
    }
}

/// "should inherit visibility when children swapped around on the scene graph"
#[test]
fn visibility_depends_on_the_parent() {
    let mut world = World::new();
    let (root, child) = (world.group(), world.square());
    let [shown, hidden] = world.containers();
    world.add(root, [shown, hidden]);
    world.set_visible(hidden, false).unwrap();
    for (parent, expected) in [(shown, true), (hidden, false), (shown, true)] {
        world.add(parent, [child]);
        world.frame(root);
        assert_eq!(world.is_shown(child), expected);
        assert_eq!(world.emitted(child).is_some(), expected);
    }
}

/// Nodes with a render group are only looked at together with what is below them.
#[test]
fn a_render_group_is_shown_wherever_it_moves() {
    let mut world = World::new();
    let root = world.container();
    let [first, second] = world.containers();
    let (node, child) = (world.container(), world.square());
    world.add(root, [first, second]);
    world.add(first, [node]);
    world.add(node, [child]);
    let expect = |world: &World, shown: bool, case: &str| {
        for node in [node, child] {
            assert_eq!(world.is_shown(node), shown, "{case}");
        }
    };
    world.frame(root);
    world.set_render_group(node, true).unwrap();
    expect(&world, false, "a new group");
    world.frame(root);
    expect(&world, true, "a new group after a frame");
    world.add(second, [node]);
    assert!(!world.is_shown(node));
    for frame in 0..2 {
        world.frame(root);
        expect(&world, true, &format!("frame {frame} after a move"));
    }
    world.set_render_group(node, false).unwrap();
    world.frame(root);
    expect(&world, true, "no group any more");
    world
        .set_cache(node, Some(CacheOptions::default()))
        .unwrap();
    world.frame(root);
    world.add(first, [node]);
    world.frame(root);
    expect(&world, true, "a cached one after a move");
    world.set_visible(first, false).unwrap();
    world.frame(root);
    expect(&world, false, "hidden");
}

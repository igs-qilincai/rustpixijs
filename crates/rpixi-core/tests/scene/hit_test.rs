// `Reference` is ported from PixiJS v8.24.0 src/events/EventBoundary.ts (MIT, see THIRD_PARTY_NOTICES.md).

//! There are no unit tests of PixiJS for this that go without events. The last test compares with its algorithm.

use std::rc::Rc;

use rpixi_core::hit_test::Hit;
use rpixi_core::interface::{EventMode, HitArea, Mask, NodeId, NodeKind};
use rpixi_core::math::Point;
use rpixi_core::scene::RenderLayer;
use rpixi_core::shapes::{Circle, Rectangle};

use crate::support::{Block, Random, World};

const INSIDE: Point = Point::new(50.0, 50.0);
const OUTSIDE: Point = Point::new(500.0, 50.0);

fn hit(world: &mut World, root: NodeId, point: Point) -> Option<NodeId> {
    world.hit_test(root, point).unwrap().target
}

fn area(x: f32, y: f32, width: f32, height: f32) -> Option<HitArea> {
    Some(HitArea::Rectangle(Rectangle::new(x, y, width, height)))
}

/// A root with interactive squares, all at the same place.
fn squares<const N: usize>() -> (World, NodeId, [NodeId; N]) {
    let mut world = World::new();
    let root = world.container();
    let squares = world.squares();
    for square in squares {
        world.set_event_mode(square, EventMode::Static).unwrap();
    }
    world.add(root, squares);
    (world, root, squares)
}

#[test]
fn the_topmost_node_is_hit() {
    let (mut world, root, [below, above]) = squares();
    assert_eq!(hit(&mut world, root, INSIDE), Some(above));
    assert_eq!(hit(&mut world, root, OUTSIDE), None);
    world.set_child_index(root, above, 0).unwrap();
    assert_eq!(hit(&mut world, root, INSIDE), Some(below));
    world.move_to(below, 60.0, 0.0);
    assert_eq!(hit(&mut world, root, INSIDE), Some(above));
    assert_eq!(hit(&mut world, root, Point::new(150.0, 50.0)), Some(below));
}

#[test]
fn hidden_nodes_are_not_hit() {
    let (mut world, root, [below, above]) = squares();
    world.set_visible(above, false).unwrap();
    assert_eq!(hit(&mut world, root, INSIDE), Some(below));
    world.set_visible(above, true).unwrap();
    world.set_renderable(above, false).unwrap();
    assert_eq!(hit(&mut world, root, INSIDE), Some(below));
    world.set_renderable(above, true).unwrap();
    // It is only seen through, not gone.
    world.set_alpha(above, 0.0).unwrap();
    assert_eq!(hit(&mut world, root, INSIDE), Some(above));
    world.set_visible(root, false).unwrap();
    assert_eq!(hit(&mut world, root, INSIDE), None);
}

#[test]
fn the_mode_decides_who_gets_the_event() {
    use EventMode::{Auto, Dynamic, None as Nothing, Passive, Static};
    // Modes of the parent and the child, and whether one of them is hit.
    let cases = [
        (Passive, Passive, None),
        (Passive, Auto, None),
        (Passive, Static, Some(1)),
        (Passive, Dynamic, Some(1)),
        (Passive, Nothing, None),
        (Auto, Auto, None),
        (Auto, Static, Some(1)),
        (Static, Passive, Some(0)),
        (Static, Auto, Some(0)),
        (Static, Dynamic, Some(1)),
        (Static, Nothing, None),
        (Dynamic, Passive, Some(0)),
        (Nothing, Static, None),
    ];
    for (outer, inner, expected) in cases {
        let mut world = World::new();
        let [root, parent] = world.containers();
        let child = world.square();
        world.add(root, [parent]);
        world.add(parent, [child]);
        world.set_event_mode(parent, outer).unwrap();
        world.set_event_mode(child, inner).unwrap();
        let expected = expected.map(|index: usize| [parent, child][index]);
        let result = world.hit_test(root, INSIDE).unwrap();
        assert_eq!(result.target, expected, "{outer:?} {inner:?}");
        let has_dynamic = outer == Dynamic || inner == Dynamic;
        assert_eq!(result.has_dynamic, has_dynamic, "{outer:?} {inner:?}");
    }
}

#[test]
fn children_can_be_left_out() {
    let (mut world, root, [square]) = squares();
    let parent = world.square();
    world.add(root, [parent]);
    world.add(parent, [square]);
    world.move_to(square, 200.0, 0.0);
    let point = Point::new(250.0, 50.0);
    assert_eq!(hit(&mut world, root, point), Some(square));
    world.set_interactive_children(parent, false).unwrap();
    assert_eq!(hit(&mut world, root, point), None);
    assert_eq!(hit(&mut world, root, INSIDE), None);
    // Without its children, it is one shape.
    world.set_event_mode(parent, EventMode::Static).unwrap();
    assert_eq!(hit(&mut world, root, INSIDE), Some(parent));
    assert_eq!(hit(&mut world, root, point), None);
}

#[test]
fn a_hit_area_replaces_the_shape_and_limits_the_children() {
    let (mut world, root, [square]) = squares();
    let group = world.container();
    world.add(root, [group]);
    world.add(group, [square]);
    world.set_event_mode(group, EventMode::Static).unwrap();
    world.move_to(group, 10.0, 0.0);
    world.set_scale(group, (2.0, 2.0)).unwrap();
    // A container has no shape of its own.
    assert_eq!(hit(&mut world, root, Point::new(300.0, 50.0)), None);
    world
        .set_hit_area(group, area(0.0, 0.0, 200.0, 20.0))
        .unwrap();
    assert_eq!(hit(&mut world, root, Point::new(300.0, 39.0)), Some(group));
    assert_eq!(hit(&mut world, root, Point::new(100.0, 39.0)), Some(square));
    assert_eq!(hit(&mut world, root, Point::new(100.0, 41.0)), None);
    // It may also be smaller than what is drawn, or have any shape.
    world.set_hit_area(group, None).unwrap();
    let circle = Circle::new(50.0, 50.0, 10.0);
    world
        .set_hit_area(square, Some(HitArea::Circle(circle)))
        .unwrap();
    assert_eq!(
        hit(&mut world, root, Point::new(110.0, 100.0)),
        Some(square)
    );
    assert_eq!(hit(&mut world, root, Point::new(140.0, 100.0)), None);
    let custom = HitArea::Custom(Rc::new(|point| point.x > 90.0));
    world.set_hit_area(square, Some(custom)).unwrap();
    assert_eq!(hit(&mut world, root, Point::new(110.0, 100.0)), None);
    assert_eq!(
        hit(&mut world, root, Point::new(200.0, 100.0)),
        Some(square)
    );
}

#[test]
fn a_mask_limits_what_is_hit() {
    let (mut world, root, [square, mask]) = squares();
    world.set_mask(square, Some(Mask::new(mask))).unwrap();
    world.move_to(mask, 50.0, 0.0);
    assert_eq!(hit(&mut world, root, Point::new(40.0, 50.0)), None);
    assert_eq!(hit(&mut world, root, Point::new(60.0, 50.0)), Some(square));
    // The mask itself is never hit.
    assert_eq!(hit(&mut world, root, Point::new(120.0, 50.0)), None);
    // Its children do not count, as in PixiJS.
    let below = world.block(-50.0, 0.0, 50.0, 100.0);
    world.add(mask, [below]);
    assert_eq!(hit(&mut world, root, Point::new(40.0, 50.0)), None);
    world.set_mask(square, None).unwrap();
    assert_eq!(hit(&mut world, root, Point::new(10.0, 50.0)), Some(mask));
    world.detach(below).unwrap();
    assert_eq!(hit(&mut world, root, Point::new(10.0, 50.0)), Some(square));
    assert_eq!(hit(&mut world, root, Point::new(120.0, 50.0)), Some(mask));
}

#[test]
fn masks_can_be_anywhere() {
    let (mut world, root, [square]) = squares();
    let [near, far] = world.containers();
    world.add(root, [near, far]);
    world.add(near, [square]);
    world.move_to(near, 100.0, 0.0);
    world.move_to(far, 130.0, 0.0);
    let mask = world.square();
    world.set_mask(square, Some(Mask::new(mask))).unwrap();
    // Without a parent, it is relative to its user's surroundings.
    world.move_to(mask, 10.0, 0.0);
    let hits = |world: &mut World| {
        let points = (0..30).map(|step| step as f32 * 10.0 + 5.0);
        let hits = points.filter(|x| hit(world, root, Point::new(*x, 50.0)).is_some());
        let hits: Vec<_> = hits.collect();
        (hits[0], hits[hits.len() - 1])
    };
    let loose = hits(&mut world);
    // The same place in another branch.
    world.add(far, [mask]);
    assert_eq!(hits(&mut world), (145.0, 195.0));
    // Render groups make no difference.
    world.set_render_group(far, true).unwrap();
    assert_eq!(hits(&mut world), (145.0, 195.0));
    world.frame(root);
    assert_eq!(hits(&mut world), (145.0, 195.0));
    world.detach(mask).unwrap();
    assert_eq!(hits(&mut world), loose);
    world.destroy(mask).unwrap();
    assert_eq!(hits(&mut world), (105.0, 195.0));
}

/// The root of a frame is a render group, but this makes no difference for a layer.
#[test]
fn a_layer_that_was_drawn_alone_is_hit_as_before() {
    let mut world = World::new();
    let root = world.container();
    let layer = world.create(RenderLayer::new());
    let mask = world.square();
    world.add(root, [layer]);
    world.move_to(layer, 100.0, 0.0);
    world.set_event_mode(layer, EventMode::Static).unwrap();
    world
        .set_hit_area(layer, area(0.0, 0.0, 300.0, 100.0))
        .unwrap();
    world.set_mask(layer, Some(Mask::new(mask))).unwrap();
    // The mask has no parent, so it is where the root is.
    world.move_to(mask, 50.0, 0.0);
    for frame in [root, layer, root] {
        world.frame(frame);
        assert_eq!(hit(&mut world, root, Point::new(125.0, 50.0)), Some(layer));
        assert_eq!(hit(&mut world, root, Point::new(175.0, 50.0)), None);
    }
}

#[test]
fn views_that_changed_are_prepared_first() {
    let (mut world, root, [square]) = squares();
    world.frame(root);
    let runs = world.runs(square);
    let before = runs.prepare.get();
    assert_eq!(hit(&mut world, root, INSIDE), Some(square));
    assert_eq!(runs.prepare.get(), before);
    world.view_mut::<Block>(square).unwrap().area = Rectangle::new(450.0, 0.0, 100.0, 100.0);
    assert_eq!(hit(&mut world, root, INSIDE), None);
    assert_eq!(hit(&mut world, root, OUTSIDE), Some(square));
    assert_eq!(runs.prepare.get(), before + 1);
}

#[test]
fn all_interactive_nodes_can_be_collected() {
    let (mut world, root, [first, second, third]) = squares();
    let group = world.container();
    world.add(root, [group]);
    world.add(group, [first, second]);
    world.set_event_mode(group, EventMode::Dynamic).unwrap();
    world.move_to(second, 200.0, 0.0);
    // Those that are not under the point count, too. A mode of `None` still hides everything below.
    let none = world.container();
    let hidden = world.square();
    world.add(root, [none]);
    world.add(none, [hidden]);
    world.set_event_mode(none, EventMode::None).unwrap();
    world.set_event_mode(hidden, EventMode::Static).unwrap();
    let result = world.hit_test_all(root, INSIDE).unwrap();
    let interactive = vec![second, first, group, third];
    let expected = Hit {
        target: Some(first),
        interactive: interactive.clone(),
        has_dynamic: true,
    };
    assert_eq!(result, expected);
    // Neither do hit areas keep nodes out of the list.
    world.set_hit_area(group, area(0.0, 0.0, 1.0, 1.0)).unwrap();
    let result = world.hit_test_all(root, INSIDE).unwrap();
    assert_eq!(
        (result.target, result.interactive),
        (Some(third), interactive)
    );
}

#[test]
fn deep_trees_and_unknown_nodes_are_no_problem() {
    let (mut world, root, [square]) = squares();
    let mut parent = root;
    for _ in 0..rpixi_core::scene::MAX_DEPTH - 3 {
        let node = world.container();
        world.add(parent, [node]);
        world.move_to(node, 1.0, 0.0);
        parent = node;
    }
    world.add(parent, [square]);
    assert_eq!(hit(&mut world, root, INSIDE), None);
    let point = Point::new(rpixi_core::scene::MAX_DEPTH as f32, 50.0);
    assert_eq!(hit(&mut world, root, point), Some(square));
    world.destroy(root).unwrap();
    assert!(world.hit_test(root, point).is_err());
    assert!(world.hit_test_all(root, point).is_err());
}

/// The functions of PixiJS, simplified but not optimized.
struct Reference<'a> {
    world: &'a World,
    root: NodeId,
    masks: Vec<NodeId>,
    point: Point,
    hit: Vec<NodeId>,
    interactive: Vec<NodeId>,
}

impl Reference<'_> {
    fn is_skipped(&self, node: NodeId) -> bool {
        let world = self.world;
        let mode = world.event_mode(node);
        !world.visible(node)
            || !world.renderable(node)
            || self.masks.contains(&node)
            || mode == EventMode::None
            || mode == EventMode::Passive && !world.interactive_children(node)
    }

    fn local_point(&self, node: NodeId) -> Point {
        let mut path = vec![node];
        while let Some(parent) = self.world.parent(path[path.len() - 1])
            && path[path.len() - 1] != self.root
        {
            path.push(parent);
        }
        path.iter().rev().fold(self.point, |point, node| {
            self.world.transform(*node).apply_inverse(point)
        })
    }

    fn contains(&self, node: NodeId) -> bool {
        let point = self.local_point(node);
        self.world.hit_area(node).is_some()
            || self.world.view::<Block>(node).is_some_and(|view| {
                let area = view.area;
                !area.is_empty() && area.contains(point.x, point.y)
            })
    }

    fn is_pruned(&self, node: NodeId) -> bool {
        let point = self.local_point(node);
        let area = self.world.hit_area(node);
        area.is_some_and(|area| !area.contains(point))
            || self
                .world
                .mask(node)
                .is_some_and(|mask| !self.contains(mask.node))
    }

    fn mode_of(&self, child: NodeId, mode: EventMode) -> EventMode {
        if mode.is_interactive() {
            mode
        } else {
            self.world.event_mode(child)
        }
    }

    fn find(&self, node: NodeId, mode: EventMode) -> Option<Vec<NodeId>> {
        if self.is_skipped(node) || self.is_pruned(node) {
            return None;
        }
        let is_interactive = self.world.is_interactive(node);
        if self.world.interactive_children(node) {
            for &child in self.world.children(node).iter().rev() {
                if let Some(mut path) = self.find(child, self.mode_of(child, mode)) {
                    if !path.is_empty() || is_interactive {
                        path.push(node);
                    }
                    return Some(path);
                }
            }
        }
        let is_hit = mode.is_interactive() && self.contains(node);
        is_hit.then(|| if is_interactive { vec![node] } else { vec![] })
    }

    fn find_all(&mut self, node: NodeId, mode: EventMode, ignore: bool) -> Option<Vec<NodeId>> {
        if self.is_skipped(node) {
            return None;
        }
        let is_interactive = self.world.is_interactive(node);
        let mut found = false;
        if self.world.interactive_children(node) {
            let ignore = ignore || self.is_pruned(node);
            for &child in self.world.children(node).iter().rev() {
                if let Some(mut path) = self.find_all(child, self.mode_of(child, mode), ignore) {
                    if !path.is_empty() || is_interactive {
                        path.push(node);
                    }
                    if self.hit.is_empty() {
                        self.hit = path;
                    }
                    found = true;
                }
            }
        }
        if is_interactive {
            self.interactive.push(node);
        }
        if ignore || !self.hit.is_empty() {
            return None;
        }
        if found {
            return Some(self.hit.clone());
        }
        let is_hit = mode.is_interactive() && !self.is_pruned(node) && self.contains(node);
        is_hit.then(|| if is_interactive { vec![node] } else { vec![] })
    }
}

#[test]
fn random_scenes_give_the_same_as_the_algorithm_of_pixijs() {
    let modes = [
        EventMode::None,
        EventMode::Passive,
        EventMode::Passive,
        EventMode::Auto,
        EventMode::Static,
        EventMode::Static,
        EventMode::Dynamic,
    ];
    let mut hits = 0;
    for seed in 0..2_000 {
        let mut random = Random::new(seed);
        let mut world = World::new();
        let root = world.container();
        let mut nodes = vec![root];
        for _ in 0..random.below(24) {
            let node = match random.below(5) {
                0 | 1 => world.container(),
                2 => world.create(NodeKind::from(RenderLayer::new())),
                _ => {
                    let [x, y] = [(); 2].map(|()| random.below(8) as f32 * 10.0);
                    world.block(x, y, 40.0, 40.0)
                }
            };
            let parent = random.pick(&nodes);
            if world.add_child(parent, node).is_ok() {
                nodes.push(node);
            }
        }
        let mut masks = Vec::new();
        if random.one_in(3) {
            world.set_default_event_mode(random.pick(&modes));
        }
        for &node in &nodes {
            if !random.one_in(4) {
                world.set_event_mode(node, random.pick(&modes)).unwrap();
            }
            if random.one_in(2) {
                let [x, y] = [(); 2].map(|()| random.below(6) as f32 * 10.0 - 20.0);
                world.move_to(node, x, y);
            }
            if random.one_in(4) {
                world.set_scale(node, (2.0, 2.0)).unwrap();
            }
            if random.one_in(8) {
                let circle = Circle::new(20.0, 20.0, 30.0);
                world
                    .set_hit_area(node, Some(HitArea::Circle(circle)))
                    .unwrap();
            }
            if random.one_in(8) {
                world.set_interactive_children(node, false).unwrap();
            }
            if random.one_in(10) {
                world.set_visible(node, false).unwrap();
            }
            if random.one_in(6) {
                world.set_render_group(node, true).unwrap();
            }
            let mask = random.pick(&nodes);
            if random.one_in(6) && world.set_mask(node, Some(Mask::new(mask))).is_ok() {
                masks.push(mask);
            }
        }
        for _ in 0..6 {
            if random.one_in(3) {
                world.frame_with_errors(root);
            }
            let [x, y] = [(); 2].map(|()| random.below(12) as f32 * 10.0 + 3.0);
            let point = Point::new(x, y);
            let one = world.hit_test(root, point).unwrap();
            let all = world.hit_test_all(root, point).unwrap();
            let mut reference = Reference {
                world: &world,
                root,
                masks: masks.clone(),
                point,
                hit: Vec::new(),
                interactive: Vec::new(),
            };
            let mode = world.event_mode(root);
            let expected = reference.find(root, mode).unwrap_or_default();
            assert_eq!(one.target, expected.first().copied(), "seed {seed}");
            let expected = reference.find_all(root, mode, false).unwrap_or_default();
            // As in `createPointerEvent`.
            let expected = expected.first().or(reference.hit.first()).copied();
            assert_eq!(all.target, expected, "seed {seed}");
            assert_eq!(all.interactive, reference.interactive, "seed {seed}");
            hits += usize::from(one.target.is_some());
        }
    }
    assert!(hits > 1_000, "{hits}");
}

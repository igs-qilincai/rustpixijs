//! What frames cost, and what they refuse.

use std::time::{Duration, Instant};

use rpixi_core::bounds::Bounds;
use rpixi_core::interface::{
    CacheOptions, EmitContext, Mask, NodeId, Placement, PrepareContext, SceneError, Structure,
    UpdateContext, ValidateContext, View,
};
use rpixi_core::math::Point;
use rpixi_core::scene::{MAX_DEPTH, MAX_NESTED, RenderLayer, Sprite};

use crate::support::{Block, World};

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

/// The other flags are for those around it.
#[test]
fn a_root_only_has_to_be_visible() {
    let mut world = World::new();
    let root = world.container();
    let square = world.square();
    world.add(root, [square]);
    world.set_renderable(root, false).unwrap();
    world.frame(root);
    world.set_visible(root, false).unwrap();
    world.set_tint(root, [255, 0, 0]).unwrap();
    world.frame(root);
    assert!(world.render_frame().is_none());
    world.set_visible(root, true).unwrap();
    world.frame(root);
    let recording = world.record();
    let element = recording.elements().next().unwrap();
    assert_eq!(element.colors[0], [1.0, 0.0, 0.0, 1.0]);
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

/// Draws its children itself.
#[derive(Default)]
struct Frame {
    children: Vec<NodeId>,
}

impl View for Frame {
    fn prepare(&mut self, ctx: &mut PrepareContext<'_>) {
        self.children = ctx.children().to_vec();
        for child in &self.children {
            ctx.place_child(*child, Placement::default()).unwrap();
        }
    }

    fn bounds(&self) -> Bounds {
        Bounds::default()
    }

    fn validate(&mut self, _ctx: &mut ValidateContext<'_>) -> Structure {
        Structure::Unchanged
    }

    fn emit(&self, ctx: &mut EmitContext<'_>) {
        for child in &self.children {
            ctx.child(*child);
        }
    }

    fn update(&self, _ctx: &mut UpdateContext<'_>) {}

    fn accepts_children(&self) -> bool {
        true
    }
}

/// Puts one node into another one.
type Nest = fn(&mut World, NodeId, NodeId);

type Create = fn(&mut World) -> NodeId;

/// In browsers, there is 1 MB for the stack.
#[test]
fn the_deepest_scenes_fit_into_a_small_stack() {
    let child: Nest = |world, outer, inner| world.add(outer, [inner]);
    let group: Nest = |world, outer, inner| {
        world.add(outer, [inner]);
        world.set_render_group(inner, true).unwrap();
    };
    let mask: Nest = |world, outer, inner| {
        world.set_mask(outer, Some(Mask::new(inner))).unwrap();
    };
    let masked: Nest = |world, outer, inner| {
        let mask = world.create(Sprite::default());
        world.add(outer, [inner, mask]);
        world.set_mask(outer, Some(Mask::new(mask))).unwrap();
    };
    let mask_with_group: Nest = |world, outer, inner| {
        world.set_mask(outer, Some(Mask::new(inner))).unwrap();
        world.set_render_group(inner, true).unwrap();
    };
    let layer: Nest = |world, outer, inner| {
        let layer = world.create(RenderLayer::new());
        world.add(outer, [inner, layer]);
        world.attach_to_layer(layer, inner).unwrap();
    };
    let group_in_layer: Nest = |world, outer, inner| {
        let layer = world.create(RenderLayer::new());
        world.add(outer, [inner, layer]);
        world.attach_to_layer(layer, inner).unwrap();
        world.set_render_group(inner, true).unwrap();
    };
    let sprite = |world: &mut World| world.create(Sprite::default());
    let view = |world: &mut World| world.create_view(Frame::default());
    let cases: [(&str, u32, Create, Nest); 10] = [
        ("containers", MAX_DEPTH, World::container, child),
        ("sprites", MAX_DEPTH, sprite, child),
        ("layers", MAX_DEPTH / 4, World::container, layer),
        ("views", MAX_NESTED, view, child),
        ("groups", MAX_NESTED, World::container, group),
        ("groups of views", MAX_NESTED, view, group),
        ("masks", MAX_NESTED, World::square, mask),
        ("masked nodes", MAX_NESTED, World::container, masked),
        (
            "groups in masks",
            MAX_NESTED,
            World::square,
            mask_with_group,
        ),
        (
            "groups in layers",
            MAX_NESTED,
            World::container,
            group_in_layer,
        ),
    ];
    for (name, count, create, nest) in cases {
        println!("{name}");
        let run = move || {
            let mut world = World::new();
            let mut nodes = vec![world.square()];
            for _ in 0..count {
                let outer = create(&mut world);
                nest(&mut world, outer, nodes[nodes.len() - 1]);
                nodes.push(outer);
            }
            let root = nodes[nodes.len() - 1];
            if name == "layers" {
                // The scene has to find out where it is.
                world.set_render_group(nodes[0], true).unwrap();
            }
            for _ in 0..2 {
                world.frame(root);
                // The recording renderer needs more for each level of groups.
                if !name.starts_with("groups") {
                    assert!(world.record().elements().count() > 0);
                }
                world.global_bounds(root).unwrap();
                world.fast_global_bounds(root, true).unwrap();
                world.hit_test_all(root, Point::new(50.0, 50.0)).unwrap();
                world.preload(root).unwrap();
                world.global_transform(nodes[0]).unwrap();
                // Everything once more, from scratch.
                world.move_to(nodes[0], 1.0, 0.0);
                world.view_mut::<Block>(nodes[0]).unwrap().area.width += 1.0;
                world.set_visible(nodes[1], false).unwrap();
                world.frame(root);
                world.set_visible(nodes[1], true).unwrap();
            }
            world.destroy(root).unwrap();
        };
        let thread = std::thread::Builder::new().stack_size(1 << 20);
        thread.spawn(run).unwrap().join().unwrap();
    }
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

#[test]
fn views_groups_and_masks_can_be_nested_less_deeply() {
    let mut world = World::new();
    let mut views = vec![world.create_view(Frame::default())];
    for _ in 0..MAX_NESTED {
        let outer = world.create_view(Frame::default());
        let between = world.container();
        world.add(outer, [between]);
        world.add(between, [views[views.len() - 1]]);
        views.push(outer);
    }
    let top = views[views.len() - 1];
    let root = world.container();
    let too_deep = Err(SceneError::TooDeep(top));
    assert_eq!(world.add_child(root, top), too_deep);
    assert_eq!(world.set_mask(root, Some(Mask::new(top))), too_deep);
    let layer = world.create(RenderLayer::new());
    assert_eq!(world.attach_to_layer(layer, top), too_deep);

    // Views count once, even if they are groups.
    world.set_render_group(views[3], true).unwrap();
    let between = world.parent(views[3]).unwrap();
    let too_deep = Err(SceneError::TooDeep(between));
    assert_eq!(world.set_render_group(between, true), too_deep);
    let cache = Some(CacheOptions::default());
    assert_eq!(world.set_cache(between, cache), too_deep);
    let other = world.container();
    assert_eq!(world.set_mask(between, Some(Mask::new(other))), too_deep);
    assert!(world.mask(between).is_none());
    assert!(world.render_group(between).is_none());
    world.set_render_group(top, true).unwrap();
    world.frame(top);

    // One view less makes room for a group.
    let (last, holder) = (views[0], world.parent(views[0]).unwrap());
    world.detach(last).unwrap();
    world.set_render_group(between, true).unwrap();
    let too_deep = Err(SceneError::TooDeep(last));
    assert_eq!(world.add_child(holder, last), too_deep);
    world.set_render_group(between, false).unwrap();
    world.add(holder, [last]);
    world.frame(top);
}

/// Bounds are measured with the stack as well where there is a mask, whatever the mask is.
#[test]
fn nodes_with_masks_can_be_nested_less_deeply() {
    let mut world = World::new();
    let [root, mask, mut top] = world.containers();
    for _ in 0..MAX_NESTED {
        let outer = world.container();
        world.add(outer, [top]);
        world.set_mask(outer, Some(Mask::new(mask))).unwrap();
        top = outer;
    }
    let too_deep = Err(SceneError::TooDeep(top));
    assert_eq!(world.add_child(root, top), too_deep);
    world.set_mask(top, None).unwrap();
    world.add(root, [top]);
    world.frame(root);
}

/// The scene only looks again when something seems to be too deep.
#[test]
fn the_depth_of_what_is_gone_is_forgotten() {
    type Change = fn(&mut World, NodeId, NodeId);
    let kinds: [(Create, u32, Change, Change); 4] = [
        (
            World::container,
            MAX_DEPTH,
            |world, node, part| world.add(node, [part]),
            |world, _, part| world.detach(part).unwrap(),
        ),
        (
            World::container,
            MAX_DEPTH,
            |world, node, part| world.set_mask(node, Some(Mask::new(part))).unwrap(),
            |world, node, _| world.set_mask(node, None).unwrap(),
        ),
        (
            |world| world.create(RenderLayer::new()),
            MAX_DEPTH,
            |world, node, part| world.attach_to_layer(node, part).unwrap(),
            |world, _, part| world.detach_from_layer(part).unwrap(),
        ),
        (
            World::container,
            MAX_NESTED,
            |world, node, part| {
                if world.parent(part) != Some(node) {
                    world.add(node, [part]);
                }
                world.set_render_group(part, true).unwrap();
            },
            |world, _, part| world.set_render_group(part, false).unwrap(),
        ),
    ];
    for (create, limit, put, take) in kinds {
        let mut world = World::new();
        let node = create(&mut world);
        let is_nested = limit == MAX_NESTED;
        let below = |world: &mut World, length: u32| {
            let nodes = chain(world, length);
            for &node in &nodes[1..] {
                world.set_render_group(node, is_nested).unwrap();
            }
            nodes[0]
        };
        let deep = below(&mut world, limit);
        put(&mut world, node, deep);

        // This only fits after the scene has found out what all depths are.
        let [empty, above, user] = world.containers();
        let part = chain(&mut world, MAX_DEPTH)[0];
        world.add(empty, [part]);
        world.detach(part).unwrap();
        world.add(above, [empty]);

        let mask = Some(Mask::new(node));
        assert_eq!(world.set_mask(user, mask), Err(SceneError::TooDeep(node)));
        world.detach(empty).unwrap();
        world.add(empty, [part]);
        world.detach(part).unwrap();
        world.add(above, [empty]);
        take(&mut world, node, deep);
        world.set_mask(user, mask).unwrap();
    }
}

#[test]
fn masks_can_be_nested_from_the_outside_too() {
    let mut world = World::new();
    // Containers do not count themselves, only as masks.
    let mut last = world.container();
    let first = last;
    for _ in 0..MAX_NESTED {
        let mask = world.container();
        world.set_mask(last, Some(Mask::new(mask))).unwrap();
        last = mask;
    }
    let mask = world.container();
    let too_deep = Err(SceneError::TooDeep(mask));
    assert_eq!(world.set_mask(last, Some(Mask::new(mask))), too_deep);
    world.frame(first);
    // The same if the scene has to look again.
    let [parent, child] = world.containers();
    world.add(parent, [child]);
    world.detach(child).unwrap();
    assert_eq!(world.set_mask(last, Some(Mask::new(mask))), too_deep);
    world.add(parent, [child]);
    world.detach(child).unwrap();
    let too_deep = Err(SceneError::TooDeep(first));
    assert_eq!(world.set_mask(parent, Some(Mask::new(first))), too_deep);
}

/// A render group is nested in those around its layer as well. If it cannot be there, nothing has changed.
#[test]
fn a_refused_render_group_leaves_no_trace() {
    let mut world = World::new();
    let [parent, node] = world.containers();
    world.add(parent, [node]);
    let layer = world.create(RenderLayer::new());
    world.attach_to_layer(layer, node).unwrap();
    let nest = |world: &mut World, node: NodeId, count: u32| {
        let mut last = node;
        for _ in 0..count {
            let group = world.group();
            world.add(group, [last]);
            last = group;
        }
        last
    };
    nest(&mut world, layer, MAX_NESTED + 1);
    let too_deep = Err(SceneError::TooDeep(node));
    for _ in 0..3 {
        assert_eq!(world.set_render_group(node, true), too_deep);
    }
    assert!(world.render_group(node).is_none());
    nest(&mut world, parent, MAX_NESTED + 1);
}

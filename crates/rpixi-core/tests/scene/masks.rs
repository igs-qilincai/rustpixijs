//! Masks that are drawn away from their own place.

use std::rc::Rc;

use rpixi_core::interface::testing::Step;
use rpixi_core::interface::{
    CacheOptions, Effects, Filter, FilterProgram, FrameErrorKind, Mask, MaskMethod, NodeId,
    Payload, PipeId, SceneError, SectionKind,
};
use rpixi_core::math::Matrix;
use rpixi_core::scene::{RenderLayer, Sprite};
use rpixi_core::shapes::Rectangle;

use crate::support::{World, assert_bounds};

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

type Change<'a> = &'a dyn Fn(&mut World, &[NodeId]);

/// Runs the same steps in a scene without render groups and in one with them, and expects the same picture.
fn compare(
    build: impl Fn(&mut World) -> (NodeId, Vec<NodeId>),
    groups: &[usize],
    steps: &[Change<'_>],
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

const STEPS: [Change<'static>; 9] = [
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
    let steps: [Change<'_>; 6] = [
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
    let steps: [Change<'_>; 3] = [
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
        let [root, first] = world.containers();
        let mut below = first;
        for _ in 0..60 {
            let level = world.container();
            let squares: [_; 2] = world.squares();
            world.add(level, squares);
            for square in squares {
                world.set_mask(square, Some(Mask::new(below))).unwrap();
            }
            below = level;
        }
        // Finding out how deep that gets has to end as well.
        let deeper: [_; 3] = world.containers();
        world.add(deeper[1], [deeper[2]]);
        world.add(deeper[0], [deeper[1]]);
        world.add(first, [deeper[0]]);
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

/// The corners of the sprite `mask` where it is a mask, and its colors.
fn sprite_mask(world: &mut World, root: NodeId, mask: NodeId) -> Option<([[f32; 2]; 2], [f32; 4])> {
    world.frame(root);
    let recording = world.record();
    let mut elements = recording.elements().filter(|element| element.node == mask);
    let element = elements.next()?;
    assert!(elements.next().is_none());
    let positions = &element.positions;
    Some(([positions[0], positions[2]], element.colors[0]))
}

/// The bounds that masks have in their sections.
fn mask_bounds(world: &mut World, root: NodeId) -> Vec<[f32; 4]> {
    world.frame(root);
    let recording = world.record();
    let bounds = recording.steps.iter().filter_map(|step| match step {
        Step::BeginSection {
            kind: SectionKind::Mask { .. },
            mask_bounds,
            ..
        } => Some(mask_bounds.rectangle()),
        _ => None,
    });
    let corners = |area: Rectangle| [area.left(), area.top(), area.right(), area.bottom()];
    bounds.map(corners).collect()
}

/// Checked with the renderer of PixiJS, which only samples the texture with the transform of the sprite.
#[test]
fn sprites_mask_with_their_texture_wherever_they_are_hidden() {
    const WHITE: [f32; 4] = [1.0; 4];
    let hide: [fn(&mut World, [NodeId; 3]); 6] = [
        |_, _| {},
        |world, [holder, ..]| world.set_visible(holder, false).unwrap(),
        |world, [holder, ..]| world.set_renderable(holder, false).unwrap(),
        |world, [holder, ..]| {
            world.set_render_group(holder, true).unwrap();
            world.set_visible(holder, false).unwrap();
        },
        |world, [.., mask]| world.set_renderable(mask, false).unwrap(),
        |world, [_, inner, mask]| {
            world.set_culled(mask, true).unwrap();
            world.set_visible(inner, false).unwrap();
            world.set_render_group(mask, true).unwrap();
        },
    ];
    for (index, hide) in hide.into_iter().enumerate() {
        for (early, user_group) in [(false, false), (true, false), (false, true)] {
            let mut world = World::new();
            let [root, user, holder, inner] = world.containers();
            let square = world.square();
            let texture = world.texture(8, 8);
            let mask = world.create(Sprite::new(texture));
            world.add(root, [user, holder]);
            world.add(user, [square]);
            world.add(holder, [inner]);
            world.add(inner, [mask]);
            world.move_to(user, 50.0, 0.0);
            world.set_render_group(user, user_group).unwrap();
            world.move_to(holder, 10.0, 0.0);
            world.move_to(mask, 1.0, 0.0);
            world.set_alpha(inner, 0.5).unwrap();
            world.set_tint(mask, [0, 255, 255]).unwrap();
            if early {
                hide(&mut world, [holder, inner, mask]);
            }
            world.set_mask(square, Some(Mask::new(mask))).unwrap();
            let seen = |world: &mut World| sprite_mask(world, root, mask).unwrap();
            assert_eq!(seen(&mut world), ([[11.0, 0.0], [19.0, 8.0]], WHITE));
            if !early {
                hide(&mut world, [holder, inner, mask]);
            }
            assert_eq!(
                seen(&mut world),
                ([[11.0, 0.0], [19.0, 8.0]], WHITE),
                "{index}"
            );

            // Whatever moves it only takes new transforms.
            for (node, x) in [(inner, 14.0), (mask, 15.0), (holder, 25.0)] {
                let distance = if node == inner { 3.0 } else { 2.0 };
                world.move_to(node, if node == holder { 20.0 } else { distance }, 0.0);
                assert!(!world.rebuilds(root));
                assert_eq!(seen(&mut world).0[0], [x, 0.0], "{index}");
                // Bounds are relative to the render group.
                let x = if user_group { x - 50.0 } else { x };
                assert_eq!(mask_bounds(&mut world, root), [[x, 0.0, x + 8.0, 8.0]]);
            }
            world.move_to(root, 100.0, 0.0);
            assert_eq!(seen(&mut world).0[0], [125.0, 0.0]);

            // So does another texture.
            let other = world.texture(4, 4);
            world.view_mut::<Sprite>(mask).unwrap().set_texture(other);
            assert!(!world.rebuilds(root));
            assert_eq!(seen(&mut world).0, [[125.0, 0.0], [129.0, 4.0]]);

            world.set_renderable(mask, true).unwrap();
            world.set_culled(mask, false).unwrap();
            for node in [holder, inner] {
                world.set_visible(node, true).unwrap();
                world.set_renderable(node, true).unwrap();
            }
            assert_eq!(seen(&mut world), ([[125.0, 0.0], [129.0, 4.0]], WHITE));
            world.set_mask(square, None).unwrap();
            assert!(mask_bounds(&mut world, root).is_empty());
        }
    }
}

/// Questions prepare sprites before the next frame does.
#[test]
fn a_mask_shows_its_new_texture_after_a_question() {
    let mut world = World::new();
    let [root, holder, user] = world.containers();
    let square = world.square();
    let texture = world.texture(8, 8);
    let mask = world.create(Sprite::new(texture));
    world.add(root, [holder]);
    world.add(holder, [user, mask]);
    world.add(user, [square]);
    world.set_mask(user, Some(Mask::new(mask))).unwrap();
    for node in [holder, user] {
        world.set_render_group(node, true).unwrap();
    }
    let corners = |world: &mut World| sprite_mask(world, root, mask).unwrap().0;
    assert_eq!(corners(&mut world), [[0.0, 0.0], [8.0, 8.0]]);

    let other = world.texture(4, 4);
    world.view_mut::<Sprite>(mask).unwrap().set_texture(other);
    assert_bounds(&world.local_bounds(mask).unwrap(), [0.0, 0.0, 4.0, 4.0]);
    for is_group in [false, true] {
        world.set_render_group(holder, is_group).unwrap();
    }
    assert_eq!(corners(&mut world), [[0.0, 0.0], [4.0, 4.0]]);
}

/// Nobody walks through hidden groups, so the mask has to notice itself what is around it.
#[test]
fn a_hidden_sprite_masks_at_its_place_when_groups_around_it_disappear() {
    let mut world = World::new();
    let [root, user] = world.containers();
    let [outer, hidden] = [(); 2].map(|()| world.group());
    let square = world.square();
    let texture = world.texture(8, 8);
    let mask = world.create(Sprite::new(texture));
    world.add(root, [user, outer]);
    world.add(user, [square]);
    world.add(outer, [hidden]);
    world.add(hidden, [mask]);
    world.set_render_group(user, true).unwrap();
    world.set_visible(hidden, false).unwrap();
    world.set_mask(square, Some(Mask::new(mask))).unwrap();
    let steps = [(10.0, true), (20.0, false), (30.0, false), (40.0, true)];
    for (x, group) in steps {
        world.set_render_group(outer, group).unwrap();
        world.move_to(outer, x, 0.0);
        let [corner, _] = sprite_mask(&mut world, root, mask).unwrap().0;
        assert_eq!(corner, [x, 0.0]);
    }
    world.set_renderable(mask, false).unwrap();
    for (x, shown) in steps {
        world.set_visible(hidden, shown).unwrap();
        world.move_to(hidden, x, 0.0);
        let [corner, _] = sprite_mask(&mut world, root, mask).unwrap().0;
        assert_eq!(corner, [40.0 + x, 0.0]);
    }
}

#[test]
fn a_hidden_sprite_without_a_parent_masks_where_it_would_be_shown() {
    for group in [false, true] {
        let mut world = World::new();
        let root = world.container();
        let square = world.square();
        let texture = world.texture(8, 8);
        let mask = world.create(Sprite::new(texture));
        world.add(root, [square]);
        world.set_render_group(mask, group).unwrap();
        world.set_mask(square, Some(Mask::new(mask))).unwrap();
        for x in [10.0, 20.0] {
            world.move_to(mask, x, 0.0);
            for renderable in [true, false, true] {
                world.set_renderable(mask, renderable).unwrap();
                let [corner, _] = sprite_mask(&mut world, root, mask).unwrap().0;
                assert_eq!(corner, [x, 0.0], "{group}, {renderable}");
            }
        }
    }
}

/// As a stencil, the sprite is a shape like all others: hidden ones mask everything, and children count.
#[test]
fn a_sprite_can_be_a_stencil() {
    let mut world = World::new();
    let root = world.container();
    let [square, child] = world.squares();
    let texture = world.texture(8, 8);
    let mask = world.create(Sprite::new(texture));
    world.add(root, [square, mask]);
    world.add(mask, [child]);
    let stencil = Mask {
        method: Some(MaskMethod::Stencil),
        ..Mask::new(mask)
    };
    world.set_mask(square, Some(stencil)).unwrap();
    for renderable in [true, false, true] {
        world.set_renderable(mask, renderable).unwrap();
        world.frame(root);
        assert_eq!(world.count_nodes(root), if renderable { 3 } else { 1 });
    }
}

/// PixiJS measures it then as if it was empty, and leaves out masks that are empty.
#[test]
fn a_sprite_that_is_hidden_itself_only_masks_inversely() {
    let mut world = World::new();
    let root = world.container();
    let square = world.square();
    let texture = world.texture(8, 8);
    let mask = world.create(Sprite::new(texture));
    world.add(root, [square, mask]);
    for inverse in [false, true, false] {
        let settings = Mask {
            inverse,
            ..Mask::new(mask)
        };
        world.set_mask(square, Some(settings)).unwrap();
        for visible in [true, false, true] {
            world.set_visible(mask, visible).unwrap();
            let count = usize::from(visible || inverse);
            assert_eq!(mask_bounds(&mut world, root).len(), count);
            assert_eq!(world.count_nodes(root), 1 + count);
        }
    }
    // Everything else masks nothing but what can be seen of it.
    let hidden = world.square();
    world.add(root, [hidden]);
    world.set_visible(hidden, false).unwrap();
    world.set_mask(square, Some(Mask::new(hidden))).unwrap();
    assert_eq!(mask_bounds(&mut world, root), [[0.0; 4]]);
    assert_eq!(world.count_nodes(root), 2);
}

/// A sprite is no picture as a mask, but a texture.
#[test]
fn only_the_sprite_itself_is_an_alpha_mask() {
    let mut world = World::new();
    let [root, holder] = world.containers();
    let [square, other] = world.squares();
    let texture = world.texture(8, 8);
    let mask = world.create(Sprite::new(texture));
    let layer = world.create(RenderLayer::new());
    world.add(root, [square, holder, layer]);
    world.add(holder, [mask]);
    world.set_mask(square, Some(Mask::new(mask))).unwrap();
    world.set_mask(mask, Some(Mask::new(other))).unwrap();
    world.attach_to_layer(layer, mask).unwrap();
    world.set_round_pixels(mask, true).unwrap();
    let place = Some(([[0.0, 0.0], [8.0, 8.0]], [1.0; 4]));
    assert_eq!(sprite_mask(&mut world, root, mask), place);
    assert_eq!(world.count_nodes(root), 2);
    assert!(!world.state(mask).round_pixels);
}

/// PixiJS hides everything below a sprite that is a mask, even if it is another mask.
#[test]
fn a_mask_can_be_below_a_sprite_that_is_a_mask() {
    let mut world = World::new();
    let root = world.container();
    let [first, second, below] = world.squares();
    let texture = world.texture(8, 8);
    let sprite = world.create(Sprite::new(texture));
    world.add(root, [first, second, sprite]);
    world.add(sprite, [below]);
    world.set_mask(first, Some(Mask::new(sprite))).unwrap();
    world.set_mask(second, Some(Mask::new(below))).unwrap();
    world.frame(root);
    let recording = world.record();
    let nodes = recording.elements().map(|element| element.node);
    assert_eq!(nodes.collect::<Vec<_>>(), [sprite, first, below, second]);
}

/// Nobody needs to know where a mask is if nothing is drawn with it.
#[test]
fn views_around_unused_masks_do_not_run() {
    let mut world = World::new();
    let root = world.container();
    let [user, holder] = world.squares();
    let texture = world.texture(8, 8);
    let mask = world.create(Sprite::new(texture));
    world.add(root, [user, holder]);
    world.add(holder, [mask]);
    world.set_mask(user, Some(Mask::new(mask))).unwrap();
    world.set_renderable(holder, false).unwrap();
    let runs = world.runs(holder);
    for (visible, count) in [(false, 0), (true, 1), (false, 1)] {
        world.set_visible(user, visible).unwrap();
        world.frame(root);
        assert_eq!(runs.prepare.get(), count);
        world.mark_changed(holder).unwrap();
    }
}

/// Everything outside of these would be missing.
#[test]
fn filters_cover_all_that_masks_leave_visible() {
    for (inverse, is_hidden) in [(true, false), (false, true)] {
        let mut world = World::new();
        let [root, holder] = world.containers();
        let content = world.square();
        let mask = if is_hidden {
            let texture = world.texture(4, 4);
            world.create(Sprite::new(texture))
        } else {
            world.block(0.0, 0.0, 4.0, 4.0)
        };
        world.add(root, [holder, mask]);
        world.add(holder, [content]);
        world.set_visible(mask, !is_hidden).unwrap();
        let program = FilterProgram::Pipe {
            pipe: PipeId("alpha"),
            parameters: Payload::new(()),
        };
        let effects = Effects {
            filters: Some([Filter::new(program)].into()),
            ..Effects::default()
        };
        world.set_effects(holder, effects).unwrap();
        let mask = Mask {
            inverse,
            ..Mask::new(mask)
        };
        world.set_mask(content, Some(mask)).unwrap();
        world.frame(root);
        let recording = world.record();
        let bounds = recording.steps.iter().find_map(|step| match step {
            Step::BeginSection {
                kind: SectionKind::Filter { .. },
                bounds,
                ..
            } => Some(bounds),
            _ => None,
        });
        assert_bounds(bounds.unwrap(), [0.0, 0.0, 100.0, 100.0]);
    }
}

/// The visual scene `stencil-nested-render-group`: a picture with a filter is a render group and has its own child as its
/// mask.
#[test]
fn a_render_group_can_be_masked_by_its_own_child() {
    let mut world = World::new();
    let root = world.container();
    let [picture, mask] = world.squares();
    world.add(root, [picture]);
    world.add(picture, [mask]);
    world.move_to(picture, 10.0, 10.0);
    world.set_alpha(mask, 0.5).unwrap();
    let program = FilterProgram::Pipe {
        pipe: PipeId("alpha"),
        parameters: Payload::new(()),
    };
    let filters: Rc<[Filter]> = [Filter::new(program)].into();
    let effects = Effects {
        filters: Some(filters),
        ..Effects::default()
    };
    world.set_effects(picture, effects).unwrap();
    world.set_mask(picture, Some(Mask::new(mask))).unwrap();
    world.set_render_group(picture, true).unwrap();
    world.frame(root);
    let recording = world.record();
    let steps = recording.steps.iter().map(|step| match step {
        Step::BeginGroup(_) => "group",
        Step::BeginSection {
            kind: SectionKind::Mask { .. },
            ..
        } => "mask",
        Step::BeginSection {
            kind: SectionKind::Filter { .. },
            ..
        } => "filter",
        Step::Element(element) if element.node == mask => "shape",
        Step::Element(_) => "picture",
        Step::MaskReady => "ready",
        Step::EndSection { .. } | Step::EndGroup => "end",
        _ => "other",
    });
    let steps: Vec<_> = steps.collect();
    let expected = [
        "group", "group", "mask", "shape", "ready", "filter", "picture", "end", "end", "end", "end",
    ];
    assert_eq!(steps, expected);
    for element in recording.elements() {
        assert_eq!(element.positions[0], [10.0, 10.0]);
    }
}

/// The bounds of the mask change although nothing about it does: its own mask was not a part of the frame before.
#[test]
fn bounds_of_masks_depend_on_what_the_frame_contains() {
    let mut world = World::new();
    let [root, user] = world.containers();
    let texture = world.texture(8, 16);
    let mask = world.create(Sprite::new(texture));
    let inner = world.block(0.0, 0.0, 4.0, 4.0);
    world.add(root, [user, inner]);
    world.set_mask(user, Some(Mask::new(mask))).unwrap();
    world.set_mask(mask, Some(Mask::new(inner))).unwrap();
    for _ in 0..2 {
        world.frame(mask);
        assert_eq!(mask_bounds(&mut world, user), [[0.0, 0.0, 8.0, 16.0]]);
        assert_eq!(mask_bounds(&mut world, root), [[0.0, 0.0, 4.0, 4.0]]);
    }
}

/// A hidden sprite limits what it masks, and that is itself a mask here.
#[test]
fn bounds_of_a_mask_with_a_hidden_mask() {
    let mut world = World::new();
    let root = world.container();
    let user = world.square();
    let [mask, inner] = [(8, 16), (4, 4)].map(|(width, height)| {
        let texture = world.texture(width, height);
        world.create(Sprite::new(texture))
    });
    world.add(root, [user, mask, inner]);
    world.set_renderable(inner, false).unwrap();
    world.set_mask(user, Some(Mask::new(mask))).unwrap();
    world.set_mask(mask, Some(Mask::new(inner))).unwrap();
    assert_eq!(mask_bounds(&mut world, root)[0], [0.0, 0.0, 4.0, 4.0]);
}

/// Nothing is drawn where it is, so only the mask itself can tell where that is.
#[test]
fn a_hidden_mask_without_a_parent_moves() {
    for is_group in [false, true] {
        let mut world = World::new();
        let root = world.container();
        let user = world.square();
        let texture = world.texture(8, 8);
        let mask = world.create(Sprite::new(texture));
        world.add(root, [user]);
        world.set_render_group(mask, is_group).unwrap();
        world.set_renderable(mask, false).unwrap();
        world.set_mask(user, Some(Mask::new(mask))).unwrap();
        for x in [2.0, 5.0] {
            world.move_to(mask, x, 0.0);
            assert_eq!(mask_bounds(&mut world, root), [[x, 0.0, x + 8.0, 8.0]]);
            let (corners, _) = sprite_mask(&mut world, root, mask).unwrap();
            assert_eq!(corners, [[x, 0.0], [x + 8.0, 8.0]]);
        }
    }
}

/// As a stencil, a hidden sprite masks everything, but its texture still counts for the other user.
#[test]
fn a_hidden_sprite_can_be_two_kinds_of_masks() {
    let methods = [MaskMethod::Alpha, MaskMethod::Stencil];
    for order in [[0, 1], [1, 0]] {
        let mut world = World::new();
        let [root, cached] = world.containers();
        let first = world.block(0.0, 0.0, 2.0, 2.0);
        let second = world.block(4.0, 4.0, 2.0, 2.0);
        let texture = world.texture(8, 8);
        let mask = world.create(Sprite::new(texture));
        world.add(root, [cached, mask]);
        world.add(cached, order.map(|index| [first, second][index]));
        world.set_renderable(mask, false).unwrap();
        for (user, method) in [first, second].into_iter().zip(methods) {
            let mask = Mask {
                method: Some(method),
                ..Mask::new(mask)
            };
            world.set_mask(user, Some(mask)).unwrap();
        }
        let options = CacheOptions::default();
        world.set_cache(cached, Some(options)).unwrap();
        world.frame(root);
        let group = world.render_group(cached).unwrap();
        let bounds = &world.render_groups().get(group).unwrap().bounds;
        assert_bounds(bounds, [0.0, 0.0, 2.0, 2.0]);
    }
}

/// Before the first frame, nobody knows what the mask does.
#[test]
fn a_preload_contains_masks_that_were_never_drawn() {
    let mut world = World::new();
    let root = world.container();
    let user = world.square();
    let texture = world.texture(8, 8);
    let mask = world.create(Sprite::new(texture));
    world.add(root, [user, mask]);
    world.set_mask(user, Some(Mask::new(mask))).unwrap();
    let preload = world.preload(root).unwrap();
    let frame = preload.frame(&mut world.textures);
    let nodes = frame.groups.get(frame.root).unwrap().instructions.nodes();
    let nodes: Vec<_> = nodes.iter().map(|state| state.node).collect();
    assert_eq!(nodes, [user, mask]);
}

/// A container with a square is used by something that is used by something else, which is in a cached group. The users
/// are layers if they do not use it as a mask.
fn nested_users(world: &mut World, masks: [bool; 2]) -> (NodeId, Vec<NodeId>) {
    let [root, cached, inner] = world.containers();
    let shape = world.square();
    world.add(root, [cached, inner]);
    world.add(inner, [shape]);
    world.move_to(cached, 100.0, 0.0);
    world.move_to(inner, 30.0, 0.0);
    let options = CacheOptions::default();
    world.set_cache(cached, Some(options)).unwrap();
    let mut nodes = vec![cached, inner, shape];
    let mut used = inner;
    for (is_mask, parent) in masks.into_iter().zip([root, cached]) {
        let (holder, user) = (world.container(), world.square());
        world.add(parent, [holder]);
        world.add(holder, [user]);
        nodes.extend([holder, user]);
        if is_mask {
            world.set_mask(user, Some(Mask::new(used))).unwrap();
        } else {
            let layer = world.create(RenderLayer::new());
            world.add(holder, [layer]);
            world.attach_to_layer(layer, used).unwrap();
        }
        used = holder;
    }
    (root, nodes)
}

#[test]
fn groups_are_drawn_where_the_users_of_their_users_are() {
    let steps: [Change<'_>; 3] = [
        &|world, nodes| world.move_to(nodes[0], 90.0, 0.0),
        &|world, nodes| world.move_to(nodes[1], 20.0, 0.0),
        &|world, nodes| world.set_render_group(nodes[0], false).unwrap(),
    ];
    for masks in [[true, true], [true, false], [false, true], [false, false]] {
        compare(|world| nested_users(world, masks), &[1], &steps);
        compare(|world| nested_users(world, masks), &[3], &steps);
        compare(|world| nested_users(world, masks), &[1, 3], &steps);
    }
}

/// Those who draw a mask or a layer in another render group do not see how its parent moves.
#[test]
fn a_mask_changes_while_it_gets_another_parent() {
    for in_layer in [false, true] {
        for is_new in [false, true] {
            let mut world = World::new();
            let [root, around, holder, mask, group, user] = world.containers();
            let texture = world.texture(8, 8);
            let [old, inner, new] = [(); 3].map(|()| world.create(Sprite::new(texture.clone())));
            world.set_render_group(group, true).unwrap();
            world.set_render_group(inner, true).unwrap();
            world.add(root, [around, group]);
            world.add(around, [holder]);
            world.add(holder, [mask]);
            world.add(mask, [old, inner]);
            if in_layer {
                let layer = world.create(RenderLayer::new());
                world.add(group, [layer]);
                world.attach_to_layer(layer, mask).unwrap();
            } else {
                world.add(group, [user]);
                world.set_mask(user, Some(Mask::new(mask))).unwrap();
            }
            world.frame(root);
            assert!(world.emitted(old).is_some());

            world.detach(holder).unwrap();
            let parent = if is_new { world.container() } else { around };
            world.add(parent, [holder]);
            if is_new {
                world.add(around, [parent]);
            }
            world.detach(old).unwrap();
            world.set_render_group(inner, false).unwrap();
            world.add(mask, [new]);
            world.frame(root);
            assert!(world.emitted(old).is_none());
            assert!(world.emitted(new).is_some());
            // The render group of a part of it is gone.
            world.record();
        }
    }
}

/// The same for masks and nodes in layers that are render groups and drawn in several places.
#[test]
fn a_shared_mask_changes_while_it_gets_another_parent() {
    for has_group in [false, true] {
        let mut world = World::new();
        let [root, around, holder, mask, group, inner, outer] = world.containers();
        let texture = world.texture(8, 8);
        let [old, new, first, second] =
            [(); 4].map(|()| world.create(Sprite::new(texture.clone())));
        world.set_render_group(group, true).unwrap();
        world
            .set_cache(inner, Some(CacheOptions::default()))
            .unwrap();
        world.set_render_group(mask, has_group).unwrap();
        world.move_to(inner, 50.0, 0.0);
        world.add(root, [around, outer]);
        world.add(outer, [group, inner]);
        world.add(around, [holder]);
        world.add(holder, [mask]);
        world.add(mask, [old]);
        world.add(group, [first]);
        world.add(inner, [second]);
        for user in [first, second] {
            world
                .set_mask(
                    user,
                    Some(Mask {
                        method: Some(MaskMethod::Stencil),
                        ..Mask::new(mask)
                    }),
                )
                .unwrap();
        }
        world.frame(root);
        let count = |world: &mut World, node| {
            world
                .record()
                .elements()
                .filter(|element| element.node == node)
                .count()
        };
        assert_eq!(count(&mut world, old), 2, "group: {has_group}");

        world.detach(holder).unwrap();
        world.add(around, [holder]);
        world.detach(old).unwrap();
        world.add(mask, [new]);
        world.frame(root);
        assert_eq!(
            [old, new].map(|node| count(&mut world, node)),
            [0, 2],
            "group: {has_group}"
        );
    }
}

/// A mask without a parent is where its user is, but a part of it can have a user somewhere else.
#[test]
fn masks_within_masks_are_where_their_users_are() {
    for case in 0..8 {
        let [is_split, tree_is_group, shape_is_group] = [1, 2, 4].map(|bit| case & bit != 0);
        let mut world = World::new();
        let [root, near, far, tree, part] = world.containers();
        let [first, second, inner, shape] = world.squares();
        world.add(root, [near, far]);
        world.add(near, [first]);
        world.add(far, [second]);
        world.add(tree, [part]);
        world.add(part, [inner]);
        if is_split {
            world.set_mask(first, Some(Mask::new(tree))).unwrap();
            world.set_mask(second, Some(Mask::new(part))).unwrap();
        } else {
            world.set_mask(second, Some(Mask::new(tree))).unwrap();
        }
        world.set_mask(inner, Some(Mask::new(shape))).unwrap();
        for (node, is_group) in [
            (near, true),
            (far, true),
            (tree, tree_is_group),
            (shape, shape_is_group),
        ] {
            world.set_render_group(node, is_group).unwrap();
        }
        for x in [50.0, 70.0] {
            world.move_to(far, x, 0.0);
            world.frame(root);
            let recording = world.record();
            for node in [second, inner, shape] {
                let element = recording.elements().find(|element| element.node == node);
                assert_eq!(element.unwrap().positions[0][0], x, "case {case}");
            }
        }
    }
}

/// Nothing else changes for the render group that uses the mask.
#[test]
fn a_mask_is_at_its_place_after_something_around_it_became_a_render_group() {
    let mut world = World::new();
    let [root, holder, group] = world.containers();
    let [user, mask] = world.squares();
    world.set_render_group(group, true).unwrap();
    world.add(root, [holder, group]);
    world.add(holder, [mask]);
    world.add(group, [user]);
    world.move_to(holder, 30.0, 0.0);
    world.set_mask(user, Some(Mask::new(mask))).unwrap();
    for is_group in [false, true, false] {
        world.set_render_group(holder, is_group).unwrap();
        world.frame(root);
        let recording = world.record();
        let element = recording.elements().find(|element| element.node == mask);
        assert_eq!(element.unwrap().positions[0][0], 30.0, "group: {is_group}");
    }
}

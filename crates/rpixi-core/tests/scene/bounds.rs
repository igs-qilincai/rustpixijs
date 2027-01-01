// Ported from PixiJS v8.24.0 src/scene/container/__tests__/getGlobalBounds.test.ts and getLocalBounds.test.ts
// (MIT, see THIRD_PARTY_NOTICES.md).

use std::f32::consts::{FRAC_PI_2, PI};

use rpixi_core::interface::{Mask, MaskMethod, NodeId, TextureFrame};
use rpixi_core::math::Point;
use rpixi_core::scene::Sprite;
use rpixi_core::shapes::Rectangle;

use crate::support::{Block, World, assert_bounds};

const NOTHING: Option<[f32; 4]> = None;
const SQUARE: [f32; 4] = [0.0, 0.0, 100.0, 100.0];

#[track_caller]
fn assert_global(world: &mut World, node: NodeId, expected: impl Into<Option<[f32; 4]>>) {
    assert_bounds(&world.global_bounds(node).unwrap(), expected);
}

#[track_caller]
fn assert_local(world: &mut World, node: NodeId, expected: impl Into<Option<[f32; 4]>>) {
    assert_bounds(&world.local_bounds(node).unwrap(), expected);
}

/// A square in a container in a render group.
fn start(nested_group: bool) -> (World, [NodeId; 3]) {
    let mut world = World::new();
    let (root, child) = (world.group(), world.square());
    let container = if nested_group {
        world.group()
    } else {
        world.container()
    };
    world.add(container, [child]);
    world.add(root, [container]);
    (world, [root, container, child])
}

/// Global: "should measure correctly", "should measure correctly with transforms",
/// "should measure correctly with nested layer groups transforms",
/// "should measure correctly with child has a modified parent transforms"
#[test]
fn global_bounds_include_all_transforms() {
    for nested_group in [false, true] {
        let (mut world, [root, container, child]) = start(nested_group);
        assert_global(&mut world, root, SQUARE);
        world.move_to(container, 100.0, 0.0);
        for node in [root, container, child] {
            assert_global(&mut world, node, [100.0, 0.0, 200.0, 100.0]);
        }
        world.move_to(child, -100.0, 0.0);
        for node in [root, container, child] {
            assert_global(&mut world, node, SQUARE);
        }
    }
}

/// Global: "should measure correctly skip transforms". Asking without an update means asking for the last frame.
#[test]
fn drawn_bounds_do_not_follow_until_the_next_frame() {
    let (mut world, [root, container, child]) = start(true);
    world.frame(root);
    world.move_to(container, 100.0, 0.0);
    world.move_to(child, 100.0, 0.0);
    let bounds = world.fast_global_bounds(child, false).unwrap();
    assert_bounds(&bounds, SQUARE);
    world.frame(root);
    let bounds = world.fast_global_bounds(child, false).unwrap();
    assert_bounds(&bounds, [200.0, 0.0, 300.0, 100.0]);
}

/// Global: "should measure correctly multiple children"
#[test]
fn global_bounds_contain_all_children() {
    let (mut world, [root, container, _]) = start(true);
    let [second, third] = world.squares();
    world.move_to(second, 0.0, 100.0);
    world.move_to(container, 100.0, 0.0);
    world.add(container, [second]);
    assert_global(&mut world, container, [100.0, 0.0, 200.0, 200.0]);
    world.move_to(third, -200.0, 0.0);
    world.add(container, [third]);
    assert_global(&mut world, root, [-100.0, 0.0, 200.0, 200.0]);
}

/// "should measure correctly with visibility" for both, "should measure correctly without child visibility"
#[test]
fn hidden_children_do_not_count() {
    let (mut world, [root, container, child]) = start(true);
    world.set_visible(child, false).unwrap();
    for node in [root, container] {
        assert_global(&mut world, node, NOTHING);
        assert_local(&mut world, node, NOTHING);
    }
    // Asked for itself, only the local bounds of a hidden node are there.
    assert_global(&mut world, child, NOTHING);
    assert_local(&mut world, child, SQUARE);
    world.set_visible(child, true).unwrap();
    // That it is not drawn for another reason does not matter.
    world.set_renderable(child, false).unwrap();
    assert_global(&mut world, root, SQUARE);
    assert_local(&mut world, container, SQUARE);
}

/// "should measure with effects correctly" for both, "should addMaskBounds correctly", "should addMaskLocalBounds
/// correctly". The effect of PixiJS that enlarges bounds has no counterpart, a mask is the only one with bounds.
#[test]
fn masks_limit_bounds() {
    let (mut world, [root, container, child]) = start(true);
    let large = world.block(-10.0, -10.0, 120.0, 120.0);
    world.add(container, [large]);
    assert_global(&mut world, root, [-10.0, -10.0, 110.0, 110.0]);
    world.set_mask(large, Some(Mask::new(child))).unwrap();
    for node in [root, container, large] {
        assert_global(&mut world, node, SQUARE);
        assert_local(&mut world, node, SQUARE);
    }
    // The mask itself is not drawn, and with it everything below it.
    assert_global(&mut world, child, NOTHING);
}

/// PixiJS reduces bounds to the area that is cut out, see DEVIATIONS.md.
#[test]
fn inverse_masks_do_not_limit_bounds() {
    for method in [MaskMethod::Stencil, MaskMethod::Alpha] {
        let mut world = World::new();
        let (root, content) = (world.container(), world.square());
        let hole = world.block(20.0, 20.0, 10.0, 10.0);
        world.add(root, [content, hole]);
        let inverse = Mask {
            inverse: true,
            method: Some(method),
            ..Mask::new(hole)
        };
        world.set_mask(content, Some(inverse)).unwrap();
        // Preparing the hole can wait until a frame actually needs to draw it.
        assert_local(&mut world, root, SQUARE);
        assert_eq!(world.runs(content).prepare.get(), 1);
        assert_eq!(world.runs(hole).prepare.get(), 0);
        for node in [root, content] {
            assert_global(&mut world, node, SQUARE);
            assert_local(&mut world, node, SQUARE);
            world.frame(root);
            let bounds = world.fast_global_bounds(node, false).unwrap();
            assert_bounds(&bounds, SQUARE);
        }
    }
}

/// Global: "should addMaskBounds correctly with existing bounds"
#[test]
fn a_masked_node_does_not_limit_its_siblings() {
    let mut world = World::new();
    let container = world.container();
    let background = world.block(0.0, 0.0, 500.0, 500.0);
    let masked = world.block(50.0, 50.0, 200.0, 200.0);
    let mask = world.block(100.0, 100.0, 100.0, 100.0);
    world.add(container, [background, masked, mask]);
    world.set_mask(masked, Some(Mask::new(mask))).unwrap();
    assert_global(&mut world, container, [0.0, 0.0, 500.0, 500.0]);
    assert_global(&mut world, masked, [100.0, 100.0, 200.0, 200.0]);
}

/// PixiJS lets them enlarge what is around them, see DEVIATIONS.md.
#[test]
fn nothing_is_left_of_what_a_mask_hides() {
    let mut world = World::new();
    let (root, content) = (world.container(), world.square());
    let hidden = world.block(-19.0, -28.0, 24.0, 24.0);
    let mask = world.block(200.0, -40.0, 30.0, 200.0);
    world.add(root, [content, hidden, mask]);
    world.set_mask(hidden, Some(Mask::new(mask))).unwrap();
    assert_global(&mut world, root, SQUARE);
    assert_local(&mut world, root, SQUARE);
    world.frame(root);
    let bounds = world.fast_global_bounds(root, false).unwrap();
    assert_bounds(&bounds, SQUARE);
}

/// PixiJS counts the area of the mask, see DEVIATIONS.md.
#[test]
fn masks_of_nothing_do_not_count() {
    for is_group in [false, true] {
        let mut world = World::new();
        let (root, content, empty) = (world.container(), world.square(), world.container());
        let mask = world.block(200.0, -40.0, 30.0, 200.0);
        world.add(root, [content, empty, mask]);
        world.set_render_group(empty, is_group).unwrap();
        world.set_mask(empty, Some(Mask::new(mask))).unwrap();
        assert_global(&mut world, root, SQUARE);
        assert_local(&mut world, root, SQUARE);
        world.frame(root);
        let bounds = world.fast_global_bounds(root, false).unwrap();
        assert_bounds(&bounds, SQUARE);
    }
}

/// Global: "should get global bounds correctly with a render group"
#[test]
fn nested_render_groups_count_once() {
    let mut world = World::new();
    let [root, middle, group] = world.containers();
    let child = world.square();
    world.set_render_group(root, true).unwrap();
    world.set_render_group(group, true).unwrap();
    world.set_scale(group, (2.0, 2.0)).unwrap();
    world.move_to(group, 50.0, 0.0);
    world.move_to(child, 100.0, 0.0);
    world.add(root, [middle]);
    world.add(middle, [group]);
    world.add(group, [child]);
    world.frame(root);
    assert_eq!(world.drawn_at(child), [250.0, 0.0]);
    assert_global(&mut world, root, [250.0, 0.0, 450.0, 200.0]);
}

const AREA: Rectangle = Rectangle::new(0.0, 0.0, 500.0, 500.0);

/// "should get global bounds correctly if a container has boundsArea specified",
/// "should get global bounds correctly if a containers children has boundsArea specified",
/// "should get local bounds correctly if a container has boundsArea specified",
/// "should get local bounds correctly if a containers children has boundsArea specified"
#[test]
fn a_bounds_area_replaces_the_content() {
    let mut world = World::new();
    let [container, child] = world.containers();
    let content = world.block(0.0, 0.0, 1000.0, 1000.0);
    world.set_bounds_area(container, Some(AREA)).unwrap();
    assert_eq!(world.bounds_area(container), Some(AREA));
    assert_global(&mut world, container, [0.0, 0.0, 500.0, 500.0]);
    world.move_to(container, 100.0, 0.0);
    assert_global(&mut world, container, [100.0, 0.0, 600.0, 500.0]);
    assert_local(&mut world, container, [0.0, 0.0, 500.0, 500.0]);

    world.add(child, [content]);
    world.add(container, [child]);
    world.set_bounds_area(container, None).unwrap();
    assert_local(&mut world, container, [0.0, 0.0, 1000.0, 1000.0]);
    world.set_bounds_area(child, Some(AREA)).unwrap();
    assert_local(&mut world, container, [0.0, 0.0, 500.0, 500.0]);
    world.set_scale(child, (0.5, 0.5)).unwrap();
    assert_global(&mut world, container, [100.0, 0.0, 350.0, 250.0]);
    assert_local(&mut world, container, [0.0, 0.0, 250.0, 250.0]);
}

/// Global: "should get global bounds correctly if a container has renderables with empty bounds"
#[test]
fn empty_views_do_not_count() {
    let mut world = World::new();
    let container = world.container();
    let full = world.block(0.0, 0.0, 10.0, 10.0);
    let empty = world.block(0.0, 0.0, 0.0, 0.0);
    world.add(container, [full, empty]);
    assert_global(&mut world, container, [0.0, 0.0, 10.0, 10.0]);
    world.set_rotation(container, FRAC_PI_2).unwrap();
    let bounds = world.global_bounds(container).unwrap().rectangle();
    assert!(bounds.left().abs() + 10.0 < 20.001 && bounds.bottom() < 10.001);
}

/// Local: "should measure correctly", "should measure with children correctly",
/// "should measure with multiple children correctly"
#[test]
fn local_bounds_leave_out_the_own_transform() {
    let (mut world, [root, container, child]) = start(true);
    world.move_to(container, 100.0, 0.0);
    assert_local(&mut world, child, SQUARE);
    assert_local(&mut world, root, [100.0, 0.0, 200.0, 100.0]);
    assert_local(&mut world, container, SQUARE);
    let second = world.square();
    world.move_to(second, 0.0, 100.0);
    world.add(container, [second]);
    assert_local(&mut world, root, [100.0, 0.0, 200.0, 200.0]);
    assert_local(&mut world, container, [0.0, 0.0, 100.0, 200.0]);
}

/// Local: "should addMaskLocalBounds correctly if mask is not child of the masked element"
#[test]
fn a_mask_elsewhere_counts_at_its_global_place() {
    let mut world = World::new();
    let (root, masked) = (world.group(), world.container());
    let (child, mask) = (world.block(-10.0, -10.0, 120.0, 120.0), world.square());
    world.move_to(mask, 50.0, 0.0);
    world.add(masked, [child]);
    world.add(root, [masked, mask]);
    world.set_mask(masked, Some(Mask::new(mask))).unwrap();
    assert_local(&mut world, masked, [50.0, 0.0, 110.0, 100.0]);
}

/// Local: "should addMaskLocalBounds if there are multiple masks in the container",
/// "should addMaskLocalBounds if there are multiple nested masks in the container"
#[test]
fn every_mask_limits_its_own_user() {
    for has_background in [false, true] {
        let mut world = World::new();
        let (root, container) = (world.group(), world.group());
        world.add(root, [container]);
        for (x, expected) in [
            (0.0, [0.0, 0.0, 50.0, 50.0]),
            (100.0, [0.0, 0.0, 150.0, 50.0]),
        ] {
            let parent = world.container();
            if has_background {
                let background = world.block(0.0, 0.0, 50.0, 50.0);
                world.add(parent, [background]);
            }
            let (content, mask) = (world.square(), world.block(0.0, 0.0, 50.0, 50.0));
            let stencil = Mask {
                method: Some(MaskMethod::Stencil),
                ..Mask::new(mask)
            };
            world.set_mask(content, Some(stencil)).unwrap();
            world.add(parent, [content, mask]);
            world.move_to(parent, x, 0.0);
            world.add(container, [parent]);
            assert_local(&mut world, container, expected);
        }
    }
}

/// Local: "should measure trimmed sprite correctly"
#[test]
fn the_size_of_a_sprite_includes_what_was_trimmed() {
    let mut world = World::new();
    let texture = world.texture(200, 200);
    texture.set_frame(TextureFrame {
        frame: Some(Rectangle::new(0.0, 0.0, 200.0, 200.0)),
        trim: Some(Rectangle::new(20.0, 20.0, 160.0, 160.0)),
        ..TextureFrame::default()
    });
    let sprite = world.create(Sprite::new(texture));
    assert_eq!(world.size(sprite), Ok(Point::splat(200.0)));
}

/// Local: "should calculate correct bounds when target has a mask"
#[test]
fn the_own_mask_limits_local_bounds() {
    let mut world = World::new();
    let root = world.container();
    let content = world.block(0.0, 0.0, 50.0, 50.0);
    let mask = world.block(10.0, 10.0, 10.0, 10.0);
    world.add(root, [content, mask]);
    world.set_mask(root, Some(Mask::new(mask))).unwrap();
    assert_local(&mut world, root, [10.0, 10.0, 20.0, 20.0]);
}

/// Local: "should cache local bounds on a container", "should not invalidate local bounds cache container if it changes
/// its local transform"
#[test]
fn local_bounds_are_remembered_until_something_changes() {
    let mut world = World::new();
    let container = world.container();
    let child = world.block(0.0, 0.0, 500.0, 500.0);
    world.set_scale(child, (0.5, 0.5)).unwrap();
    world.add(container, [child]);
    let runs = world.runs(child);
    for (scale, expected) in [(0.5, 250.0), (1.0, 500.0)] {
        world.set_scale(child, (scale, scale)).unwrap();
        runs.bounds.set(0);
        assert_local(&mut world, container, [0.0, 0.0, expected, expected]);
        assert!(runs.bounds.take() > 0);
        assert_local(&mut world, container, [0.0, 0.0, expected, expected]);
        world.move_to(container, scale, 0.0);
        assert_local(&mut world, container, [0.0, 0.0, expected, expected]);
        assert_eq!(runs.bounds.get(), 0);
    }
}

/// Local: "should invalidate local bounds cache on a container if a view changes",
/// "should invalidate local bounds cache container view changes"
#[test]
fn local_bounds_follow_the_views() {
    let mut world = World::new();
    let container = world.container();
    let texture = world.texture(10, 10);
    let sprite = world.create(Sprite::new(texture));
    world.add(container, [sprite]);
    for node in [container, sprite] {
        assert_local(&mut world, node, [0.0, 0.0, 10.0, 10.0]);
    }
    let texture = world.texture(1, 1);
    world
        .view_mut::<Sprite>(sprite)
        .unwrap()
        .set_texture(texture);
    for node in [container, sprite] {
        assert_local(&mut world, node, [0.0, 0.0, 1.0, 1.0]);
    }
}

/// Local: "should measure correctly if a children were added and removed",
/// "should measure correctly if a nested child has been added and removed"
#[test]
fn local_bounds_follow_the_children() {
    let mut world = World::new();
    let [root, container] = world.containers();
    let child = world.square();
    world.add(root, [container]);
    let check = |world: &mut World, expected: Option<[f32; 4]>| {
        assert_local(world, container, expected);
        assert_local(world, root, expected);
    };
    check(&mut world, NOTHING);
    world.add(container, [child]);
    check(&mut world, Some(SQUARE));
    world.detach(child).unwrap();
    check(&mut world, NOTHING);
    world.add(container, [child]);
    check(&mut world, Some(SQUARE));
    world.remove_children(container, 0..1).unwrap();
    check(&mut world, NOTHING);
}

/// Local: "should not return Infinity bounds when rotated child contains empty Graphics"
#[test]
fn turned_empty_views_do_not_make_bounds_infinite() {
    let mut world = World::new();
    let [parent, turned] = world.containers();
    world.set_rotation(turned, PI * 1.5).unwrap();
    let (empty, child) = (world.block(0.0, 0.0, 0.0, 0.0), world.square());
    world.add(turned, [empty, child]);
    world.add(parent, [turned]);
    let bounds = world.local_bounds(parent).unwrap();
    let sides = [bounds.min_x, bounds.min_y, bounds.max_x, bounds.max_y];
    assert!(sides.iter().all(|side| side.is_finite()));
}

/// Asking again and again, as in a hit test, must not walk through a large scene every time.
#[test]
fn only_what_changed_is_measured_again() {
    let mut world = World::new();
    let [root, first, second] = world.containers();
    let (a, b) = (world.square(), world.square());
    world.add(first, [a]);
    world.add(second, [b]);
    world.add(root, [first, second]);
    assert_local(&mut world, first, SQUARE);
    assert_local(&mut world, second, SQUARE);
    let runs = [a, b].map(|node| world.runs(node));
    for runs in &runs {
        runs.bounds.set(0);
    }
    world.view_mut::<Block>(a).unwrap().area.width = 50.0;
    assert_local(&mut world, first, [0.0, 0.0, 50.0, 100.0]);
    assert_local(&mut world, second, SQUARE);
    assert!(runs[0].bounds.get() > 0);
    assert_eq!(runs[1].bounds.get(), 0);
}

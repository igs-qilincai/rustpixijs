// Ported from PixiJS v8.24.0 src/scene/container/__tests__/Container.Visual.test.ts, mask.test.ts, the cases about
// properties of Container.test.ts, one of src/scene/__tests__/roundPixels.test.ts, and
// src/scene/container/utils/__tests__/multiplyColors.test.ts (MIT, see THIRD_PARTY_NOTICES.md).

use std::f32::consts::{FRAC_PI_4, FRAC_PI_6, PI};

use rpixi_core::interface::{BlendMode, EventMode, Mask, SceneError};
use rpixi_core::math::{Matrix, Point};
use rpixi_core::scene::Sprite;

use crate::support::{World, assert_near};

/// "should initialise properties"
#[test]
fn a_new_node_has_the_defaults_of_pixi() {
    let mut world = World::new();
    let node = world.container();
    assert_eq!(world.alpha(node), 1.0);
    assert_eq!(world.tint(node), [255; 3]);
    assert!(world.renderable(node) && world.visible(node) && !world.culled(node));
    assert_eq!(world.blend(node), BlendMode::Inherit);
    assert_eq!(world.event_mode(node), EventMode::Passive);
    assert!(world.interactive_children(node));
    assert_eq!(world.z_index(node), 0.0);
    assert_eq!(world.transform(node), Matrix::IDENTITY);
    assert_eq!(world.mask(node), None);
}

#[test]
fn nodes_without_a_mode_have_that_of_the_scene() {
    let mut world = World::new();
    let [old, passive, labeled] = world.containers();
    world.set_event_mode(passive, EventMode::Passive).unwrap();
    world.set_label(labeled, "label").unwrap();
    assert_eq!(world.default_event_mode(), EventMode::Passive);
    assert!(!world.is_interactive(old));
    world.set_default_event_mode(EventMode::Dynamic);
    let new = world.container();
    for node in [old, labeled, new] {
        assert_eq!(world.event_mode(node), EventMode::Dynamic);
        assert!(world.is_interactive(node));
    }
    assert_eq!(world.event_mode(passive), EventMode::Passive);
    world.destroy(old).unwrap();
    assert!(!world.is_interactive(old));
}

/// "should set correct properties", "should apply zero scale exactly", "should accept constructor arguments",
/// "should be included in updateTransform method", "should accept origin in constructor options",
/// "should accept numeric origin in constructor options"
#[test]
fn every_part_of_a_transform_is_kept() {
    let mut world = World::new();
    let node = world.container();
    world.set_position(node, (1.0, 2.0)).unwrap();
    world.set_scale(node, (3.0, 4.0)).unwrap();
    world.set_rotation(node, 5.0).unwrap();
    world.set_skew(node, (6.0, 7.0)).unwrap();
    world.set_pivot(node, (8.0, 9.0)).unwrap();
    world.set_origin(node, (10.0, 11.0)).unwrap();
    assert_eq!(world.position(node), Point::new(1.0, 2.0));
    assert_eq!(world.scale(node), Point::new(3.0, 4.0));
    assert_eq!(world.rotation(node), 5.0);
    assert_eq!(world.skew(node), Point::new(6.0, 7.0));
    assert_eq!(world.pivot(node), Point::new(8.0, 9.0));
    assert_eq!(world.origin(node), Point::new(10.0, 11.0));
    world.set_scale(node, Point::ZERO).unwrap();
    assert_eq!(world.scale(node), Point::ZERO);
}

/// "rotation and angle are different units of the same transformation"
#[test]
fn a_rotation_can_be_given_in_degrees() {
    let mut world = World::new();
    let node = world.container();
    assert_eq!((world.rotation(node), world.angle(node)), (0.0, 0.0));
    world.set_rotation(node, 2.0).unwrap();
    assert_eq!(world.rotation(node), 2.0);
    assert_eq!(world.angle(node), 2.0_f32.to_degrees());
    world.set_angle(node, 180.0).unwrap();
    assert_eq!(world.rotation(node), PI);
    assert_eq!(world.angle(node), 180.0);
}

/// "should reset scale" for the width and for the height
#[test]
fn a_size_for_something_empty_resets_the_scale() {
    let mut world = World::new();
    let node = world.container();
    world.set_scale(node, (2.0, 2.0)).unwrap();
    world.set_width(node, 5.0).unwrap();
    assert_eq!(world.width(node), Ok(0.0));
    assert_eq!(world.scale(node), Point::new(1.0, 2.0));
    world.set_height(node, 5.0).unwrap();
    assert_eq!(world.height(node), Ok(0.0));
    assert_eq!(world.scale(node), Point::new(1.0, 1.0));
}

/// "should get/set size"
#[test]
fn a_size_can_be_set_at_once() {
    let mut world = World::new();
    let sprite = world.create(Sprite::default());
    for (width, height) in [(5.0, 5.0), (10.0, 15.0), (20.0, 25.0), (30.0, 30.0)] {
        world.set_size(sprite, (width, height)).unwrap();
        assert_eq!(world.size(sprite), Ok(Point::new(width, height)));
        assert_eq!(world.width(sprite), Ok(width));
        assert_eq!(world.height(sprite), Ok(height));
    }
}

/// "should set scale from a single value", "should set pivot from a single value",
/// "should set origin from a single value", "should set origin from number value"
#[test]
fn both_coordinates_can_be_set_to_one_value() {
    let mut world = World::new();
    let node = world.container();
    let both = Point::splat(2.0);
    world.set_scale(node, both).unwrap();
    world.set_pivot(node, both).unwrap();
    world.set_origin(node, both).unwrap();
    let points = [world.scale(node), world.pivot(node), world.origin(node)];
    assert_eq!(points, [Point::new(2.0, 2.0); 3]);
}

/// "should return default origin point (0, 0) initially", "should set origin from PointData object",
/// "should preserve existing origin values when not specified in updateTransform",
/// "should allow partial origin updates in updateTransform"
#[test]
fn an_origin_is_independent_of_the_rest() {
    let mut world = World::new();
    let node = world.container();
    assert_eq!(world.origin(node), Point::ZERO);
    world.set_origin(node, (30.0, 40.0)).unwrap();
    world.set_position(node, (100.0, 200.0)).unwrap();
    assert_eq!(world.origin(node), Point::new(30.0, 40.0));
    let origin = world.origin(node);
    world.set_origin(node, (50.0, origin.y)).unwrap();
    assert_eq!(world.origin(node), Point::new(50.0, 40.0));
    assert_eq!(world.position(node), Point::new(100.0, 200.0));
}

/// "should apply origin offset in local transform calculations", "should trigger container update when origin changes",
/// "should trigger updates when origin ObservablePoint changes"
#[test]
fn a_node_turns_around_its_origin() {
    let mut world = World::new();
    let node = world.container();
    world.set_position(node, (100.0, 100.0)).unwrap();
    world.set_rotation(node, FRAC_PI_4).unwrap();
    world.frame(node);
    assert_eq!(world.drawn_at(node), [100.0, 100.0]);
    world.set_origin(node, (25.0, 25.0)).unwrap();
    world.frame(node);
    let transform = world.drawn_transform(node).unwrap();
    assert!((transform.a - FRAC_PI_4.cos()).abs() < 1e-3);
    assert!((transform.b - FRAC_PI_4.sin()).abs() < 1e-3);
    // The origin itself stays where it was, and everything else turns around it.
    assert_near(transform.apply(Point::splat(25.0)), (125.0, 125.0));
    let distance = 25.0 * 2.0_f32.sqrt();
    assert_near((transform.tx, transform.ty), (125.0, 125.0 - distance));
}

/// "should preserve origin when using setFromMatrix"
#[test]
fn a_matrix_does_not_change_the_origin() {
    let mut world = World::new();
    let node = world.container();
    world.set_origin(node, (20.0, 30.0)).unwrap();
    let mut matrix = Matrix::IDENTITY;
    matrix
        .translate(100.0, 150.0)
        .rotate(FRAC_PI_6)
        .scale(1.5, 1.5);
    world.set_transform(node, matrix).unwrap();
    assert_eq!(world.origin(node), Point::new(20.0, 30.0));
}

/// With an origin, this differs from PixiJS, see docs/DEVIATIONS.md.
#[test]
fn a_matrix_keeps_the_pivot_the_origin_and_what_is_drawn() {
    for origin in [Point::ZERO, Point::new(20.0, 30.0)] {
        let mut world = World::new();
        let node = world.container();
        world.set_pivot(node, (5.0, 7.0)).unwrap();
        world.set_origin(node, origin).unwrap();
        let mut matrix = Matrix::IDENTITY;
        matrix.scale(2.0, 3.0).rotate(0.5).translate(10.0, 20.0);
        world.set_transform(node, matrix).unwrap();
        assert_eq!(world.transform(node), matrix);
        assert_eq!(world.pivot(node), Point::new(5.0, 7.0));
        assert_eq!(world.origin(node), origin);
        assert_near(world.scale(node), (2.0, 3.0));
        // What it is already is no change, not even by rounding.
        let (position, scale) = (world.position(node), world.scale(node));
        let rotation = world.rotation(node);
        world.set_position(node, position).unwrap();
        world.set_scale(node, scale).unwrap();
        world.set_rotation(node, rotation).unwrap();
        assert_eq!(world.transform(node), matrix);
        // Changing a part afterwards changes nothing else.
        world.set_position(node, (0.0, 0.0)).unwrap();
        for corner in [(0.0, 0.0), (10.0, 0.0), (0.0, 10.0)] {
            let moved = world.transform(node).apply(corner.into());
            let expected = matrix.apply(corner.into());
            assert_near((moved.x + position.x, moved.y + position.y), expected);
        }
        assert_near(world.scale(node), (2.0, 3.0));
    }
}

/// "Round pixels correctly on a sprite"
#[test]
fn round_pixels_is_a_flag_of_the_node() {
    let mut world = World::new();
    let texture = world.texture(1, 1);
    let sprite = world.create(Sprite::new(texture));
    assert!(!world.round_pixels(sprite));
    world.frame(sprite);
    assert!(!world.state(sprite).round_pixels);
    world.set_round_pixels(sprite, true).unwrap();
    assert!(world.round_pixels(sprite));
    world.frame(sprite);
    assert!(world.state(sprite).round_pixels);
}

/// "should correctly set a mask to null and back", "should clear the mask when setMask is given a null mask",
/// "should keep the mask when setMask is given options without one"
#[test]
fn a_mask_can_be_taken_away_and_changed() {
    let mut world = World::new();
    let (container, square) = (world.container(), world.square());
    let mask = Mask::new(square);
    for value in [Some(mask), None, Some(mask)] {
        world.set_mask(container, value).unwrap();
        assert_eq!(world.mask(container), value);
    }
    let inverse = Mask {
        inverse: true,
        ..world.mask(container).unwrap()
    };
    world.set_mask(container, Some(inverse)).unwrap();
    assert_eq!(world.mask(container), Some(inverse));
}

#[test]
fn a_mask_cannot_contain_what_it_masks() {
    let mut world = World::new();
    let [root, middle, node] = world.containers();
    world.add(root, [middle]);
    world.add(middle, [node]);
    for mask in [root, middle, node] {
        let result = world.set_mask(node, Some(Mask::new(mask)));
        assert_eq!(result, Err(SceneError::Cycle(mask)));
        assert_eq!(world.mask(node), None);
    }
    // The other way around it is fine, for example to cut something with a part of itself.
    world.set_mask(root, Some(Mask::new(node))).unwrap();
    // Two masks in each other are not.
    let [a, b] = world.containers();
    world.set_mask(a, Some(Mask::new(b))).unwrap();
    let result = world.set_mask(b, Some(Mask::new(a)));
    assert_eq!(result, Err(SceneError::Cycle(a)));
    assert_eq!(world.add_child(b, a), Err(SceneError::Cycle(a)));
}

/// "should take other color if one of BGR colors is WHITE",
/// "should multiply per-component if one of BGR colors is not WHITE"
#[test]
fn tints_are_multiplied_and_cut_off() {
    let mut world = World::new();
    let [parent, child] = world.containers();
    world.add(parent, [child]);
    let white = [0xFF; 3];
    let color = [0x12, 0x34, 0x56];
    for (outer, inner, expected) in [
        (white, color, color),
        (color, white, color),
        ([0xFE, 0xED, 0xDC], color, [0x11, 0x30, 0x4A]),
    ] {
        world.set_tint(parent, outer).unwrap();
        world.set_tint(child, inner).unwrap();
        assert_eq!(world.global_tint(child), Ok(expected));
    }
}

#[test]
fn getters_of_unknown_nodes_have_defaults() {
    let mut world = World::new();
    let node = world.container();
    world.destroy(node).unwrap();
    assert_eq!(world.position(node), Point::ZERO);
    assert_eq!(world.scale(node), Point::splat(1.0));
    assert_eq!(world.transform(node), Matrix::IDENTITY);
    assert!(!world.visible(node) && !world.is_renderable(node) && !world.is_shown(node));
    assert_eq!(world.parent(node), None);
    assert_eq!(world.drawn_transform(node), None);
    assert_eq!(world.size(node), Err(SceneError::UnknownNode(node)));
    assert_eq!(world.global_alpha(node), Err(SceneError::UnknownNode(node)));
}

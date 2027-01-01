// Ported from PixiJS v8.24.0 src/scene/sprite/__tests__/Sprite.test.ts and src/utils/__tests__/updateQuadBounds.test.ts
// (MIT, see THIRD_PARTY_NOTICES.md).

use rpixi_core::bounds::Bounds;
use rpixi_core::color::Color;
use rpixi_core::interface::{
    EmitContext, NodeId, NodeKind, PrepareContext, SceneError, Structure, Texture,
    TextureDescriptor, TextureFrame, UpdateContext, ValidateContext, View,
};
use rpixi_core::math::{GroupD8, Matrix, Point};
use rpixi_core::scene::Sprite;
use rpixi_core::shapes::Rectangle;

use crate::support::{World, assert_bounds};

fn start(width: u32, height: u32) -> (World, NodeId) {
    let mut world = World::new();
    let texture = world.texture(width, height);
    let sprite = world.create(Sprite::new(texture));
    (world, sprite)
}

fn sprite(world: &mut World, node: NodeId) -> &mut Sprite {
    world.view_mut::<Sprite>(node).unwrap()
}

/// "should support no arguments", "should support options with no texture"
#[test]
fn a_sprite_can_be_without_a_texture() {
    let mut world = World::new();
    let node = world.create(Sprite::default());
    assert!(sprite(&mut world, node).texture().is_none());
    world.frame(node);
}

/// As with `Texture.EMPTY` in PixiJS, and with a `Texture` whose source was destroyed
#[test]
fn a_sprite_without_a_picture_has_a_size() {
    let mut world = World::new();
    let node = world.create(Sprite::default());
    sprite(&mut world, node).set_anchor(Point::splat(0.5));
    let [local, global] = [world.local_bounds(node), world.global_bounds(node)];
    for bounds in [local.unwrap(), global.unwrap()] {
        assert_bounds(&bounds, [-0.5, -0.5, 0.5, 0.5]);
    }
    assert_eq!(world.size(node), Ok(Point::splat(1.0)));
    assert_eq!(world.view_contains(node, Point::ZERO), Ok(true));

    let frame = TextureFrame {
        frame: Some(Rectangle::new(0.0, 0.0, 8.0, 6.0)),
        ..TextureFrame::default()
    };
    let node = trimmed(&mut world, frame, 10);
    world.frame(node);
    let source = sprite(&mut world, node).texture().unwrap().source();
    assert!(world.textures.destroy(source));
    world.frame(node);
    assert_bounds(&world.local_bounds(node).unwrap(), [0.0, 0.0, 8.0, 6.0]);
    assert_eq!(world.record().elements().count(), 0);
}

/// "should not throw when destroyed", "should not throw when destroying it context"
#[test]
fn a_sprite_can_be_deleted_before_its_texture_and_after_it() {
    for texture_first in [false, true] {
        let (mut world, node) = start(4, 4);
        let texture = sprite(&mut world, node).texture().unwrap().source();
        world.frame(node);
        if texture_first {
            assert!(world.textures.destroy(texture));
            world.frame(node);
        }
        world.destroy(node).unwrap();
        assert!(!world.contains(node));
        assert_eq!(world.textures.contains(texture), !texture_first);
        assert_eq!(world.destroy(node), Err(SceneError::UnknownNode(node)));
    }
}

/// "should not be negative for negative scale.x", "should not be negative for negative scale.y"
#[test]
fn sizes_are_never_negative() {
    let mut world = World::new();
    let node = world.create(Sprite::default());
    world.set_width(node, 100.0).unwrap();
    world.set_height(node, 100.0).unwrap();
    assert_eq!(world.size(node), Ok(Point::splat(100.0)));
    world.set_scale(node, (-1.0, -1.0)).unwrap();
    assert_eq!(world.size(node), Ok(Point::splat(1.0)));
}

/// "should not change sign of scale.x", "should not change sign of scale.y"
#[test]
fn a_size_keeps_the_sign_of_the_scale() {
    let (mut world, node) = start(100, 100);
    world.set_width(node, 50.0).unwrap();
    assert_eq!(world.scale(node), Point::new(0.5, 1.0));
    world.set_scale(node, (-1.0, -1.0)).unwrap();
    world.set_width(node, 75.0).unwrap();
    assert_eq!(world.scale(node), Point::new(-0.75, -1.0));
    world.set_height(node, 75.0).unwrap();
    assert_eq!(world.scale(node), Point::new(-0.75, -0.75));
}

/// "should set width on the constructor" for the width and for the height
#[test]
fn a_size_can_be_set_before_the_first_frame() {
    let (mut world, node) = start(1, 1);
    world.set_width(node, 50.0).unwrap();
    assert_eq!(world.width(node), Ok(50.0));
    world.set_height(node, 60.0).unwrap();
    assert_eq!(world.height(node), Ok(60.0));
}

/// PixiJS keeps `width` and `height` for other textures, but not `setSize` and `scale`.
#[test]
fn a_size_stays_with_another_texture() {
    let (mut world, node) = start(10, 10);
    world.set_width(node, 50.0).unwrap();
    let texture = world.texture(20, 5);
    sprite(&mut world, node).set_texture(texture);
    assert_eq!(world.size(node), Ok(Point::new(50.0, 5.0)));
    assert_eq!(world.scale(node), Point::new(2.5, 1.0));
}

/// In PixiJS, the scale fits as soon as the texture is there. Nothing that comes later sees or changes an older one.
#[test]
fn the_scale_fits_at_once() {
    type Change = fn(&mut World, NodeId);
    let changes: [(Change, f32, f32); 6] = [
        (|_, _| {}, 5.0, 100.0),
        (
            |world, node| world.set_scale(node, (1.0, 1.0)).unwrap(),
            1.0,
            20.0,
        ),
        (
            |world, node| {
                world
                    .set_transform(node, Matrix::new(-3.0, 0.0, 0.0, 1.0, 0.0, 0.0))
                    .unwrap()
            },
            -3.0,
            60.0,
        ),
        (
            |world, node| world.set_width(node, 40.0).unwrap(),
            2.0,
            40.0,
        ),
        (
            |world, node| world.set_size(node, (50.0, 1.0)).unwrap(),
            2.5,
            50.0,
        ),
        (
            // Another texture before anyone looks.
            |world, node| {
                let texture = world.texture(50, 50);
                sprite(world, node).set_texture(texture);
            },
            2.0,
            100.0,
        ),
    ];
    for (change, scale, width) in changes {
        let (mut world, node) = start(10, 10);
        let root = world.container();
        world.add(root, [node]);
        world.set_width(node, 100.0).unwrap();
        world.frame(root);
        let texture = world.texture(20, 20);
        sprite(&mut world, node).set_texture(texture);
        change(&mut world, node);
        // The matrix may have a negative scale as a rotation.
        assert_eq!(world.transform(node).a, scale);
        world.frame(root);
        assert_eq!(world.state(node).transform.a, scale);
        assert_eq!(world.width(node), Ok(width));
        world.frame(root);
        assert_eq!(world.state(node).transform.a, scale);
    }

    let (mut world, node) = start(10, 10);
    let [root, parent] = world.containers();
    let other = world.container();
    world.add(root, [parent]);
    world.add(parent, [node]);
    world.set_width(node, 100.0).unwrap();
    let texture = world.texture(20, 20);
    sprite(&mut world, node).set_texture(texture);
    assert_eq!(world.scale(node), Point::new(5.0, 1.0));
    assert_eq!(world.global_transform(node).unwrap().a, 5.0);
    let small = world.texture(4, 4);
    sprite(&mut world, node).set_texture(small.clone());
    world.replace_child(node, other).unwrap();
    assert_eq!(world.scale(other), Point::new(25.0, 1.0));
    // The size counts from now on, but the scale stays when nothing else changes.
    world.set_scale(node, (1.0, 1.0)).unwrap();
    sprite(&mut world, node).set_texture(small);
    assert_eq!(world.scale(node), Point::new(1.0, 1.0));
}

/// As `texture = Texture.EMPTY` in PixiJS
#[test]
fn a_texture_can_be_taken_away() {
    let (mut world, node) = start(10, 10);
    let root = world.container();
    world.add(root, [node]);
    world.set_width(node, 50.0).unwrap();
    world.frame(root);
    assert!(
        world
            .record()
            .elements()
            .any(|element| element.texture.is_some())
    );
    sprite(&mut world, node).clear_texture();
    // The empty texture is 1 by 1.
    assert_eq!(world.scale(node), Point::new(50.0, 1.0));
    assert_eq!(world.size(node), Ok(Point::new(50.0, 1.0)));
    assert!(!world.rebuilds(root));
    let picture = world.record();
    let mut elements = picture.elements();
    // Without a new structure, the element is still there, but has no area.
    assert!(elements.all(|element| {
        let [first, others @ ..] = &element.positions[..] else {
            return true;
        };
        element.texture.is_none() && others.iter().all(|other| other == first)
    }));
    assert!(sprite(&mut world, node).texture().is_none());
    let texture = world.texture(5, 5);
    sprite(&mut world, node).set_texture(texture);
    assert!(!world.rebuilds(root));
    assert_eq!(world.size(node), Ok(Point::new(50.0, 5.0)));
    assert_eq!(world.record().elements().count(), 1);
}

/// "must have correct value according to texture size, width, height and anchor" for `getBounds`
#[test]
fn global_bounds_include_size_and_anchor() {
    let (mut world, node) = start(20, 30);
    let parent = world.container();
    world.set_width(node, 200.0).unwrap();
    world.set_height(node, 300.0).unwrap();
    world.add(parent, [node]);
    let scale = world.scale(node);
    world
        .set_scale(node, (scale.x * 2.0, scale.y * 2.0))
        .unwrap();
    sprite(&mut world, node).set_anchor(Point::splat(0.5));
    world.move_to(node, 50.0, 40.0);
    let bounds = world.global_bounds(node).unwrap();
    assert_bounds(&bounds, [-150.0, -260.0, 250.0, 340.0]);
}

/// "must have correct value according to texture size, width, height and anchor" for `getLocalBounds`
#[test]
fn local_bounds_include_the_anchor() {
    let (mut world, node) = start(20, 30);
    sprite(&mut world, node).set_anchor(Point::splat(0.5));
    let bounds = world.local_bounds(node).unwrap();
    assert_bounds(&bounds, [-10.0, -15.0, 10.0, 15.0]);
}

/// "should not corrupt bounds"
#[test]
fn asking_for_bounds_has_no_effect() {
    let (mut world, node) = start(20, 30);
    world.set_scale(node, (2.0, 1.0)).unwrap();
    world.move_to(node, 0.0, -5.0);
    for _ in 0..2 {
        let bounds = world.global_bounds(node).unwrap();
        assert_bounds(&bounds, [0.0, -5.0, 40.0, 25.0]);
        let bounds = world.local_bounds(node).unwrap();
        assert_bounds(&bounds, [0.0, 0.0, 20.0, 30.0]);
    }
}

fn trimmed(world: &mut World, frame: TextureFrame, size: u32) -> NodeId {
    let source = world.texture(size, size).source();
    world.create(Sprite::new(Texture::new(source, frame)))
}

/// "should return correct bounds for trimmed texture"
#[test]
fn bounds_include_what_was_trimmed() {
    let mut world = World::new();
    let frame = TextureFrame {
        frame: Some(Rectangle::new(196.0, 66.0, 58.0, 56.0)),
        trim: Some(Rectangle::new(4.0, 4.0, 58.0, 56.0)),
        orig: Some(Rectangle::new(0.0, 0.0, 64.0, 64.0)),
        rotate: GroupD8::S,
    };
    let node = trimmed(&mut world, frame, 300);
    let bounds = world.local_bounds(node).unwrap();
    assert_bounds(&bounds, [0.0, 0.0, 64.0, 64.0]);
    let bounds = sprite(&mut world, node).visual_bounds();
    assert_bounds(&bounds, [4.0, 4.0, 62.0, 60.0]);
}

/// "should calculate bounds for untrimmed texture with default anchor (0,0)",
/// "should calculate bounds for untrimmed texture with center anchor (0.5,0.5)",
/// "should calculate bounds for trimmed texture",
/// "should calculate bounds for trimmed texture with custom anchor (0.5,0.5)"
#[test]
fn visual_bounds_follow_anchor_and_trim() {
    let trim = Some(Rectangle::new(10.0, 15.0, 80.0, 70.0));
    for (anchor, trim, expected) in [
        (0.0, None, [0.0, 0.0, 100.0, 100.0]),
        (0.5, None, [-50.0, -50.0, 50.0, 50.0]),
        (0.0, trim, [10.0, 15.0, 90.0, 85.0]),
        (0.5, trim, [-40.0, -35.0, 40.0, 35.0]),
    ] {
        let mut world = World::new();
        let frame = TextureFrame {
            orig: Some(Rectangle::new(0.0, 0.0, 100.0, 100.0)),
            trim,
            ..TextureFrame::default()
        };
        let node = trimmed(&mut world, frame, 100);
        sprite(&mut world, node).set_anchor(Point::splat(anchor));
        world.local_bounds(node).unwrap();
        let bounds = sprite(&mut world, node).visual_bounds();
        assert_bounds(&bounds, expected);
    }
}

/// "should return true when point inside", "should return true when point on left edge",
/// "should return true when point on top edge", "should return false when point outside"
#[test]
fn a_sprite_contains_its_edges() {
    let (mut world, node) = start(20, 30);
    for (x, y, expected) in [
        (10.0, 10.0, true),
        (0.0, 15.0, true),
        (10.0, 0.0, true),
        (100.0, 100.0, false),
    ] {
        assert_eq!(world.view_contains(node, Point::new(x, y)), Ok(expected));
    }
}

/// "should return true when point inside a trimmed sprite"
#[test]
fn a_sprite_contains_what_was_trimmed() {
    let mut world = World::new();
    let [x, y, width, height] =
        [0.016_528_925, 0.014_598_54, 0.364_963_5, 0.413_223_14].map(|part| part * 100.0);
    let part = Rectangle::new(x, y, width, height);
    let size = 1.094_890_5 * 100.0;
    let frame = TextureFrame {
        frame: Some(part),
        trim: Some(part),
        orig: Some(Rectangle::new(0.0, 0.0, size, size)),
        rotate: GroupD8::E,
    };
    let node = trimmed(&mut world, frame, 100);
    for value in [108.0, 1.0] {
        assert_eq!(world.view_contains(node, Point::splat(value)), Ok(true));
    }
}

/// Changes the texture of a sprite in the first step of a frame, as views do that draw into a texture.
struct Editor {
    texture: Texture,
    size: u32,
}

impl View for Editor {
    fn prepare(&mut self, ctx: &mut PrepareContext<'_>) {
        let size = self.size;
        let mut frame = self.texture.frame();
        if let Some(part) = &mut frame.frame {
            part.width = size as f32;
            self.texture.set_frame(frame);
        } else {
            let source = self.texture.source();
            ctx.textures().resize_target(source, size, 1).unwrap();
        }
    }

    fn bounds(&self) -> Bounds {
        Bounds::default()
    }

    fn validate(&mut self, _ctx: &mut ValidateContext<'_>) -> Structure {
        Structure::Unchanged
    }

    fn emit(&self, _ctx: &mut EmitContext<'_>) {}

    fn update(&self, _ctx: &mut UpdateContext<'_>) {}
}

/// Otherwise the texture would be drawn with the size of the last frame.
#[test]
fn a_sprite_sees_what_a_view_before_it_did_to_its_texture() {
    let part = TextureFrame {
        frame: Some(Rectangle::new(0.0, 0.0, 1.0, 1.0)),
        ..TextureFrame::default()
    };
    for frame in [TextureFrame::default(), part] {
        let mut world = World::new();
        let descriptor = TextureDescriptor::new(8, 1);
        let source = world.textures.create_target(descriptor).unwrap();
        let texture = Texture::new(source, frame);
        let root = world.container();
        let editor = world.create(NodeKind::Custom(Box::new(Editor {
            texture: texture.clone(),
            size: 2,
        })));
        let sprites = [0; 2].map(|_| world.create(Sprite::new(texture.clone())));
        world.add(root, [editor, sprites[0], sprites[1]]);
        world.frame(root);
        for size in 3..6 {
            world.view_mut::<Editor>(editor).unwrap().size = size;
            // The second one does not run before the next frame.
            sprite(&mut world, sprites[0]);
            assert!(world.frame(root).needs_frame);
            let widths = |world: &mut World| {
                let recording = world.record();
                let widths = recording.elements().map(|element| {
                    let [left, right] = [0, 1].map(|index| element.positions[index][0]);
                    right - left
                });
                widths.collect::<Vec<_>>()
            };
            assert_eq!(widths(&mut world)[0], size as f32);
            world.frame(root);
            assert_eq!(widths(&mut world), [size as f32; 2]);
        }
    }
}

/// Until the next frame.
#[test]
fn a_new_size_does_not_change_what_was_drawn() {
    let mut world = World::new();
    let [root, other] = world.containers();
    let textures = [10, 20].map(|size| world.texture(size, size));
    let node = world.create(Sprite::new(textures[0].clone()));
    world.add(root, [node, other]);
    world.set_width(node, 40.0).unwrap();
    world.frame(root);
    sprite(&mut world, node).set_texture(textures[1].clone());
    // This looks for sprites that need another scale.
    world.set_transform(other, Matrix::IDENTITY).unwrap();
    assert_eq!(world.scale(node), Point::new(2.0, 1.0));
    assert_eq!(world.drawn_transform(node).unwrap().a, 4.0);
    world.frame(root);
    assert_eq!(world.drawn_transform(node).unwrap().a, 2.0);
}

/// Even if the sprite changed first.
#[test]
fn a_sprite_sees_what_the_view_around_it_did_to_its_texture() {
    let mut world = World::new();
    let source = world.texture(8, 1).source();
    let frame = TextureFrame {
        frame: Some(Rectangle::new(0.0, 0.0, 1.0, 1.0)),
        ..TextureFrame::default()
    };
    let texture = Texture::new(source, frame);
    let root = world.container();
    let editor = world.create(NodeKind::Custom(Box::new(Editor {
        texture: texture.clone(),
        size: 2,
    })));
    let node = world.create(Sprite::new(texture));
    world.add(root, [editor]);
    world.add(editor, [node]);
    world.frame(root);
    for size in 3..6 {
        sprite(&mut world, node);
        world.view_mut::<Editor>(editor).unwrap().size = size;
        world.frame(root);
        let recording = world.record();
        let element = recording.elements().next().unwrap();
        assert_eq!(element.positions[1][0], size as f32);
    }
}

/// Instructions are either changed or written from scratch.
#[test]
fn sprites_in_new_instructions_are_not_updated() {
    let mut world = World::new();
    let [root, other] = world.containers();
    let textures = [1, 2].map(|size| world.texture(size, size));
    let node = world.create(Sprite::default());
    world.add(root, [node]);
    world.frame(root);
    sprite(&mut world, node).set_texture(textures[0].clone());
    let report = world.frame(root);
    assert!(report.rebuilt_groups.is_empty());
    assert_eq!(report.updated_views, [node]);
    sprite(&mut world, node).set_texture(textures[1].clone());
    world.add(root, [other]);
    let report = world.frame(root);
    assert_eq!(report.rebuilt_groups.len(), 1);
    assert!(report.updated_views.is_empty());
    let recording = world.record();
    let element = recording.elements().next().unwrap();
    assert_eq!(element.positions[2], [2.0, 2.0]);
}

/// "should support ColorSource inputs"
#[test]
fn a_tint_can_come_from_a_color() {
    let (mut world, node) = start(1, 1);
    let red = Color::new("red").unwrap();
    world.set_tint(node, red.to_uint8_rgb_array()).unwrap();
    assert_eq!(world.tint(node), [0xFF, 0, 0]);
}

/// "should use defaultAnchor from Texture if available on the constructor"
#[test]
fn a_texture_can_have_a_default_anchor() {
    let mut world = World::new();
    let source = world.texture(100, 100).source();
    let anchor = Some(Point::splat(0.5));
    let texture = Texture::with_defaults(source, TextureFrame::default(), anchor, None);
    assert_eq!(Sprite::new(texture).anchor(), Point::splat(0.5));
}

/// Checked with the real PixiJS.
#[test]
fn a_destroyed_texture_keeps_its_size() {
    let trimmed = TextureFrame {
        frame: Some(Rectangle::new(2.0, 2.0, 8.0, 4.0)),
        orig: Some(Rectangle::new(0.0, 0.0, 12.0, 6.0)),
        trim: Some(Rectangle::new(1.0, 1.0, 8.0, 4.0)),
        ..TextureFrame::default()
    };
    for (frame, size) in [
        (TextureFrame::default(), [20.0, 10.0]),
        (trimmed, [12.0, 6.0]),
    ] {
        for with_frames in [false, true] {
            let mut world = World::new();
            let root = world.container();
            let source = world.texture(20, 10).source();
            let texture = Texture::new(source, frame);
            let node = world.create(Sprite::new(texture.clone()));
            world.add(root, [node]);
            world.set_scale(node, (2.0, 3.0)).unwrap();
            let check = |world: &mut World, node, [x, y]: [f32; 2]| {
                if with_frames {
                    world.frame(root);
                }
                let shown = [world.width(node), world.height(node)].map(Result::unwrap);
                assert_eq!(shown, [size[0] * x, size[1] * y]);
                assert_eq!(world.scale(node), Point::new(x, y));
                assert_bounds(
                    &world.local_bounds(node).unwrap(),
                    [0.0, 0.0, size[0], size[1]],
                );
            };
            check(&mut world, node, [2.0, 3.0]);
            world.textures.destroy(source);
            // It takes the same place in the library.
            world.texture(7, 8);
            check(&mut world, node, [2.0, 3.0]);
            world.set_width(node, size[0] * 4.0).unwrap();
            check(&mut world, node, [4.0, 3.0]);

            let late = world.create(Sprite::new(texture));
            world.add(root, [late]);
            check(&mut world, late, [1.0, 1.0]);
        }
    }
}

/// The scene remembers textures for a while, because animations come back to them.
#[test]
fn a_texture_can_change_while_nobody_shows_it() {
    let frame = |width| TextureFrame {
        frame: Some(Rectangle::new(0.0, 0.0, width, 4.0)),
        ..TextureFrame::default()
    };
    for (within_frame, is_last) in [(false, false), (true, false), (true, true)] {
        let mut world = World::new();
        let source = world.texture(8, 8).source();
        let [first, second] = [1.0, 2.0].map(|width| Texture::new(source, frame(width)));
        let root = world.container();
        let node = world.create(Sprite::default());
        let editor = world.create(NodeKind::Custom(Box::new(Editor {
            texture: first.clone(),
            size: 1,
        })));
        world.add(root, [editor, node]);
        for (texture, width) in [(&first, 1.0), (&second, 2.0)] {
            sprite(&mut world, node).set_texture(texture.clone());
            world.frame(root);
            assert_bounds(&sprite(&mut world, node).bounds(), [0.0, 0.0, width, 4.0]);
            if is_last {
                sprite(&mut world, node).clear_texture();
                break;
            }
        }
        if within_frame {
            world.view_mut::<Editor>(editor).unwrap().size = 3;
        } else {
            first.set_frame(frame(3.0));
        }
        world.frame(root);
        sprite(&mut world, node).set_texture(first);
        world.frame(root);
        assert_bounds(&sprite(&mut world, node).bounds(), [0.0, 0.0, 3.0, 4.0]);
    }
}

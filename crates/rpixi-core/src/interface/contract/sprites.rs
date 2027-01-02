use super::Stage;
use crate::interface::{NodeId, Texture, TextureDescriptor, TextureFrame, TextureId};
use crate::math::Point;
use crate::scene::Sprite;
use crate::shapes::Rectangle;

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn texture(stage: &mut Stage, size: u32) -> TextureId {
    let descriptor = TextureDescriptor::new(size, size);
    let pixels = vec![0; (size * size * 4) as usize];
    stage.scene.textures.create(descriptor, pixels).unwrap()
}

fn add_sprite(stage: &mut Stage, sprite: Sprite) -> NodeId {
    let node = stage.scene.create(sprite);
    stage.scene.add_child(stage.root, node).unwrap();
    node
}

#[test]
fn a_fitted_sprite_updates_its_quad_and_inherited_transform_together() {
    let mut stage = Stage::new();
    let parent = stage.container();
    stage.move_to(parent, 10.0, 20.0);
    let first = texture(&mut stage, 4);
    let second = texture(&mut stage, 8);
    let mut view = Sprite::new(first);
    view.set_anchor(Point::new(0.5, 0.25));
    let node = stage.scene.create(view);
    stage.scene.add_child(parent, node).unwrap();
    stage.move_to(node, 5.0, 1.0);
    stage.scene.set_scale(node, [-1.0, 1.0]).unwrap();
    stage.scene.set_width(node, 12.0).unwrap();
    stage.scene.set_height(node, 10.0).unwrap();
    stage.frame();
    let frame = TextureFrame {
        frame: Some(Rectangle::new(2.0, 1.0, 3.0, 2.0)),
        orig: Some(Rectangle::new(0.0, 0.0, 8.0, 4.0)),
        trim: Some(Rectangle::new(1.0, 1.0, 3.0, 2.0)),
        ..Default::default()
    };
    let cropped = Texture::new(second, frame);
    let replace = |stage: &mut Stage, next: Texture| {
        stage
            .scene
            .view_mut::<Sprite>(node)
            .unwrap()
            .set_texture(next);
        let report = stage.update();
        assert!(report.errors.is_empty() && report.rebuilt_groups.is_empty());
        assert_eq!(report.updated_views, [node]);
        stage.draw();
    };
    replace(&mut stage, cropped.clone());
    let drawn = stage.element(node, 0);
    assert_eq!(drawn.texture, Some(second));
    assert_eq!(drawn.positions[0], [19.5, 21.0]);
    assert_eq!(drawn.positions[2], [15.0, 26.0]);
    assert_eq!(drawn.uvs[0], [0.25, 0.125]);
    assert_eq!(drawn.uvs[2], [0.625, 0.375]);
    assert_eq!(stage.scene.scale(node), Point::new(-1.5, 2.5));

    stage.move_to(parent, 20.0, 30.0);
    stage.scene.set_alpha(parent, 0.5).unwrap();
    replace(&mut stage, first.into());
    let drawn = stage.element(node, 0);
    assert_eq!(drawn.positions[0], [31.0, 28.5]);
    assert_eq!(drawn.positions[2], [19.0, 38.5]);
    assert_eq!(drawn.colors[0][3], 0.5);

    // Another pending change on the sprite itself must still be applied.
    stage.scene.set_alpha(node, 0.5).unwrap();
    replace(&mut stage, cropped);
    let drawn = stage.element(node, 0);
    assert_eq!(drawn.positions[0], [29.5, 31.0]);
    assert_eq!(drawn.colors[0][3], 0.25);
}

#[test]
fn sprites_follow_the_size_and_frame_of_their_texture() {
    let mut stage = Stage::new();
    let id = texture(&mut stage, 2);
    let texture = Texture::from(id);
    let sprite = add_sprite(&mut stage, Sprite::new(texture.clone()));
    let other = add_sprite(&mut stage, Sprite::new(id));
    stage.frame();
    assert_eq!(stage.element(sprite, 0).positions[2], [2.0, 2.0]);

    // Other textures do not matter, however often they change.
    let descriptor = TextureDescriptor::new(1, 1);
    let unrelated = stage.scene.textures.create_target(descriptor).unwrap();
    for size in 2..200 {
        let textures = &mut stage.scene.textures;
        textures.resize_target(unrelated, size, 1).unwrap();
        if size % 10 == 0 {
            assert!(stage.update().updated_views.is_empty());
        }
    }
    stage.scene.textures.destroy(unrelated);
    assert!(stage.update().updated_views.is_empty());

    stage.scene.textures.replace(id, 4, 1, vec![0; 16]).unwrap();
    assert!(!stage.frame());
    assert_eq!(stage.element(sprite, 0).positions[2], [4.0, 1.0]);
    assert_eq!(stage.element(other, 0).positions[2], [4.0, 1.0]);

    // Only those that use the same `Texture` share its frame.
    texture.set_frame(TextureFrame {
        frame: Some(Rectangle::new(2.0, 0.0, 1.0, 1.0)),
        ..Default::default()
    });
    let report = stage.update();
    assert_eq!(report.updated_views, [sprite]);
    stage.draw();
    assert_eq!(stage.element(sprite, 0).positions[2], [1.0, 1.0]);
    assert_eq!(stage.element(sprite, 0).uvs[0], [0.5, 0.0]);

    // The texture outlives its sprites and does not report to them any more.
    stage.scene.destroy(sprite).unwrap();
    texture.set_frame(Default::default());
    assert!(stage.frame());
    assert!(!stage.frame());
}

#[test]
fn sprites_follow_the_resolution_and_the_end_of_their_texture() {
    let mut stage = Stage::new();
    let id = texture(&mut stage, 4);
    let sprite = add_sprite(&mut stage, Sprite::new(id));
    let width = |stage: &mut Stage| stage.scene.local_bounds(sprite).unwrap().width();
    stage.frame();
    assert_eq!(width(&mut stage), 4.0);

    stage.scene.textures.set_resolution(id, 2.0).unwrap();
    assert!(!stage.frame());
    assert_eq!(stage.element(sprite, 0).positions[2], [2.0, 2.0]);
    assert_eq!(width(&mut stage), 2.0);
    // Queries do not wait for the next frame.
    stage.scene.textures.set_resolution(id, 1.0).unwrap();
    assert_eq!(width(&mut stage), 4.0);

    stage.frame();
    stage.scene.textures.destroy(id);
    assert_eq!(stage.update().updated_views, [sprite]);
    assert_eq!(width(&mut stage), 4.0);
    assert!(stage.update().updated_views.is_empty());
}

#[test]
fn sprites_keep_up_with_any_number_of_new_textures() {
    let mut stage = Stage::new();
    let ids: Vec<_> = (0..200).map(|_| texture(&mut stage, 2)).collect();
    let sprites = [ids[0], ids[199]].map(|id| add_sprite(&mut stage, Sprite::new(id)));
    stage.frame();
    for id in ids {
        stage.scene.textures.set_resolution(id, 2.0).unwrap();
    }
    stage.frame();
    for sprite in sprites {
        assert_eq!(stage.element(sprite, 0).positions[2], [1.0, 1.0]);
    }
}

#[test]
fn trimmed_sprites_lie_where_the_whole_image_would() {
    let mut stage = Stage::new();
    let id = texture(&mut stage, 4);
    let frame = TextureFrame {
        orig: Some(Rectangle::new(0.0, 0.0, 8.0, 8.0)),
        trim: Some(Rectangle::new(1.0, 2.0, 4.0, 3.0)),
        ..TextureFrame::default()
    };
    let mut sprite = Sprite::new(Texture::new(id, frame));
    sprite.set_anchor(Point::new(0.5, 1.0));
    let sprite = add_sprite(&mut stage, sprite);
    stage.frame();
    let element = stage.element(sprite, 0);
    assert_eq!(element.positions[0], [-3.0, -6.0]);
    assert_eq!(element.positions[2], [1.0, -3.0]);
    let bounds = stage.scene.local_bounds(sprite).unwrap();
    assert_eq!(bounds.rectangle(), Rectangle::new(-4.0, -8.0, 8.0, 8.0));

    // The texture can have an anchor for all its sprites.
    let texture = Texture::with_defaults(
        id,
        TextureFrame::default(),
        Some(Point::new(1.0, 0.0)),
        None,
    );
    let sprite = add_sprite(&mut stage, Sprite::new(texture));
    stage.frame();
    assert_eq!(stage.element(sprite, 0).positions[0], [-4.0, 0.0]);
}

#[test]
fn sprites_only_listen_to_the_texture_they_show() {
    let mut stage = Stage::new();
    let id = texture(&mut stage, 4);
    let [first, second] = [(); 2].map(|()| Texture::from(id));
    let sprite = add_sprite(&mut stage, Sprite::new(first.clone()));
    stage.frame();
    let view = stage.scene.view_mut::<Sprite>(sprite).unwrap();
    view.set_texture(second.clone());
    stage.frame();
    let updated = |stage: &mut Stage, texture: &Texture| {
        texture.set_frame(TextureFrame::default());
        stage.update().updated_views
    };
    assert_eq!(updated(&mut stage, &first), []);
    assert_eq!(updated(&mut stage, &second), [sprite]);
    // Also after it was prepared again with the same one.
    assert_eq!(updated(&mut stage, &second), [sprite]);

    stage.scene.detach(sprite).unwrap();
    second.set_frame(TextureFrame::default());
    assert!(!stage.update().needs_frame);
}

#[test]
fn a_sprite_can_get_its_texture_later() {
    let mut stage = Stage::new();
    let sprite = add_sprite(&mut stage, Sprite::default());
    stage.frame();
    // It has the size of the empty texture of PixiJS, but shows nothing.
    let bounds = stage.scene.local_bounds(sprite).unwrap();
    assert_eq!(bounds.rectangle(), Rectangle::new(0.0, 0.0, 1.0, 1.0));
    assert_eq!(stage.element(sprite, 0).positions[2], [0.0, 0.0]);

    let id = texture(&mut stage, 4);
    let view = stage.scene.view_mut::<Sprite>(sprite).unwrap();
    view.set_texture(id);
    assert!(!stage.frame());
    assert_eq!(stage.element(sprite, 0).texture, Some(id));
    assert_eq!(stage.element(sprite, 0).positions[2], [4.0, 4.0]);
}

/// As in PixiJS, any view can have children, whether it expects them or not.
#[test]
fn children_of_sprites_are_drawn_after_them() {
    let mut stage = Stage::new();
    let id = texture(&mut stage, 2);
    let parent = add_sprite(&mut stage, Sprite::new(id));
    let next = add_sprite(&mut stage, Sprite::new(id));
    stage.frame();
    assert!(!stage.scene.kind(parent).unwrap().accepts_children());
    let child = stage.scene.create(Sprite::new(id));
    stage.scene.add_child(parent, child).unwrap();
    stage.move_to(parent, 5.0, 0.0);
    stage.move_to(child, 1.0, 0.0);
    assert!(stage.frame());
    let order = stage.renderer.recording().order();
    assert_eq!(order, [(parent, 0), (child, 0), (next, 0)]);
    assert_eq!(stage.element(child, 0).positions[0], [6.0, 0.0]);
}

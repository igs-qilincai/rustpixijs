//! Explicit attachment sets and their per-draw state.

use rpixi_core::interface::{
    AttachmentSet, ColorAttachment, Mask, RenderOptions, RenderTarget, Renderer,
};
use rpixi_core::shapes::Rectangle;
use rpixi_render::filter::AlphaFilter;
use rpixi_render::wgpu::Backends;

use crate::harness::*;
use crate::random::Drawing;
use crate::world::World;

async fn flipping_a_framed_target_moves_scissors_and_filters(backend: Backends) {
    let mut world = World::new(backend).await;
    let color = world.target(4, 6);
    let id = world.scene.textures.create_attachment_set(AttachmentSet {
        colors: vec![ColorAttachment::new(color)],
        depth_stencil: None,
    });
    let content = world.rect(world.root, [0., 0., 1., 4.], 0xff0000);
    let mask = world.rect(world.root, [0., 0., 1., 1.], 0xffffff);
    world
        .scene
        .set_mask(content, Some(Mask::new(mask)))
        .unwrap();
    let filtered = world.rect(world.root, [1., 0., 1., 1.], 0x00ff00);
    world.filter(filtered, [AlphaFilter::new(1.).filter()]);
    for flip_y in [false, true, false, true] {
        let options = RenderOptions {
            target: RenderTarget::Attachments {
                id,
                mip_level: 0,
                layer: 0,
                frame: Some(Rectangle::new(1., 1., 2., 4.)),
                flip_y,
                clear_depth: None,
                clear_stencil: None,
            },
            ..RenderOptions::default()
        };
        let (renderer, mut frame) = world.parts();
        renderer.render(&mut frame, &options).unwrap();
        let mut expected = ["...."; 6];
        expected[if flip_y { 4 } else { 1 }] = ".RG.";
        assert_eq!(rows(&world.read(color).await), expected);
    }
    world.render_to(color).unwrap();
    assert_eq!(
        rows(&world.read(color).await),
        ["RG..", "....", "....", "....", "....", "...."]
    );
}

async fn color_load_and_clear_apply_to_one_render_at_a_time(backend: Backends) {
    let mut world = World::new(backend).await;
    let color = world.target(1, 1);
    let id = world.scene.textures.create_attachment_set(AttachmentSet {
        colors: vec![ColorAttachment::new(color)],
        depth_stencil: None,
    });
    let mut options = RenderOptions {
        target: RenderTarget::attachments(id),
        clear: Some([1., 0., 0., 1.]),
        transform: None,
    };
    for (load, value, expected) in [
        (false, None, "R"),
        (true, Some([0., 0., 1., 1.]), "R"),
        (false, Some([0., 1., 0., 1.]), "G"),
        (true, None, "G"),
        (false, None, "R"),
    ] {
        let item = &mut world.scene.textures.attachment_set_mut(id).unwrap().colors[0];
        item.load = load;
        item.clear_value = value;
        let (renderer, mut frame) = world.parts();
        renderer.render(&mut frame, &options).unwrap();
        assert_eq!(rows(&world.read(color).await), [expected]);
    }
    options.clear = None;
    world.scene.textures.attachment_set_mut(id).unwrap().colors[0].clear_value =
        Some([0., 0., 1., 1.]);
    let (renderer, mut frame) = world.parts();
    renderer.render(&mut frame, &options).unwrap();
    assert_eq!(rows(&world.read(color).await), ["R"]);
}

on_all_backends!(
    flipping_a_framed_target_moves_scissors_and_filters,
    color_load_and_clear_apply_to_one_render_at_a_time,
);

//! Explicit attachment sets and their per-draw state.

use rpixi_core::interface::{
    AttachmentSet, ColorAttachment, Mask, RenderOptions, RenderTarget, Renderer,
};
use rpixi_core::interface::{Filter, FilterProgram, Payload, PipeId, RenderError, Shader, State};
use rpixi_core::objects::{Mesh, mesh_geometry};
use rpixi_core::shapes::Rectangle;
use rpixi_render::filter::AlphaFilter;
use rpixi_render::registry::{FilterPass, FilterPipe, PipeContext};
use rpixi_render::wgpu::{self, Backends};

use crate::harness::*;
use crate::random::Drawing;
use crate::world::World;

struct Direct(Shader);

impl FilterPipe for Direct {
    fn apply(
        &mut self,
        ctx: &mut PipeContext<'_>,
        encoder: &mut wgpu::CommandEncoder,
        pass: &FilterPass<'_>,
    ) -> Result<(), RenderError> {
        ctx.draw_filter(encoder, pass, &self.0, pass.filter.blend, &[])?;
        // Consume the draw now. Otherwise the next shared pass would set its own scissor.
        drop(pass.begin(encoder));
        Ok(())
    }
    fn reset(&mut self) {}
}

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
    let shader = rpixi_render::filter::fragment_source(
        "direct",
        "
        @fragment fn mainFragment(@location(0) uv: vec2f) -> @location(0) vec4f {
            return textureSample(uTexture,uSampler,uv);
        }",
    );
    let pipe = PipeId("direct");
    world
        .renderer
        .extensions()
        .add_filter(pipe, Direct(Shader::new(shader)));
    let direct = Filter::new(FilterProgram::Pipe {
        pipe,
        parameters: Payload::new(()),
    });
    world.filter(filtered, [AlphaFilter::new(1.).filter(), direct]);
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

async fn a_flipped_backdrop_retains_the_logical_row_order(backend: Backends) {
    use rpixi_core::interface::BlendMode;
    use rpixi_render::filter::blend_filter;
    let mut world = World::new(backend).await;
    let color = world.target(1, 6);
    let id = world.scene.textures.create_attachment_set(AttachmentSet {
        colors: vec![ColorAttachment::new(color)],
        depth_stencil: None,
    });
    for (y, rgb) in [(0., 0xff0000), (1., 0x00ff00), (2., 0x0000ff)] {
        world.rect(world.root, [0., y, 1., 1.], rgb);
    }
    // The difference to red removes the first row and leaves yellow in the next.
    let overlay = world.rect(world.root, [0., 0., 1., 2.], 0xff0000);
    world.filter(overlay, [blend_filter(BlendMode::Difference).unwrap()]);
    let options = RenderOptions {
        target: RenderTarget::Attachments {
            id,
            mip_level: 0,
            layer: 0,
            frame: Some(Rectangle::new(0., 1., 1., 4.)),
            flip_y: true,
            clear_depth: None,
            clear_stencil: None,
        },
        ..RenderOptions::default()
    };
    let (renderer, mut frame) = world.parts();
    renderer.render(&mut frame, &options).unwrap();
    let image = world.read(color).await;
    for (y, expected) in [
        (1, [0; 4]),
        (2, BLUE),
        (3, [255, 255, 0, 255]),
        (4, [0, 0, 0, 255]),
    ] {
        assert_near(pixel(&image, 0, y), expected, 1);
    }
}

// PixiJS v8.24.0 RenderTargetSystem flipY orientation toggle, rebind without a clear.
async fn the_same_front_face_survives_rebinding_with_load(backend: Backends) {
    let mut world = World::new(backend).await;
    let color = world.target(4, 4);
    let id = world.scene.textures.create_attachment_set(AttachmentSet {
        colors: vec![ColorAttachment::new(color)],
        depth_stencil: None,
    });
    let tex = texture(&mut world.scene.textures, 1, &[WHITE]);
    let uv = [[0., 0.], [1., 0.], [0., 1.], [1., 1.]];
    let geometry = mesh_geometry(
        &uv.map(|[x, y]| [4. * x, 4. * y]),
        &uv,
        Some(&[2, 1, 0, 2, 1, 3]),
    );
    let mut mesh = Mesh::new(geometry, tex);
    mesh.state = State {
        culling: true,
        ..State::default()
    };
    let node = world.scene.create_view(mesh);
    world.scene.add_child(world.root, node).unwrap();
    for (flip_y, tint, clear) in [
        (false, [255, 0, 0], Some([0.; 4])),
        (true, [0, 255, 0], None),
    ] {
        world.scene.set_tint(node, tint).unwrap();
        let options = RenderOptions {
            target: RenderTarget::Attachments {
                id,
                mip_level: 0,
                layer: 0,
                frame: None,
                flip_y,
                clear_depth: None,
                clear_stencil: None,
            },
            clear,
            transform: None,
        };
        let (renderer, mut frame) = world.parts();
        renderer.render(&mut frame, &options).unwrap();
    }
    let image = world.read(color).await;
    // Strictly inside the two front triangles and outside both on the right.
    assert_eq!(pixel(&image, 1, 0), RED);
    assert_eq!(pixel(&image, 1, 3), GREEN);
    assert_eq!(pixel(&image, 3, 1), [0; 4]);
}

on_all_backends!(
    the_same_front_face_survives_rebinding_with_load,
    a_flipped_backdrop_retains_the_logical_row_order,
    flipping_a_framed_target_moves_scissors_and_filters,
    color_load_and_clear_apply_to_one_render_at_a_time,
);

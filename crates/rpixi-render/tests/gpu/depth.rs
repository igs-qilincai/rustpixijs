// Ported from PixiJS v8.24.0 src/rendering/renderers/gl/renderTarget/__tests__/GlRenderTargetDepthClear.test.ts,
// gpu/pipeline/__tests__/PipelineSystem.test.ts and shared/texture/__tests__/TextureView.test.ts
// (MIT, see THIRD_PARTY_NOTICES.md).

use rpixi_core::interface::{
    AttachmentSet, AttachmentSetId, BlendMode, ColorAttachment, DepthStencilAttachment, Mask,
    NodeId, RenderError, RenderOptions, RenderTarget, Renderer, Shader, ShaderResource,
    ShaderSource, TextureAspect, TextureDescriptor, TextureFormat, TextureId,
    TextureViewDescriptor,
};
use rpixi_core::objects::{Mesh, mesh_geometry};
use rpixi_render::wgpu::{self, Backends, DownlevelFlags};

use crate::harness::*;
use crate::random::Drawing;
use crate::world::World;

fn images(world: &mut World, size: [u32; 2], antialias: bool) -> [TextureId; 2] {
    [
        TextureFormat::Rgba8Unorm,
        TextureFormat::Depth24PlusStencil8,
    ]
    .map(|format| {
        world
            .scene
            .textures
            .create_target(TextureDescriptor {
                format,
                antialias,
                style: NEAREST,
                ..TextureDescriptor::new(size[0], size[1])
            })
            .unwrap()
    })
}

fn target(world: &mut World, colors: &[TextureId], depth: TextureId) -> AttachmentSetId {
    world.scene.textures.create_attachment_set(AttachmentSet {
        colors: colors.iter().copied().map(ColorAttachment::new).collect(),
        depth_stencil: Some(DepthStencilAttachment::new(depth)),
    })
}

fn settings(world: &mut World, id: AttachmentSetId) -> &mut DepthStencilAttachment {
    world
        .scene
        .textures
        .attachment_set_mut(id)
        .unwrap()
        .depth_stencil
        .as_mut()
        .unwrap()
}

fn draw(
    world: &mut World,
    id: AttachmentSetId,
    color: bool,
    depth: bool,
    stencil: bool,
) -> Result<(), RenderError> {
    let options = RenderOptions {
        target: RenderTarget::Attachments {
            id,
            mip_level: 0,
            layer: 0,
            frame: None,
            flip_y: false,
            clear_depth: Some(depth),
            clear_stencil: Some(stencil),
        },
        clear: color.then_some([0.; 4]),
        transform: None,
    };
    let (renderer, mut frame) = world.parts();
    renderer.render(&mut frame, &options)
}

fn quad(world: &mut World, [left, right]: [f32; 2], z: f32, color: &str) -> NodeId {
    let fragment = if color.is_empty() {
        "@fragment fn fs_main() {}".to_owned()
    } else {
        format!("@fragment fn fs_main() -> @location(0) vec4f {{ return vec4f({color}, 1.); }}")
    };
    let geometry = mesh_geometry(
        &[[left, -1.], [right, -1.], [right, 1.], [left, 1.]],
        &[[0.; 2]; 4],
        Some(&[0, 1, 2, 0, 2, 3]),
    );
    let code = format!(
        "
        @vertex fn vs_main(@location(0) aPosition:vec2f) -> @builtin(position) vec4f {{
            return vec4f(aPosition,{z:?},1.);
        }}
        {fragment}
    "
    );
    let mut mesh = Mesh::with_shader(geometry, Shader::new(ShaderSource::new("depth test", code)));
    mesh.state.depth_test = true;
    mesh.state.depth_write = true;
    mesh.state.blend = BlendMode::None;
    let node = world.scene.create_view(mesh);
    world.scene.add_child(world.root, node).unwrap();
    node
}

fn sample(world: &mut World, depth: TextureId, aspect: TextureAspect, check: &str) -> NodeId {
    let ty = if aspect == TextureAspect::DepthOnly {
        "texture_depth_2d"
    } else {
        "texture_2d<u32>"
    };
    let code = format!(
        "
        @group(0) @binding(0) var image: {ty};
        @vertex fn vs_main(@location(0) aPosition:vec2f) -> @builtin(position) vec4f {{
            return vec4f(aPosition,0.,1.);
        }}
        @fragment fn fs_main(@builtin(position) p:vec4f) -> @location(0) vec4f {{
            let value=textureLoad(image,vec2i(p.xy),0);
            return select(vec4f(1.,0.,0.,1.),vec4f(0.,1.,0.,1.),{check});
        }}
    "
    );
    let shader = Shader::new(ShaderSource::new("depth reader", code)).with(
        "image",
        ShaderResource::TextureView {
            id: depth,
            view: TextureViewDescriptor {
                aspect,
                ..Default::default()
            },
        },
    );
    crate::integer_textures::draw(world, shader)
}

async fn depth_is_shared_between_a_depth_only_and_a_color_pass(backend: Backends) {
    let mut world = World::new(backend).await;
    for antialias in [false, true] {
        let [color, depth] = images(&mut world, [4, 1], antialias);
        let write = target(&mut world, &[], depth);
        let test = target(&mut world, &[color], depth);
        let near = quad(&mut world, [-1., 0.5], 0.2, "");
        draw(&mut world, write, true, true, true).unwrap();
        world.scene.destroy(near).unwrap();
        let far = quad(&mut world, [-0.5, 1.], 0.8, "1.,0.,0.");
        draw(&mut world, test, true, false, false).unwrap();
        assert_eq!(rows(&world.read(color).await), ["...R"]);
        draw(&mut world, test, true, true, false).unwrap();
        assert_eq!(rows(&world.read(color).await), [".RRR"]);
        world.scene.destroy(far).unwrap();
    }
    assert!(world.renderer.gpu().take_errors().is_empty());
}

async fn read_only_depth_switches_pipelines_without_losing_previous_values(backend: Backends) {
    let mut world = World::new(backend).await;
    let [color, depth] = images(&mut world, [4, 1], false);
    let id = target(&mut world, &[color], depth);
    // Reuse the very same shader instances, so the pipeline key is what matters.
    let near = quad(&mut world, [-1., 0.5], 0.2, "0.,0.,1.");
    let far = quad(&mut world, [-0.5, 1.], 0.6, "1.,0.,0.");
    world.scene.set_visible(near, false).unwrap();
    world.scene.set_visible(far, false).unwrap();
    for readonly in [true, false, true] {
        let d = settings(&mut world, id);
        d.depth_read_only = false;
        d.depth_clear_value = 0.75;
        draw(&mut world, id, true, true, true).unwrap();
        world.scene.set_visible(near, true).unwrap();
        settings(&mut world, id).depth_read_only = readonly;
        draw(&mut world, id, false, readonly, false).unwrap();
        world.scene.set_visible(near, false).unwrap();
        world.scene.set_visible(far, true).unwrap();
        settings(&mut world, id).depth_read_only = false;
        draw(&mut world, id, false, false, false).unwrap();
        assert_eq!(
            rows(&world.read(color).await),
            [if readonly { "BRRR" } else { "BBBR" }]
        );
        world.scene.set_visible(far, false).unwrap();
        let flat = world.rect(world.root, [0., 0., 4., 1.], 0xffffff);
        draw(&mut world, id, false, false, false).unwrap();
        world.scene.destroy(flat).unwrap();
        let behind = quad(&mut world, [-1., 1.], 0.8, "0.,1.,0.");
        draw(&mut world, id, true, true, false).unwrap();
        assert_eq!(rows(&world.read(color).await), ["...."]);
        settings(&mut world, id).depth_clear_value = 1.;
        draw(&mut world, id, true, true, false).unwrap();
        assert_eq!(rows(&world.read(color).await), ["GGGG"]);
        world.scene.destroy(behind).unwrap();
    }
    assert!(world.renderer.gpu().take_errors().is_empty());
}

async fn a_shader_can_only_read_an_attached_read_only_aspect(backend: Backends) {
    let mut world = World::new(backend).await;
    let [color, depth] = images(&mut world, [2, 1], false);
    let id = target(&mut world, &[color], depth);
    let near = quad(&mut world, [-1., 0.], 0.25, "1.,0.,0.");
    draw(&mut world, id, true, true, true).unwrap();
    world.scene.destroy(near).unwrap();
    sample(
        &mut world,
        depth,
        TextureAspect::DepthOnly,
        "abs(value - 0.25) < 0.001",
    );
    let error = draw(&mut world, id, false, false, false)
        .unwrap_err()
        .to_string();
    assert!(error.contains("read-only"), "{error}");
    settings(&mut world, id).depth_read_only = true;
    let result = draw(&mut world, id, false, true, false);
    let flags = world
        .renderer
        .gpu()
        .adapter()
        .get_downlevel_capabilities()
        .flags;
    if flags.contains(DownlevelFlags::READ_ONLY_DEPTH_STENCIL) {
        result.unwrap();
        assert_eq!(rows(&world.read(color).await), ["GR"]);
    } else {
        let error = result.unwrap_err().to_string();
        assert!(error.contains("cannot sample an attached"), "{error}");
    }
    // The same texture can be sampled independently on all three backends.
    assert_eq!(rows(&world.capture(2, 1).await), ["GR"]);
    assert!(world.renderer.gpu().take_errors().is_empty());
}

async fn stencil_and_depth_clear_independently_and_invalid_views_expire(backend: Backends) {
    let mut world = World::new(backend).await;
    let [color, depth] = images(&mut world, [1, 1], false);
    let id = target(&mut world, &[color], depth);
    let d = settings(&mut world, id);
    d.depth_clear_value = 0.25;
    d.stencil_clear_value = 7;
    draw(&mut world, id, true, true, true).unwrap();
    let d = settings(&mut world, id);
    d.depth_clear_value = 0.75;
    d.stencil_clear_value = 13;
    draw(&mut world, id, false, true, false).unwrap();
    if world.renderer.gpu().adapter().get_info().backend != wgpu::Backend::Gl {
        let node = sample(
            &mut world,
            depth,
            TextureAspect::StencilOnly,
            "value.r == 7u",
        );
        assert_eq!(rows(&world.capture(1, 1).await), ["G"]);
        settings(&mut world, id).stencil_read_only = true;
        world.scene.set_visible(node, false).unwrap();
        draw(&mut world, id, false, true, true).unwrap();
        world.scene.set_visible(node, true).unwrap();
        assert_eq!(rows(&world.capture(1, 1).await), ["G"]);
        world.scene.destroy(node).unwrap();
    }
    let reader = sample(
        &mut world,
        depth,
        TextureAspect::DepthOnly,
        "abs(value - 0.75) < 0.001",
    );
    assert_eq!(rows(&world.capture(1, 1).await), ["G"]);
    world.scene.set_visible(reader, false).unwrap();
    world.scene.textures.resize_target(depth, 2, 1).unwrap();
    assert!(matches!(
        draw(&mut world, id, true, true, true),
        Err(RenderError::Attachment(_))
    ));
    world.scene.textures.resize_target(color, 2, 1).unwrap();
    settings(&mut world, id).depth_clear_value = 0.125;
    draw(&mut world, id, true, true, true).unwrap();
    world.scene.set_visible(reader, true).unwrap();
    assert_eq!(rows(&world.capture(2, 1).await), ["RR"]);
    world.scene.textures.destroy(depth);
    assert!(matches!(
        draw(&mut world, id, true, true, true),
        Err(RenderError::Attachment(_))
    ));
    assert!(
        world
            .render_to(color)
            .unwrap_err()
            .to_string()
            .contains("destroyed")
    );
    assert!(world.renderer.gpu().take_errors().is_empty());
}

async fn a_read_only_stencil_keeps_bundles_but_rejects_writing_masks(backend: Backends) {
    let mut world = World::new(backend).await;
    let [color, depth] = images(&mut world, [12, 1], false);
    let id = target(&mut world, &[color], depth);
    let mut first = world.root;
    for i in 0..12 {
        let node = world.rect(world.root, [i as f32, 0., 1., 1.], 0x00ff00);
        if i == 0 {
            first = node;
        }
        if i % 2 == 1 {
            world.scene.set_blend(node, BlendMode::Add).unwrap();
        }
    }
    for readonly in [false, false, true, true, true, false] {
        let d = settings(&mut world, id);
        d.depth_read_only = readonly;
        d.stencil_read_only = readonly;
        draw(&mut world, id, true, true, true).unwrap();
        assert_eq!(rows(&world.read(color).await), ["GGGGGGGGGGGG"]);
    }
    let mask = world.rects(
        world.root,
        &[([0., 0., 1., 1.], 0xffffff), ([2., 0., 1., 1.], 0xffffff)],
    );
    world.scene.set_mask(first, Some(Mask::new(mask))).unwrap();
    settings(&mut world, id).stencil_read_only = true;
    assert!(matches!(
        draw(&mut world, id, true, true, true),
        Err(RenderError::Attachment(_))
    ));
    settings(&mut world, id).stencil_read_only = false;
    draw(&mut world, id, true, true, true).unwrap();
    assert_eq!(rows(&world.read(color).await), ["GGGGGGGGGGGG"]);
    assert!(world.renderer.gpu().take_errors().is_empty());
}

on_all_backends!(
    depth_is_shared_between_a_depth_only_and_a_color_pass,
    read_only_depth_switches_pipelines_without_losing_previous_values,
    a_shader_can_only_read_an_attached_read_only_aspect,
    stencil_and_depth_clear_independently_and_invalid_views_expire,
    a_read_only_stencil_keeps_bundles_but_rejects_writing_masks,
);

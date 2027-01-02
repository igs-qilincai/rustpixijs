// Ported from PixiJS v8.24.0 src/rendering/mask/stencil/__tests__/StencilMaskPipe.test.ts
// and src/rendering/renderers/ tests
// __tests__/{SharedMsaaRenderTargets,RenderTarget,RenderTargetSystem,copyDepthTexture}.test.ts,
// gl/renderTarget/__tests__/{GlRenderTargetDepthClear,GlRenderTargetColorAttachments}.test.ts,
// gpu/pipeline/__tests__/PipelineSystem.test.ts, gpu/renderTarget/__tests__/GpuRenderTargetAdaptor.test.ts
// and shared/texture/__tests__/TextureView.test.ts
// (MIT, see THIRD_PARTY_NOTICES.md).

use std::rc::Rc;

use rpixi_core::interface::{
    AttachmentSet, AttachmentSetId, BlendMode, ColorAttachment, DepthStencilAttachment, Mask,
    NodeId, RenderError, RenderOptions, RenderTarget, Renderer, Shader, ShaderResource,
    ShaderSource, TextureAspect, TextureDescriptor, TextureFormat, TextureId, TextureShape,
    TextureViewDescriptor,
};
use rpixi_core::objects::{Mesh, mesh_geometry};
use rpixi_render::RendererOptions;
use rpixi_render::registry::ManualClock;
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
    let (ty, sampler, read) = if aspect == TextureAspect::StencilOnly {
        ("texture_2d<u32>", "", "textureLoad(image,vec2i(p.xy),0)")
    } else if world.renderer.gpu().adapter().get_info().backend == wgpu::Backend::Gl {
        (
            "texture_2d<f32>",
            "@group(0) @binding(1) var imageSampler:sampler;",
            "textureSampleLevel(image,imageSampler,p.xy/vec2f(textureDimensions(image)),0.).r",
        )
    } else {
        ("texture_depth_2d", "", "textureLoad(image,vec2i(p.xy),0)")
    };
    let code = format!(
        "
        @group(0) @binding(0) var image: {ty};
        {sampler}
        @vertex fn vs_main(@location(0) aPosition:vec2f) -> @builtin(position) vec4f {{
            return vec4f(aPosition,0.,1.);
        }}
        @fragment fn fs_main(@builtin(position) p:vec4f) -> @location(0) vec4f {{
            let value={read};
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

async fn late_depth_inherits_only_the_same_sets_automatic_samples(backend: Backends) {
    let mut world = World::new(backend).await;
    for late in [false, true] {
        for other_first in [false, true] {
            let [color, depth] = [
                TextureFormat::Rgba8Unorm,
                TextureFormat::Depth24PlusStencil8,
            ]
            .map(|format| {
                world
                    .scene
                    .textures
                    .create_target(TextureDescriptor {
                        format,
                        resolution: 1.75,
                        antialias: true,
                        style: NEAREST,
                        ..TextureDescriptor::new(502, 112)
                    })
                    .unwrap()
            });
            let first = target(&mut world, &[color], depth);
            let second = target(&mut world, &[color], depth);
            if late {
                world
                    .scene
                    .textures
                    .attachment_set_mut(first)
                    .unwrap()
                    .depth_stencil = None;
            }
            let node = if other_first {
                quad(&mut world, [-1., 1.], 0.1, "0.,0.,1.")
            } else {
                quad(&mut world, [-1., 0.], 0.3, "0.,1.,0.")
            };
            draw(&mut world, first, true, true, true).unwrap();
            world.scene.destroy(node).unwrap();
            if late && !other_first {
                // An unrelated explicit clear must leave the automatic samples alone.
                let other = world
                    .scene
                    .textures
                    .create_target(
                        world
                            .scene
                            .textures
                            .get(depth)
                            .unwrap()
                            .descriptor()
                            .clone(),
                    )
                    .unwrap();
                let intervening = target(&mut world, &[color], other);
                draw(&mut world, intervening, false, true, true).unwrap();
            }
            world
                .scene
                .textures
                .attachment_set_mut(first)
                .unwrap()
                .depth_stencil = Some(DepthStencilAttachment::new(depth));
            if other_first {
                let near = quad(&mut world, [-1., 0.], 0.3, "0.,1.,0.");
                draw(&mut world, second, false, true, false).unwrap();
                world.scene.destroy(near).unwrap();
            } else {
                let far = quad(&mut world, [-1., 1.], 0.8, "0.,0.,1.");
                draw(&mut world, first, false, false, false).unwrap();
                world.scene.destroy(far).unwrap();
            }
            let red = quad(&mut world, [-1., 1.], 0.6, "1.,0.,0.");
            draw(
                &mut world,
                if other_first { first } else { second },
                false,
                false,
                false,
            )
            .unwrap();
            world.scene.destroy(red).unwrap();
            let row = "G".repeat(251) + &"R".repeat(251);
            assert_eq!(rows(&world.read(color).await), vec![row; 112]);
        }
    }
    assert!(world.renderer.gpu().take_errors().is_empty());
}

async fn multisampled_color_and_depth_belong_to_the_textures(backend: Backends) {
    let mut world = World::new(backend).await;
    let [color, depth] = images(&mut world, [4, 1], true);
    let first = target(&mut world, &[color], depth);
    let second = target(&mut world, &[color], depth);
    for (step, width) in [4, 8, 8].into_iter().enumerate() {
        if step == 1 {
            for id in [color, depth] {
                world.scene.textures.resize_target(id, width, 1).unwrap();
            }
        } else if step == 2 {
            world.scene.textures.unload(depth).unwrap();
        }
        let near = quad(&mut world, [-1., 0.], 0.3, "0.,1.,0.");
        draw(&mut world, first, true, true, true).unwrap();
        world.scene.destroy(near).unwrap();
        let far = quad(&mut world, [-1., 1.], 0.6, "1.,0.,0.");
        draw(&mut world, second, false, false, false).unwrap();
        world.scene.destroy(far).unwrap();
        let blue = quad(&mut world, [-1., 1.], 0.8, "0.,0.,1.");
        settings(&mut world, first).depth_read_only = true;
        draw(&mut world, first, false, false, false).unwrap();
        settings(&mut world, first).depth_read_only = false;
        assert_eq!(
            rows(&world.read(color).await),
            [if width == 4 { "GGRR" } else { "GGGGRRRR" }]
        );
        draw(&mut world, second, true, true, true).unwrap();
        world.scene.destroy(blue).unwrap();
        let green = quad(&mut world, [-1., 0.], 0.3, "0.,1.,0.");
        draw(&mut world, first, false, false, false).unwrap();
        world.scene.destroy(green).unwrap();
        assert_eq!(
            rows(&world.read(color).await),
            [if width == 4 { "GGBB" } else { "GGGGBBBB" }]
        );
    }
    let live = world.renderer.stats().live_textures;
    let red = quad(&mut world, [-1., 1.], 0.6, "1.,0.,0.");
    assert!(world.scene.textures.destroy_attachment_set(first));
    draw(&mut world, second, false, false, false).unwrap();
    world.scene.destroy(red).unwrap();
    assert_eq!(rows(&world.read(color).await), ["GGGGRRRR"]);
    assert!(world.scene.textures.destroy_attachment_set(second));
    let third = target(&mut world, &[color], depth);
    let blue = quad(&mut world, [-1., 1.], 0.45, "0.,0.,1.");
    draw(&mut world, third, false, false, false).unwrap();
    world.scene.destroy(blue).unwrap();
    assert_eq!(rows(&world.read(color).await), ["GGGGBBBB"]);
    assert_eq!(world.renderer.stats().live_textures, live);
    let strip = quad(&mut world, [-0.25, 0.25], 0.1, "1.,0.,0.");
    let (renderer, mut frame) = world.parts();
    renderer
        .render(
            &mut frame,
            &RenderOptions {
                target: RenderTarget::texture(color),
                clear: None,
                transform: None,
            },
        )
        .unwrap();
    world.scene.destroy(strip).unwrap();
    assert_eq!(rows(&world.read(color).await), ["GGGRRBBB"]);
    let before = world.renderer.stats().live_textures;
    for id in [color, depth] {
        assert!(world.scene.textures.destroy(id));
    }
    let empty = world.target(1, 1);
    world.render_to(empty).unwrap();
    // Color, MSAA samples and at least the explicit depth image went away.
    assert!(world.renderer.stats().live_textures + 2 <= before);
    assert!(world.renderer.gpu().take_errors().is_empty());
}

async fn cube_faces_reuse_one_depth_image(backend: Backends) {
    let mut world = World::new(backend).await;
    let [_, depth] = images(&mut world, [2, 2], false);
    let cube = world
        .scene
        .textures
        .create_target(TextureDescriptor {
            shape: TextureShape::Cube,
            ..TextureDescriptor::new(2, 2)
        })
        .unwrap();
    let id = target(&mut world, &[cube], depth);
    for (layer, z) in [0.8, 0.95, 0.6, 0.95, 0.4, 0.95].into_iter().enumerate() {
        let node = quad(&mut world, [-1., 1.], z, "0.,1.,0.");
        let (renderer, mut frame) = world.parts();
        renderer
            .render(
                &mut frame,
                &RenderOptions {
                    target: RenderTarget::Attachments {
                        id,
                        mip_level: 0,
                        layer: layer as u32,
                        frame: None,
                        flip_y: false,
                        clear_depth: Some(layer == 0),
                        clear_stencil: Some(true),
                    },
                    clear: Some([0.; 4]),
                    transform: None,
                },
            )
            .unwrap();
        world.scene.destroy(node).unwrap();
        let reader = sample(
            &mut world,
            depth,
            TextureAspect::DepthOnly,
            [
                "abs(value - 0.8) < 0.001",
                "abs(value - 0.6) < 0.001",
                "abs(value - 0.4) < 0.001",
            ][layer / 2],
        );
        assert_eq!(rows(&world.capture(2, 2).await), ["GG"; 2]);
        world.scene.destroy(reader).unwrap();
    }
    assert!(world.renderer.gpu().take_errors().is_empty());
}

async fn depth_only_draws_and_clears_preserve_both_colors(backend: Backends) {
    let mut world = World::new(backend).await;
    for aa in [true, false] {
        let [a, depth] = images(&mut world, [2, 1], aa);
        let [b, _] = images(&mut world, [2, 1], aa);
        let id = target(&mut world, &[a, b], depth);
        let colors = &mut world.scene.textures.attachment_set_mut(id).unwrap().colors;
        colors[0].clear_value = Some([1., 0., 0., 1.]);
        colors[1].clear_value = Some([0., 0., 1., 1.]);
        draw(&mut world, id, true, true, true).unwrap();
        for (d, s) in [(false, true), (true, false), (true, true)] {
            let node = quad(&mut world, [-1., 0.], 0.2, "");
            draw(&mut world, id, false, d, s).unwrap();
            world.scene.destroy(node).unwrap();
            assert_eq!(rows(&world.read(a).await), ["RR"]);
            assert_eq!(rows(&world.read(b).await), ["BB"]);
        }
        let node = quad(&mut world, [-1., 1.], 0.7, "0.,1.,0.");
        draw(&mut world, id, false, false, false).unwrap();
        world.scene.destroy(node).unwrap();
        assert_eq!(rows(&world.read(a).await), ["RG"]);
        assert_eq!(rows(&world.read(b).await), ["BB"]);
    }
    assert!(world.renderer.gpu().take_errors().is_empty());
}

async fn a_bad_mip_does_not_consume_the_first_stencil_mask(backend: Backends) {
    let mut world = World::new(backend).await;
    let node = world.rect(world.root, [0., 0., 4., 1.], 0xff0000);
    let mask = world.rects(
        world.root,
        &[([0., 0., 1., 1.], 0xffffff), ([2., 0., 1., 1.], 0xffffff)],
    );
    world.scene.set_mask(node, Some(Mask::new(mask))).unwrap();
    let id = world.target(4, 1);
    let (renderer, mut frame) = world.parts();
    let options = RenderOptions {
        target: RenderTarget::Texture {
            id,
            mip_level: 1,
            layer: 0,
            frame: None,
        },
        clear: Some([0.; 4]),
        transform: None,
    };
    assert!(renderer.render(&mut frame, &options).is_err());
    world.render_to(id).unwrap();
    assert_eq!(rows(&world.read(id).await), ["R.R."]);
    assert!(world.renderer.gpu().take_errors().is_empty());
}

async fn depth_copy_buffer_expires_from_its_last_copy_and_rebuilds(backend: Backends) {
    let clock = ManualClock::default();
    let mut world = World::with(RendererOptions {
        clock: Rc::new(clock.clone()),
        max_idle_ms: Some(0.),
        ..options(backend)
    })
    .await;
    let [_, source] = images(&mut world, [6, 4], false);
    let [_, dest] = images(&mut world, [6, 4], false);
    let src = target(&mut world, &[], source);
    let dst = target(&mut world, &[], dest);
    draw(&mut world, src, false, true, true).unwrap();
    draw(&mut world, dst, false, true, true).unwrap();
    clock.advance(1.);
    world.renderer.collect_garbage();
    let idle = world.renderer.stats().live_buffers;

    // A copy between frames must use its own timestamp, even at a zero limit.
    clock.advance(1.);
    copy(&mut world, RenderTarget::attachments(src), dest).unwrap();
    world.renderer.collect_garbage();
    assert_eq!(world.renderer.stats().live_buffers, idle + 1);

    assert!(world.renderer.set_max_idle_ms(Some(10.)));
    clock.advance(9.);
    copy(&mut world, RenderTarget::attachments(src), dest).unwrap();
    clock.advance(9.);
    world.renderer.collect_garbage();
    assert_eq!(world.renderer.stats().live_buffers, idle + 1);
    clock.advance(1.);
    world.renderer.collect_garbage();
    assert_eq!(world.renderer.stats().live_buffers, idle);

    settings(&mut world, src).depth_clear_value = 0.25;
    draw(&mut world, src, false, true, true).unwrap();
    let before = world.renderer.stats().live_buffers;
    copy(&mut world, RenderTarget::attachments(src), dest).unwrap();
    assert_eq!(world.renderer.stats().live_buffers, before + 1);
    sample(&mut world, dest, TextureAspect::DepthOnly, "value < 0.5");
    assert_eq!(
        rows(&world.capture(6, 4).await),
        ["RRGGGG", "RRGGGG", "RRRRRR", "RRRRRR"]
    );
    assert!(world.renderer.gpu().take_errors().is_empty());
}

async fn the_caller_owns_resized_depth_only_images_and_copy_destinations(backend: Backends) {
    let mut world = World::new(backend).await;
    let [_, source] = images(&mut world, [2, 2], false);
    let [_, dest] = images(&mut world, [6, 4], false);
    let src = target(&mut world, &[], source);
    let dst = target(&mut world, &[], dest);
    draw(&mut world, src, false, true, true).unwrap();
    draw(&mut world, dst, false, true, true).unwrap();
    world.scene.textures.resize_target(source, 6, 4).unwrap();
    let node = quad(&mut world, [-1., 0.], 0.25, "");
    draw(&mut world, src, false, true, true).unwrap();
    world.scene.destroy(node).unwrap();
    copy(&mut world, RenderTarget::attachments(src), dest).unwrap();
    assert!(world.scene.textures.destroy_attachment_set(src));
    assert!(world.scene.textures.destroy_attachment_set(dst));
    assert!(world.scene.textures.destroy(source));
    let reader = sample(&mut world, dest, TextureAspect::DepthOnly, "value < 0.5");
    assert_eq!(
        rows(&world.capture(6, 4).await),
        ["RRGGRR", "RRGGRR", "RRRRRR", "RRRRRR"]
    );
    world.scene.destroy(reader).unwrap();
    let desc = world.scene.textures.get(dest).unwrap().descriptor().clone();
    assert!(world.renderer.gpu().take_errors().is_empty());
    world.renderer.destroy();
    assert_eq!(world.scene.textures.get(dest).unwrap().descriptor(), &desc);
    world.renderer.reopen(None).await.unwrap();
    // The caller keeps the id. GPU-only contents are re-created on this device.
    let next = target(&mut world, &[], dest);
    settings(&mut world, next).depth_clear_value = 0.125;
    draw(&mut world, next, false, true, true).unwrap();
    let reader = sample(
        &mut world,
        dest,
        TextureAspect::DepthOnly,
        "abs(value - 0.125) < 0.001",
    );
    assert_eq!(rows(&world.capture(6, 4).await), ["GGGGGG"; 4]);
    world.scene.set_visible(reader, false).unwrap();
    let [_, other] = images(&mut world, [6, 4], false);
    let source = target(&mut world, &[], other);
    settings(&mut world, source).depth_clear_value = 0.75;
    draw(&mut world, source, false, true, true).unwrap();
    copy(&mut world, RenderTarget::attachments(source), dest).unwrap();
    world.scene.set_visible(reader, true).unwrap();
    assert_eq!(
        rows(&world.capture(6, 4).await),
        ["GGRRRR", "GGRRRR", "GGGGGG", "GGGGGG"]
    );
    assert!(world.renderer.gpu().take_errors().is_empty());
}

on_all_backends!(
    depth_copy_buffer_expires_from_its_last_copy_and_rebuilds,
    the_caller_owns_resized_depth_only_images_and_copy_destinations,
    a_bad_mip_does_not_consume_the_first_stencil_mask,
    cube_faces_reuse_one_depth_image,
    depth_only_draws_and_clears_preserve_both_colors,
    late_depth_inherits_only_the_same_sets_automatic_samples,
    multisampled_color_and_depth_belong_to_the_textures,
    region_copies_preserve_stencil_and_untouched_depth,
    automatic_depth_copies_clip_both_origins_and_expire_with_the_target,
    depth_is_shared_between_a_depth_only_and_a_color_pass,
    read_only_depth_switches_pipelines_without_losing_previous_values,
    a_shader_can_only_read_an_attached_read_only_aspect,
    stencil_and_depth_clear_independently_and_invalid_views_expire,
    a_read_only_stencil_keeps_bundles_but_rejects_writing_masks,
);

fn copy(world: &mut World, source: RenderTarget, dst: TextureId) -> Result<(), RenderError> {
    world
        .renderer
        .copy_depth_texture(&world.scene.textures, source, dst, [1, 1], [4, 2], [2, 0])
}

async fn region_copies_preserve_stencil_and_untouched_depth(backend: Backends) {
    let mut world = World::new(backend).await;
    for antialias in [false, true] {
        let [source_color, source_depth] = images(&mut world, [6, 4], antialias);
        let [dest_color, dest_depth] = images(&mut world, [6, 4], false);
        let src = target(&mut world, &[source_color], source_depth);
        let dst = target(&mut world, &[dest_color], dest_depth);
        let d = settings(&mut world, dst);
        d.stencil_clear_value = 23;
        d.depth_clear_value = 0.75;
        draw(&mut world, dst, true, true, true).unwrap();
        let near = quad(&mut world, [-1., 0.], 0.25, "1.,0.,0.");
        draw(&mut world, src, true, true, true).unwrap();
        world.scene.destroy(near).unwrap();
        let result = copy(&mut world, RenderTarget::attachments(src), dest_depth);
        if antialias && world.renderer.gpu().adapter().get_info().backend == wgpu::Backend::Gl {
            let error = result.unwrap_err().to_string();
            assert!(
                error.contains("WebGL2 cannot copy multisampled depth"),
                "{error}"
            );
            continue;
        }
        result.unwrap();
        let reader = sample(
            &mut world,
            dest_depth,
            TextureAspect::DepthOnly,
            "value < 0.5",
        );
        assert_eq!(
            rows(&world.capture(6, 4).await),
            ["RRGGRR", "RRGGRR", "RRRRRR", "RRRRRR"]
        );
        world.scene.destroy(reader).unwrap();
        let reader = sample(
            &mut world,
            dest_depth,
            TextureAspect::DepthOnly,
            "abs(value - 0.75) < 0.001",
        );
        assert_eq!(
            rows(&world.capture(6, 4).await),
            ["GGRRRR", "GGRRRR", "GGGGGG", "GGGGGG"]
        );
        world.scene.destroy(reader).unwrap();
        if world.renderer.gpu().adapter().get_info().backend != wgpu::Backend::Gl {
            let reader = sample(
                &mut world,
                dest_depth,
                TextureAspect::StencilOnly,
                "value.r == 23u",
            );
            assert_eq!(rows(&world.capture(6, 4).await), ["GGGGGG"; 4]);
            world.scene.destroy(reader).unwrap();
        }
        // Empty after clipping, with origins that cannot safely be added in i32.
        world
            .renderer
            .copy_depth_texture(
                &world.scene.textures,
                RenderTarget::attachments(src),
                dest_depth,
                [i32::MIN, 0],
                [u32::MAX; 2],
                [i32::MAX, 0],
            )
            .unwrap();
        let reader = sample(
            &mut world,
            dest_depth,
            TextureAspect::DepthOnly,
            "value < 0.5",
        );
        assert_eq!(
            rows(&world.capture(6, 4).await),
            ["RRGGRR", "RRGGRR", "RRRRRR", "RRRRRR"]
        );
        world.scene.destroy(reader).unwrap();
        for id in [source_color, source_depth] {
            world.scene.textures.resize_target(id, 5, 3).unwrap();
        }
        let full = quad(&mut world, [-1., 1.], 0.1, "1.,0.,0.");
        draw(&mut world, src, true, true, true).unwrap();
        world.scene.destroy(full).unwrap();
        copy(&mut world, RenderTarget::attachments(src), dest_depth).unwrap();
        let reader = sample(
            &mut world,
            dest_depth,
            TextureAspect::DepthOnly,
            "value < 0.5",
        );
        assert_eq!(
            rows(&world.capture(6, 4).await),
            ["RRGGGG", "RRGGGG", "RRRRRR", "RRRRRR"]
        );
        world.scene.destroy(reader).unwrap();
    }
    assert!(world.renderer.gpu().take_errors().is_empty());
}

async fn automatic_depth_copies_clip_both_origins_and_expire_with_the_target(backend: Backends) {
    let mut world = World::new(backend).await;
    let source = world.target(6, 4);
    let [color, depth] = images(&mut world, [6, 4], false);
    let dst = target(&mut world, &[color], depth);
    draw(&mut world, dst, true, true, true).unwrap();
    let quad = quad(&mut world, [-1., 0.], 0.25, "1.,0.,0.");
    world.render_to(source).unwrap();
    world.scene.destroy(quad).unwrap();
    world
        .renderer
        .copy_depth_texture(
            &world.scene.textures,
            RenderTarget::texture(source),
            depth,
            [-1, 0],
            [5, 4],
            [1, -1],
        )
        .unwrap();
    let reader = sample(&mut world, depth, TextureAspect::DepthOnly, "value < 0.5");
    assert_eq!(
        rows(&world.capture(6, 4).await),
        ["RRGGGR", "RRGGGR", "RRGGGR", "RRRRRR"]
    );
    world.scene.destroy(reader).unwrap();
    assert!(copy(&mut world, RenderTarget::attachments(dst), depth).is_err());
    assert!(copy(&mut world, RenderTarget::texture(source), color).is_err());
    world.scene.textures.unload(source).unwrap();
    assert!(copy(&mut world, RenderTarget::texture(source), depth).is_err());
    assert!(world.renderer.gpu().take_errors().is_empty());
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen_test::wasm_bindgen_test]
async fn webgl2_depth_requires_a_nearest_sampler_and_switches_layouts() {
    let mut world = World::new(Backends::GL).await;
    let [_, depth] = images(&mut world, [2, 1], false);
    let target = target(&mut world, &[], depth);
    settings(&mut world, target).depth_clear_value = 0.75;
    draw(&mut world, target, false, true, true).unwrap();
    let view = ShaderResource::TextureView {
        id: depth,
        view: TextureViewDescriptor {
            aspect: TextureAspect::DepthOnly,
            ..Default::default()
        },
    };
    let shader = |sampler: &str, read: &str| {
        let wgsl = format!(
            "
            @group(0) @binding(0) var image:texture_2d<f32>;
            {sampler}
            @vertex fn vs_main(@location(0) aPosition:vec2f)->@builtin(position) vec4f {{
                return vec4f(aPosition,0.,1.);
            }}
            @fragment fn fs_main()->@location(0) vec4f {{
                let r={read}.r;
                return vec4f(r,0.,0.,1.);
            }}
        "
        );
        Shader::new(ShaderSource::new("read color or depth", wgsl)).with("image", view.clone())
    };
    let declaration = "@group(1) @binding(0) var imageSampler:sampler;";
    let dest = world.target(1, 1);
    for sampler in ["", declaration] {
        let wrong = shader(sampler, "textureLoad(image,vec2i(0),0)");
        let node = crate::integer_textures::draw(&mut world, wrong);
        let error = world.render_to(dest).unwrap_err().to_string();
        assert!(
            error.contains("textureSampleLevel") && error.contains("textureLoad"),
            "{error}"
        );
        world.scene.destroy(node).unwrap();
    }
    let reader = shader(
        declaration,
        "textureSampleLevel(image,imageSampler,vec2f(0.5),0.)",
    );
    let wrong = reader
        .clone()
        .with("imageSampler", ShaderResource::Sampler(Default::default()));
    let invalid = crate::integer_textures::draw(&mut world, wrong);
    let reason = world.render_to(dest).unwrap_err().to_string();
    assert!(reason.contains("automatic nearest"), "{reason}");
    world.scene.destroy(invalid).unwrap();
    let node = crate::integer_textures::draw(&mut world, reader);
    let color = world
        .scene
        .textures
        .create(
            TextureDescriptor::new(2, 1),
            [RED, BLUE].as_flattened().to_vec(),
        )
        .unwrap();
    for use_depth in [false, true, false, true] {
        let texture = if use_depth {
            view.clone()
        } else {
            ShaderResource::Texture(color)
        };
        let mesh = world.scene.view_mut::<Mesh>(node).unwrap();
        mesh.shader.as_mut().unwrap().set("image", texture);
        let image = world.capture(1, 1).await;
        // The color samples the midpoint linearly. Depth is unfilterable.
        assert_near(
            pixel(&image, 0, 0),
            [if use_depth { 191 } else { 128 }, 0, 0, 255],
            1,
        );
    }
    assert!(world.renderer.gpu().take_errors().is_empty());
}

#[cfg(target_arch = "wasm32")]
async fn pending_screen_depth(backend: Backends) {
    use rpixi_render::{RendererOptions, gpu::Screen};
    for antialias in [false, true] {
        let canvas = web_sys::OffscreenCanvas::new(6, 4).unwrap();
        let mut world = World::with(RendererOptions {
            screen: Some(Screen::OffscreenCanvas(canvas)),
            width: 6.,
            height: 4.,
            auto_present: false,
            antialias,
            ..options(backend)
        })
        .await;
        let [color, depth] = images(&mut world, [6, 4], false);
        let dst = target(&mut world, &[color], depth);
        draw(&mut world, dst, true, true, true).unwrap();
        let near = quad(&mut world, [-1., 0.], 0.25, "1.,0.,0.");
        let (renderer, mut frame) = world.parts();
        renderer
            .render(
                &mut frame,
                &RenderOptions {
                    clear: Some([0.; 4]),
                    ..Default::default()
                },
            )
            .unwrap();
        world.scene.destroy(near).unwrap();
        let result = copy(&mut world, RenderTarget::Screen, depth);
        assert!(world.renderer.present());
        assert!(copy(&mut world, RenderTarget::Screen, depth).is_err());
        if antialias && backend == Backends::GL {
            let error = result.unwrap_err().to_string();
            assert!(
                error.contains("WebGL2 cannot copy multisampled depth"),
                "{error}"
            );
        } else {
            result.unwrap();
            sample(&mut world, depth, TextureAspect::DepthOnly, "value < 0.5");
            assert_eq!(
                rows(&world.capture(6, 4).await),
                ["RRGGRR", "RRGGRR", "RRRRRR", "RRRRRR"]
            );
        }
        assert!(world.renderer.gpu().take_errors().is_empty());
    }
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen_test::wasm_bindgen_test]
async fn webgpu_copies_pending_screen_depth() {
    pending_screen_depth(Backends::BROWSER_WEBGPU).await;
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen_test::wasm_bindgen_test]
async fn webgl2_copies_pending_screen_depth() {
    pending_screen_depth(Backends::GL).await;
}

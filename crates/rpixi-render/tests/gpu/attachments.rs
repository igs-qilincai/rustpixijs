//! Explicit attachment sets and their per-draw state.

use rpixi_core::interface::{
    AttachmentSet, AttachmentSetId, BlendMode, ColorAttachment, Mask, NodeId, RenderOptions,
    RenderTarget, Renderer, ShaderSource, TextureDescriptor, TextureFormat, TextureId,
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

fn group(world: &mut World, ids: &[TextureId]) -> AttachmentSetId {
    let colors = ids.iter().copied().map(ColorAttachment::new).collect();
    world.scene.textures.create_attachment_set(AttachmentSet {
        colors,
        depth_stencil: None,
    })
}

fn render(
    world: &mut World,
    id: AttachmentSetId,
    clear: Option<[f32; 4]>,
) -> Result<(), RenderError> {
    let options = RenderOptions {
        target: RenderTarget::attachments(id),
        clear,
        transform: None,
    };
    let (renderer, mut frame) = world.parts();
    renderer.render(&mut frame, &options)
}

fn quad(world: &mut World, code: &str) -> NodeId {
    blended(world, code, BlendMode::None)
}

fn blended(world: &mut World, code: &str, blend: BlendMode) -> NodeId {
    let code = format!(
        "
        @vertex fn vs_main(@location(0) aPosition:vec2f) -> @builtin(position) vec4f {{
            return vec4f(aPosition,0.0,1.0);
        }}
        {code}
    "
    );
    let geometry = mesh_geometry(
        &[[-1., -1.], [1., -1.], [1., 1.], [-1., 1.]],
        &[[0.; 2]; 4],
        Some(&[0, 1, 2, 0, 2, 3]),
    );
    let shader = Shader::new(ShaderSource::new("attachment test", code));
    let mut mesh = Mesh::with_shader(geometry, shader);
    mesh.state.blend = blend;
    let node = world.scene.create_view(mesh);
    world.scene.add_child(world.root, node).unwrap();
    node
}

async fn outputs_follow_reordered_attachments_and_keep_their_samples(backend: Backends) {
    let mut world = World::new(backend).await;
    for antialias in [false, true] {
        let [a, b] = [(); 2].map(|_| {
            world
                .scene
                .textures
                .create_target(TextureDescriptor {
                    antialias,
                    ..TextureDescriptor::new(2, 2)
                })
                .unwrap()
        });
        let id = group(&mut world, &[a, b]);
        let node = quad(
            &mut world,
            "
            struct Colors { @location(1) green:vec4f, @location(0) red:vec4f }
            @fragment fn fs_main() -> Colors {
                return Colors(vec4f(0.,1.,0.,1.),vec4f(1.,0.,0.,1.));
            }
        ",
        );
        render(&mut world, id, Some([0.; 4])).unwrap();
        assert_eq!(rows(&world.read(a).await), ["RR", "RR"]);
        assert_eq!(rows(&world.read(b).await), ["GG", "GG"]);
        world
            .scene
            .textures
            .attachment_set_mut(id)
            .unwrap()
            .colors
            .reverse();
        render(&mut world, id, None).unwrap();
        assert_eq!(rows(&world.read(a).await), ["GG", "GG"]);
        assert_eq!(rows(&world.read(b).await), ["RR", "RR"]);
        world.scene.destroy(node).unwrap();
        let first = &mut world.scene.textures.attachment_set_mut(id).unwrap().colors[0];
        first.load = true;
        render(&mut world, id, Some([0., 0., 1., 1.])).unwrap();
        assert_eq!(rows(&world.read(a).await), ["BB", "BB"]);
        assert_eq!(rows(&world.read(b).await), ["RR", "RR"]);
        world.render_to(a).unwrap();
        render(&mut world, id, None).unwrap();
        assert_eq!(rows(&world.read(a).await), ["..", ".."]);
        assert_eq!(rows(&world.read(b).await), ["RR", "RR"]);
    }
    assert!(world.renderer.gpu().take_errors().is_empty());
}

async fn external_aliases_and_stale_attachments_fail_without_writing(backend: Backends) {
    let mut world = World::new(backend).await;
    let [a, b, c] = [(); 3].map(|_| world.target(1, 1));
    let id = group(&mut world, &[a, b]);
    render(&mut world, id, Some([1., 0., 0., 1.])).unwrap();
    let image = world.renderer.texture(&world.scene.textures, a).unwrap();
    world.renderer.bind_texture(&world.scene.textures, b, image);
    assert!(matches!(
        render(&mut world, id, Some([0., 1., 0., 1.])),
        Err(RenderError::Attachment(_))
    ));
    assert_eq!(rows(&world.read(a).await), ["R"]);
    world.renderer.unbind_texture(&world.scene.textures, b);
    world.scene.textures.destroy(b);
    assert!(matches!(
        render(&mut world, id, Some([0., 1., 0., 1.])),
        Err(RenderError::Attachment(_))
    ));
    assert_eq!(rows(&world.read(a).await), ["R"]);
    world.scene.textures.attachment_set_mut(id).unwrap().colors[1].id = c;
    render(&mut world, id, Some([0., 1., 0., 1.])).unwrap();
    assert_eq!(rows(&world.read(c).await), ["G"]);
    use crate::integer_textures::{draw, reader};
    draw(&mut world, reader(c, "f32", "a.g > 0.5"));
    let error = render(&mut world, id, None).unwrap_err().to_string();
    assert!(error.contains("active render attachment"), "{error}");
    world.render_to(a).unwrap();
    assert_eq!(rows(&world.read(a).await), ["G"]);
    assert!(world.renderer.gpu().take_errors().is_empty());
}

async fn attachment_formats_limit_the_bytes_per_sample(backend: Backends) {
    let mut world = World::new(backend).await;
    let ids = [(); 3].map(|_| {
        world
            .scene
            .textures
            .create_target(TextureDescriptor {
                format: TextureFormat::Rgba32Uint,
                ..TextureDescriptor::new(2, 2)
            })
            .unwrap()
    });
    let id = group(&mut world, &ids);
    assert!(matches!(
        render(&mut world, id, Some([0.; 4])),
        Err(RenderError::Attachment(_))
    ));
    assert!(world.renderer.gpu().take_errors().is_empty());
}

async fn float_and_integer_attachments_keep_independent_contents_and_types(backend: Backends) {
    use crate::integer_textures::{draw, reader};
    let mut world = World::new(backend).await;
    let color = world.target(1, 1);
    let data = world
        .scene
        .textures
        .create_target(TextureDescriptor {
            format: TextureFormat::R32Uint,
            ..TextureDescriptor::new(1, 1)
        })
        .unwrap();
    let id = group(&mut world, &[color, data]);
    let clear = &mut world.scene.textures.attachment_set_mut(id).unwrap().colors[1];
    clear.clear_value = Some([f64::from(u32::MAX), 0., 0., 0.]);
    render(&mut world, id, Some([1., 0., 0., 1.])).unwrap();
    assert_eq!(rows(&world.read(color).await), ["R"]);
    let node = draw(&mut world, reader(data, "u32", "a.r == 0xffffffffu"));
    assert_eq!(rows(&world.capture(1, 1).await), ["G"]);
    world.scene.destroy(node).unwrap();
    let single = group(&mut world, &[data]);
    world
        .scene
        .textures
        .attachment_set_mut(single)
        .unwrap()
        .colors[0]
        .clear_value = Some([42., 0., 0., 0.]);
    render(&mut world, single, Some([0.; 4])).unwrap();
    render(&mut world, id, None).unwrap();
    let node = draw(&mut world, reader(data, "u32", "a.r == 42u"));
    assert_eq!(rows(&world.capture(1, 1).await), ["G"]);
    world.scene.destroy(node).unwrap();
    let shader = |ty| {
        format!(
            "
        struct Colors {{ @location(0) color:vec4f, @location(1) object:{ty} }}
        @fragment fn fs_main() -> Colors {{
            return Colors(vec4f(0.,0.,1.,1.), {ty}(1234567));
        }}
    "
        )
    };
    let wrong = quad(&mut world, &shader("i32"));
    let reason = render(&mut world, id, None).unwrap_err().to_string();
    assert!(reason.contains("fragment output 1"), "{reason}");
    world.scene.destroy(wrong).unwrap();
    let node = quad(&mut world, &shader("u32"));
    render(&mut world, id, None).unwrap();
    assert_eq!(rows(&world.read(color).await), ["B"]);
    world.scene.destroy(node).unwrap();
    draw(&mut world, reader(data, "u32", "a.r == 1234567u"));
    assert_eq!(rows(&world.capture(1, 1).await), ["G"]);
    assert!(world.renderer.gpu().take_errors().is_empty());
}

async fn four_locations_support_component_aliases_and_reject_unknown_indices(backend: Backends) {
    let mut world = World::new(backend).await;
    let colors = [(); 4].map(|_| world.target(1, 1));
    let id = group(&mut world, &colors);
    let node = quad(
        &mut world,
        "
        alias Component = f32;
        struct Colors {
            @location(0) a: vec4f,
            @location(1) b: vec4<Component>,
            @location(2,) c: vec4f,
            @location(3) d: vec4f,
        }
        @fragment fn fs_main() -> Colors {
            return Colors(vec4f(1.,0.,0.,1.), vec4f(0.,1.,0.,1.), vec4f(0.,0.,1.,1.), vec4f(1.));
        }
    ",
    );
    render(&mut world, id, Some([0.; 4])).unwrap();
    for (color, expected) in colors.into_iter().zip(["R", "G", "B", "W"]) {
        assert_eq!(rows(&world.read(color).await), [expected]);
    }
    world.scene.destroy(node).unwrap();
    let other = quad(
        &mut world,
        "
        @fragment fn fs_main() -> @location(1) vec4f { return vec4f(1.); }
    ",
    );
    let single = group(&mut world, &[colors[0]]);
    render(&mut world, single, None).unwrap();
    assert_eq!(rows(&world.read(colors[0]).await), ["R"]);
    world.scene.destroy(other).unwrap();
    quad(
        &mut world,
        "
        const CHANNEL = 0u;
        @fragment fn fs_main() -> @location(CHANNEL) vec4f { return vec4f(1.); }
    ",
    );
    let reason = render(&mut world, id, None).unwrap_err().to_string();
    assert!(reason.contains("literal fragment locations"), "{reason}");
    world.render_to(colors[0]).unwrap();
    assert_eq!(rows(&world.read(colors[0]).await), ["W"]);
    assert!(world.renderer.gpu().take_errors().is_empty());
}

async fn bundles_and_cached_groups_switch_between_single_and_multiple_colors(backend: Backends) {
    let mut world = World::new(backend).await;
    let [a, b] = [(); 2].map(|_| world.target(14, 1));
    let id = group(&mut world, &[a, b]);
    let set = world.scene.textures.attachment_set_mut(id).unwrap();
    set.colors[1].clear_value = Some([0., 0., 1., 1.]);
    // More than the eight batches needed to record and reuse a bundle.
    for x in 0..12 {
        let n = world.rect(world.root, [x as f32, 0., 1., 1.], 0xff0000);
        if x % 2 != 0 {
            world.scene.set_blend(n, BlendMode::Add).unwrap();
        }
    }
    let cached = world.container(world.root, 12., 0.);
    world.rect(cached, [0., 0., 1., 1.], 0x00ff00);
    world
        .scene
        .set_cache(cached, Some(Default::default()))
        .unwrap();
    let filtered = world.rect(world.root, [13., 0., 1., 1.], 0xffffff);
    world.filter(filtered, [AlphaFilter::new(1.).filter()]);
    for multiple in [false, true, true, false, true, false] {
        if multiple {
            render(&mut world, id, Some([0.; 4])).unwrap();
        } else {
            world.render_to(a).unwrap();
        }
        assert!(world.renderer.stats().draw_calls >= 12);
        assert_eq!(rows(&world.read(a).await), ["RRRRRRRRRRRRGW"]);
        if multiple {
            assert_eq!(rows(&world.read(b).await), ["BBBBBBBBBBBBBB"]);
        }
    }
    assert!(world.renderer.gpu().take_errors().is_empty());
}

// GlRenderTargetColorAttachments.test.ts, PixiJS v8.24.0.
async fn changing_output_counts_preserves_the_early_and_late_draws(backend: Backends) {
    let mut world = World::new(backend).await;
    let [a, b] = [(); 2].map(|_| world.target(4, 1));
    let id = group(&mut world, &[a, b]);
    world.rect(world.root, [0., 0., 4., 1.], 0x0000ff);
    quad(
        &mut world,
        "
        struct Colors { @location(0) a: vec4f, @location(1) b: vec4f }
        @fragment fn fs_main(@builtin(position) p: vec4f) -> Colors {
            if p.x < 1. { discard; }
            return Colors(vec4f(0.,1.,0.,1.),vec4f(1.,0.,0.,1.));
        }
    ",
    );
    let rect = world.rect(world.root, [2., 0., 1., 1.], 0xffffff);
    let mask = world.rect(world.root, [2., 0., 1., 1.], 0xffffff);
    world.scene.set_mask(rect, Some(Mask::new(mask))).unwrap();
    quad(
        &mut world,
        "
        @fragment fn fs_main(@builtin(position) p: vec4f) -> @location(0) vec4f {
            if p.x < 3. { discard; }
            return vec4f(1.,0.,0.,1.);
        }
    ",
    );
    quad(
        &mut world,
        "
        @fragment fn fs_main() -> @location(2) vec4f { return vec4f(1.); }
    ",
    );
    render(&mut world, id, Some([0.; 4])).unwrap();
    assert_eq!(rows(&world.read(a).await), ["BGWR"]);
    assert_eq!(rows(&world.read(b).await), [".RRR"]);
    assert!(world.renderer.gpu().take_errors().is_empty());
}

async fn blending_preserves_integer_ids_and_reports_missing_device_support(backend: Backends) {
    use crate::integer_textures::{draw, reader};
    let mut world = World::new(backend).await;
    let color = world.target(1, 1);
    let descriptor = TextureDescriptor {
        format: TextureFormat::R32Uint,
        ..TextureDescriptor::new(1, 1)
    };
    let data = world
        .scene
        .textures
        .create_target(descriptor.clone())
        .unwrap();
    let id = group(&mut world, &[color, data]);
    let node = blended(
        &mut world,
        "
        struct Colors { @location(0) a: vec4f, @location(1) b: u32 }
        @fragment fn fs_main() -> Colors { return Colors(vec4f(0.5,0.,0.,0.5),42u); }
    ",
        BlendMode::Normal,
    );
    let result = render(&mut world, id, Some([0., 0., 1., 1.]));
    world.scene.destroy(node).unwrap();
    let gpu = world.renderer.gpu();
    let adapter = gpu.adapter();
    let independent = adapter
        .get_downlevel_capabilities()
        .flags
        .contains(wgpu::DownlevelFlags::INDEPENDENT_BLEND);
    let backend = adapter.get_info().backend;
    let support = format!("{backend:?} INDEPENDENT_BLEND={independent}");
    #[cfg(not(target_arch = "wasm32"))]
    println!("{support}");
    // The browser runner only streams the test page. Its console is captured
    // when a test fails, so include this diagnostic on successful runs too.
    #[cfg(target_arch = "wasm32")]
    if let Some(output) = web_sys::window()
        .and_then(|window| window.document())
        .and_then(|document| document.get_element_by_id("output"))
    {
        output.append_with_str_1(&format!("\n{support}\n")).unwrap();
    }
    if independent {
        result.unwrap();
        assert_near(pixel(&world.read(color).await, 0, 0), [128, 0, 128, 255], 1);
        let node = draw(&mut world, reader(data, "u32", "a.r == 42u"));
        assert_eq!(rows(&world.capture(1, 1).await), ["G"]);
        world.scene.destroy(node).unwrap();
    } else {
        let error = result.unwrap_err().to_string();
        assert!(error.contains("cannot vary blending"), "{error}");
    }
    render(&mut world, id, Some([7., 0., 0., 0.])).unwrap();
    let node = draw(&mut world, reader(data, "u32", "a.r == 7u"));
    assert_eq!(rows(&world.capture(1, 1).await), ["G"]);
    world.scene.destroy(node).unwrap();
    let msaa = [TextureDescriptor::new(1, 1), descriptor].map(|d| {
        world
            .scene
            .textures
            .create_target(TextureDescriptor {
                antialias: true,
                ..d
            })
            .unwrap()
    });
    let id = group(&mut world, &msaa);
    let error = render(&mut world, id, None).unwrap_err().to_string();
    assert!(
        error.contains("color 1") && error.contains("R32Uint"),
        "{error}"
    );
    assert!(world.renderer.gpu().take_errors().is_empty());
}

on_all_backends!(
    changing_output_counts_preserves_the_early_and_late_draws,
    blending_preserves_integer_ids_and_reports_missing_device_support,
    four_locations_support_component_aliases_and_reject_unknown_indices,
    bundles_and_cached_groups_switch_between_single_and_multiple_colors,
    float_and_integer_attachments_keep_independent_contents_and_types,
    outputs_follow_reordered_attachments_and_keep_their_samples,
    external_aliases_and_stale_attachments_fail_without_writing,
    attachment_formats_limit_the_bytes_per_sample,
    the_same_front_face_survives_rebinding_with_load,
    a_flipped_backdrop_retains_the_logical_row_order,
    flipping_a_framed_target_moves_scissors_and_filters,
    color_load_and_clear_apply_to_one_render_at_a_time,
);

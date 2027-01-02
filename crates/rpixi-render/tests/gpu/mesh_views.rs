// Includes checks from PixiJS v8.24.0 src/scene/mesh/__tests__/Mesh.test.ts
// (MIT, see THIRD_PARTY_NOTICES.md).

use std::rc::Rc;

use rpixi_core::interface::{
    AlphaMode, Buffer, BufferUsage, CompareFunction, Geometry, NodeId, Renderer, Shader,
    ShaderResource, Texture, TextureDescriptor, TextureFormat, TextureFrame, TextureShape,
    Topology, UniformGroup, UniformValue, View,
};
use rpixi_core::math::Point;
use rpixi_core::objects::{Mesh, MeshBatchMode, mesh_geometry};
use rpixi_core::shapes::Rectangle;
use rpixi_render::registry::ManualClock;
use rpixi_render::wgpu::{self, Backends};
use rpixi_render::{RendererOptions, WgpuRenderer};

use crate::harness::*;
use crate::meshes::source;
use crate::random::replace_device;
use crate::world::World;

fn add(world: &mut World, mesh: Mesh) -> NodeId {
    let node = world.scene.create_view(mesh);
    world.scene.add_child(world.root, node).unwrap();
    node
}

fn quad() -> Geometry {
    mesh_geometry(
        &[[0., 0.], [2., 0.], [0., 2.], [2., 2.]],
        &[[0., 0.], [1., 0.], [0., 1.], [1., 1.]],
        Some(&[0, 1, 2, 2, 1, 3]),
    )
}

/// Four counterexamples to PixiJS 8.24.0 Mesh.containsPoint, each checked with both drawing paths.
async fn hits_follow_the_drawn_triangles(backend: Backends) {
    let mut world = World::new(backend).await;
    let white = texture(&mut world.scene.textures, 1, &[WHITE]);
    let list = [
        [0., 0.],
        [10., 0.],
        [0., 10.],
        [30., 0.],
        [40., 0.],
        [30., 10.],
    ];
    let strip = [[0., 0.], [10., 0.], [0., 10.], [10., 10.]];
    for (topology, positions, x, y, expected) in [
        (Topology::TriangleList, &list[..], 15, 2, false),
        (Topology::TriangleStrip, &strip[..], 8, 8, true),
    ] {
        let order: Vec<_> = (0..positions.len() as u32).collect();
        for indices in [None, Some(order.as_slice())] {
            let mut geometry = mesh_geometry(positions, &vec![[0., 0.]; positions.len()], indices);
            geometry.topology = topology;
            let node = add(&mut world, Mesh::new(geometry, white));
            for mode in [MeshBatchMode::Auto, MeshBatchMode::NoBatch] {
                let mesh = world.scene.view_mut::<Mesh>(node).unwrap();
                mesh.batch_mode = mode;
                let hit = mesh.contains_point(Point::new(x as f32 + 0.5, y as f32 + 0.5));
                assert_eq!(hit, expected);
                let image = world.capture(40, 10).await;
                assert_eq!(pixel(&image, 1, 1), WHITE);
                assert_eq!(pixel(&image, x, y), if hit { WHITE } else { [0; 4] });
                assert_eq!(world.renderer.stats().elements, 1);
            }
            world.scene.destroy(node).unwrap();
        }
    }
}

async fn bad_indices_and_collapsed_faces_leave_no_pixels(backend: Backends) {
    let mut world = World::new(backend).await;
    let white = texture(&mut world.scene.textures, 1, &[WHITE]);
    let geometry = quad();
    let indices = geometry.indices.as_ref().unwrap().clone();
    let node = add(&mut world, Mesh::new(geometry, white));
    for mode in [MeshBatchMode::Auto, MeshBatchMode::NoBatch] {
        world.scene.view_mut::<Mesh>(node).unwrap().batch_mode = mode;
        for order in [[0_u32, 1, 2, 1, 2, 4], [0, 1, 0, 1, 1, 2]] {
            indices.write(0, bytemuck::bytes_of(&order)).unwrap();
            assert_eq!(rows(&world.capture(2, 2).await), ["..", ".."]);
        }
        indices
            .write(0, bytemuck::bytes_of(&[0_u32, 1, 2, 2, 1, 3]))
            .unwrap();
        assert_eq!(rows(&world.capture(2, 2).await), ["WW", "WW"]);
    }
}

async fn both_paths_follow_the_atlas_and_straight_alpha(backend: Backends) {
    let mut world = World::new(backend).await;
    // With a full green channel the readback would saturate even if straight alpha were ignored.
    let half = [0, 128, 0, 128];
    let id = texture(&mut world.scene.textures, 2, &[RED, half]);
    world
        .scene
        .textures
        .set_alpha_mode(id, AlphaMode::Straight)
        .unwrap();
    let image = Texture::from(id);
    let node = add(&mut world, Mesh::new(quad(), image.clone()));
    let right = add(&mut world, Mesh::new(quad(), image.clone()));
    world.scene.set_position(right, [2., 0.]).unwrap();
    let check = |image: &rpixi_core::interface::CapturedImage, left| {
        for y in 0..2 {
            for (x, expected) in [left, half, left, half].into_iter().enumerate() {
                assert_near(pixel(image, x as u32, y), expected, 1);
            }
        }
    };
    check(&world.capture(4, 2).await, RED);
    assert_eq!(world.renderer.stats().draw_calls, 1);
    world.scene.view_mut::<Mesh>(right).unwrap().batch_mode = MeshBatchMode::NoBatch;
    check(&world.capture(4, 2).await, RED);
    assert_eq!(world.renderer.stats().draw_calls, 2);
    image.set_frame(TextureFrame {
        frame: Some(Rectangle::new(1., 0., 1., 1.)),
        ..TextureFrame::default()
    });
    check(&world.capture(4, 2).await, half);
    world.scene.textures.destroy(id);
    assert_eq!(rows(&world.capture(4, 2).await), ["...."; 2]);
    world.scene.destroy(node).unwrap();
    world.scene.destroy(right).unwrap();
}

async fn invalid_mesh_buffers_cannot_poison_the_frame(backend: Backends) {
    let mut world = World::new(backend).await;
    let white = texture(&mut world.scene.textures, 1, &[WHITE]);
    let mut indices = quad();
    let data = indices.indices.as_ref().unwrap().read(<[u8]>::to_vec);
    indices.indices = Some(Buffer::new(BufferUsage::Vertex, data));
    let mut vertices = quad();
    let position = &mut vertices.attributes[0].buffer;
    *position = Buffer::new(BufferUsage::Index, position.read(<[u8]>::to_vec));
    let mut stride = quad();
    stride.attributes[0].stride = 4;
    for geometry in [indices, vertices, stride] {
        for mode in [MeshBatchMode::Auto, MeshBatchMode::NoBatch] {
            let mut mesh = Mesh::new(geometry.clone(), white);
            mesh.batch_mode = mode;
            add(&mut world, mesh);
        }
    }
    let node = add(&mut world, Mesh::new(quad(), white));
    world.scene.set_position(node, [2., 0.]).unwrap();
    assert_eq!(rows(&world.capture(4, 2).await), ["..WW"; 2]);
}

async fn a_stock_mesh_skips_textures_it_cannot_sample(backend: Backends) {
    let mut world = World::new(backend).await;
    let mut comparison = TextureDescriptor::new(1, 1);
    comparison.style.compare = Some(CompareFunction::Less);
    let array = TextureDescriptor {
        shape: TextureShape::D2Array { layers: 2 },
        ..TextureDescriptor::new(1, 1)
    };
    let mut sources = vec![(array, vec![255; 8]), (comparison, vec![255; 4])];
    let features = world
        .renderer
        .gpu()
        .format_features(wgpu::TextureFormat::R32Float);
    if !features
        .flags
        .contains(wgpu::TextureFormatFeatureFlags::FILTERABLE)
    {
        let float = TextureDescriptor {
            format: TextureFormat::R32Float,
            ..TextureDescriptor::new(1, 1)
        };
        sources.push((float, 1.0_f32.to_ne_bytes().to_vec()));
    }
    for (descriptor, pixels) in sources {
        let id = world.scene.textures.create(descriptor, pixels).unwrap();
        for mode in [MeshBatchMode::Auto, MeshBatchMode::NoBatch] {
            let mut mesh = Mesh::new(quad(), id);
            mesh.batch_mode = mode;
            add(&mut world, mesh);
        }
    }
    let green = texture(&mut world.scene.textures, 1, &[GREEN]);
    let mut good = Mesh::new(quad(), green);
    good.batch_mode = MeshBatchMode::NoBatch;
    let node = add(&mut world, good);
    world.scene.set_position(node, [2., 0.]).unwrap();
    assert_eq!(rows(&world.capture(4, 2).await), ["..GG"; 2]);
}

async fn mesh_shaders_share_geometry_and_follow_their_group(backend: Backends) {
    let clock = ManualClock::default();
    let mut world = World::with(RendererOptions {
        clock: Rc::new(clock.clone()),
        max_idle_ms: None,
        ..options(backend)
    })
    .await;
    let shader=source("
        @group(2) @binding(0) var<uniform> color:vec4f;
        @vertex
        fn vs_main(@location(0) aPosition:vec2f)->@builtin(position) vec4f {
            let v=globalUniforms.uProjectionMatrix * localUniforms.uTransformMatrix * vec3f(aPosition,1.0);
            return vec4f(v.xy,0.0,1.0);
        }
        @fragment
        fn fs_main()->@location(0) vec4f { return localUniforms.uColor * color; }
    ");
    let tint = UniformGroup::new([("color", UniformValue::from([1.; 4]))]);
    let shader = Shader::new(shader).with("color", ShaderResource::Uniforms(tint.clone()));
    let geometry = quad();
    let weak = geometry.attributes[0].buffer.downgrade();
    let group = world.container(world.root, 1., 0.);
    world.scene.set_render_group(group, true).unwrap();
    world.scene.set_tint(group, [255, 255, 0]).unwrap();
    let first = world
        .scene
        .create_view(Mesh::with_shader(geometry.clone(), shader.clone()));
    world.scene.add_child(group, first).unwrap();
    let second = add(&mut world, Mesh::with_shader(geometry, shader));
    world.scene.set_position(second, [3., 0.]).unwrap();
    tint.set("color", [1., 0., 1., 1.]).unwrap();
    world.scene.set_tint(second, [0, 0, 255]).unwrap();
    assert_eq!(rows(&world.capture(5, 2).await), [".RRBB"; 2]);
    tint.set("color", [0., 1., 1., 1.]).unwrap();
    assert_eq!(rows(&world.capture(5, 2).await), [".GGBB"; 2]);
    replace_device(&mut world, 2).await;
    assert_eq!(rows(&world.capture(5, 2).await), [".GGBB"; 2]);
    world.scene.destroy(first).unwrap();
    assert!(weak.is_alive());
    assert_eq!(rows(&world.capture(5, 2).await), ["...BB"; 2]);
    let live = world.renderer.stats().live_buffers;
    world.scene.destroy(second).unwrap();
    clock.advance(31_000.0);
    assert_eq!(rows(&world.capture(5, 2).await), ["....."; 2]);
    assert!(!weak.is_alive());
    // The shader uses aPosition and indices, but not the aUV attribute.
    assert!(world.renderer.stats().live_buffers + 2 <= live);
}

async fn a_surviving_batch_releases_destroyed_mesh_geometry(backend: Backends) {
    let mut world = World::new(backend).await;
    let image = texture(&mut world.scene.textures, 1, &[WHITE]);
    let retained = add(&mut world, Mesh::new(quad(), image));
    world.scene.set_position(retained, [2., 0.]).unwrap();
    world.scene.set_tint(retained, [0, 255, 0]).unwrap();
    assert_eq!(rows(&world.capture(4, 2).await), ["..GG"; 2]);
    let live = world.renderer.stats().live_buffers;
    for _ in 0..3 {
        let mut mesh = Mesh::new(quad(), image);
        mesh.batch_mode = MeshBatchMode::Batch;
        let positions = mesh.geometry.attributes[0].buffer.downgrade();
        let indices = mesh.geometry.indices.as_ref().unwrap().downgrade();
        let node = add(&mut world, mesh);
        assert_eq!(rows(&world.capture(4, 2).await), ["WWGG"; 2]);
        assert_eq!(world.renderer.stats().draw_calls, 1);
        assert!(positions.is_alive() && indices.is_alive());
        world.scene.destroy(node).unwrap();
        assert_eq!(rows(&world.capture(4, 2).await), ["..GG"; 2]);
        assert!(!positions.is_alive() && !indices.is_alive());
        // The shared batch stays allocated, no buffer belongs to the removed mesh.
        assert_eq!(world.renderer.stats().live_buffers, live);
        assert!(world.scene.textures.contains(image));
    }
    assert!(world.renderer.gpu().take_errors().is_empty());
}

async fn a_fresh_renderer_draws_an_unbatched_mesh_after_the_first_is_destroyed(backend: Backends) {
    let mut world = World::new(backend).await;
    let white = texture(&mut world.scene.textures, 1, &[WHITE]);
    let mut mesh = Mesh::new(quad(), white);
    mesh.batch_mode = MeshBatchMode::NoBatch;
    let node = add(&mut world, mesh);
    world.scene.set_tint(node, [255, 0, 0]).unwrap();
    assert_eq!(rows(&world.capture(2, 2).await), ["RR"; 2]);
    let clock = ManualClock::default();
    let second = WgpuRenderer::new(RendererOptions {
        clock: Rc::new(clock.clone()),
        max_idle_ms: None,
        ..options(backend)
    })
    .await
    .unwrap();
    world.renderer.destroy();
    world.renderer = second;
    assert_eq!(rows(&world.capture(2, 2).await), ["RR"; 2]);
    let live = world.renderer.stats().live_buffers;
    world.scene.destroy(node).unwrap();
    clock.advance(31_000.0);
    assert_eq!(rows(&world.capture(2, 2).await), [".."; 2]);
    assert!(world.renderer.stats().live_buffers + 3 <= live);
}

// Ported from PixiJS v8.24.0 src/scene/__tests__/roundPixels.test.ts.
async fn mesh_corners_round_for_the_node_or_the_entire_renderer(backend: Backends) {
    let mut capture = image(4, 4);
    capture.antialias = true;
    for forced in [false, true] {
        let mut world = World::with(RendererOptions {
            round_pixels: forced,
            ..options(backend)
        })
        .await;
        let white = texture(&mut world.scene.textures, 1, &[WHITE]);
        let node = add(&mut world, Mesh::new(quad(), white));
        world.scene.set_position(node, [0.45, 0.]).unwrap();
        for batch in [
            MeshBatchMode::Auto,
            MeshBatchMode::NoBatch,
            MeshBatchMode::Auto,
        ] {
            world.scene.view_mut::<Mesh>(node).unwrap().batch_mode = batch;
            for round in [false, true, false] {
                world.scene.set_round_pixels(node, round).unwrap();
                let image = world.capture_with(&capture).await;
                let left = pixel(&image, 0, 1)[3];
                let right = pixel(&image, 2, 1)[3];
                if round || forced {
                    assert_eq!((left, right), (255, 0), "{batch:?}");
                } else {
                    assert!(
                        (1..255).contains(&left) && (1..255).contains(&right),
                        "{batch:?} {left} {right}"
                    );
                }
            }
        }
        assert!(world.renderer.gpu().take_errors().is_empty());
    }
}

// Seven PipelineSystem cache cases from PixiJS v8.24.0
// src/rendering/renderers/gpu/pipeline/__tests__/PipelineSystem.test.ts.
// Draw a base mesh and six variants, changing one part of the key each time.
async fn a_mesh_pipeline_distinguishes_each_draw_setting(backend: Backends) {
    use rpixi_core::interface::{BlendMode, ShaderOverrides, ShaderSource};
    let mut world = World::new(backend).await;
    world.rect(world.root, [0., 0., 4., 4.], 0x0000ff);
    let code = "
        override green: f32 = 0.;
        struct Input { @location(0) aPosition:vec2f }
        alias Position = Input;
        @vertex fn vs_main(p:Position) -> @builtin(position) vec4f {
            return vec4f(p.aPosition,0.,1.);
        }
        @fragment fn fs_main() -> @location(0) vec4f {
            return vec4f(1. - green, green, 0., 1.);
        }
    ";
    let base = ShaderSource::new("base", code);
    let half = ShaderSource::new("half", code.replace("1. - green", "0.5 - green"));
    for case in [0, 1, 2, 3, 4, 5, 6, 0, 6, 5, 4, 3, 2, 1, 0] {
        let mut positions = [[-1., -1.], [1., -1.], [-1., 1.], [1., 1.]];
        let mut order = vec![0, 1, 2, 2, 3, 1]; // opposite winding on the two halves
        if case == 5 {
            positions = [[-1., 0.25], [1., 0.25], [-1., -0.25], [1., -0.25]];
            order = vec![0, 1, 2, 3];
        }
        let mut geometry = mesh_geometry(&positions, &[[0.; 2]; 4], Some(&order));
        if case == 1 {
            let padded = positions.map(|[x, y]| [x, y, 0., 0.]);
            geometry.attributes[0].buffer =
                Buffer::new(BufferUsage::Vertex, bytemuck::cast_slice(&padded).to_vec());
            geometry.attributes[0].stride = 16;
        }
        if case == 5 {
            geometry.topology = Topology::LineList;
        }
        let shader = Shader::new(if case == 2 {
            half.clone()
        } else {
            base.clone()
        });
        let mut mesh = Mesh::with_shader(geometry, shader);
        match case {
            3 => mesh.state.blend = BlendMode::Add,
            4 => mesh.state.culling = true,
            6 => mesh.shader.as_mut().unwrap().overrides = ShaderOverrides::new([("green", 1.)]),
            _ => {}
        }
        let node = add(&mut world, mesh);
        let image = world.capture(4, 4).await;
        match case {
            2 => assert_near(pixel(&image, 1, 1), [128, 0, 0, 255], 1),
            3 => assert_eq!(pixel(&image, 1, 1), [255, 0, 255, 255]),
            4 => {
                let corners = [pixel(&image, 0, 3), pixel(&image, 3, 0)];
                assert!(
                    corners.contains(&RED) && corners.contains(&BLUE),
                    "{corners:?}"
                );
            }
            5 => assert_eq!(rows(&image), ["BBBB", "RRRR", "RRRR", "BBBB"]),
            6 => assert_eq!(rows(&image), ["GGGG"; 4]),
            _ => assert_eq!(rows(&image), ["RRRR"; 4]),
        }
        world.scene.destroy(node).unwrap();
    }
    assert!(world.renderer.gpu().take_errors().is_empty());
}

on_all_backends!(
    a_surviving_batch_releases_destroyed_mesh_geometry,
    a_mesh_pipeline_distinguishes_each_draw_setting,
    mesh_corners_round_for_the_node_or_the_entire_renderer,
    hits_follow_the_drawn_triangles,
    bad_indices_and_collapsed_faces_leave_no_pixels,
    both_paths_follow_the_atlas_and_straight_alpha,
    invalid_mesh_buffers_cannot_poison_the_frame,
    a_stock_mesh_skips_textures_it_cannot_sample,
    mesh_shaders_share_geometry_and_follow_their_group,
    a_fresh_renderer_draws_an_unbatched_mesh_after_the_first_is_destroyed,
);

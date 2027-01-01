// Ported from PixiJS v8.24.0 src/rendering/renderers/shared/texture/__tests__/TextureView.test.ts
// and gpu/texture/__tests__/GpuTextureSystem.test.ts (MIT, see THIRD_PARTY_NOTICES.md).

use rpixi_core::interface::{
    NodeId, Shader, ShaderResource, ShaderSource, TextureAspect, TextureDescriptor, TextureFormat,
    TextureId, TextureShape, TextureViewDescriptor as View, TextureViewDimension as Dimension,
};
use rpixi_core::objects::{Mesh, mesh_geometry};
use rpixi_render::wgpu::{self, Backends, DownlevelFlags};

use crate::harness::*;
use crate::random::replace_device;
use crate::texture_views::show_resource;
use crate::world::World;

fn sample(world: &mut World, id: TextureId, view: View) -> NodeId {
    show_resource(
        world,
        ShaderResource::TextureView { id, view },
        "2d",
        "return textureSampleLevel(uSource, uSourceSampler, vec2f(0.5), 0.0);",
    )
}

async fn the_selected_level_is_level_zero_of_the_view(backend: Backends) {
    let mut world = World::new(backend).await;
    let descriptor = TextureDescriptor {
        mip_level_count: 3,
        style: NEAREST,
        ..TextureDescriptor::new(4, 4)
    };
    let levels = vec![
        [RED; 16].as_flattened().to_vec(),
        [GREEN; 4].as_flattened().to_vec(),
        BLUE.to_vec(),
    ];
    let id = world
        .scene
        .textures
        .create_with_mipmaps(descriptor, levels)
        .unwrap();
    for (level, expected) in [(1, "G"), (0, "R"), (2, "B"), (1, "G")] {
        let view = View {
            base_mip_level: level,
            mip_level_count: Some(1),
            ..View::default()
        };
        let mesh = sample(&mut world, id, view);
        assert_eq!(rows(&world.capture(1, 1).await), [expected]);
        world.scene.destroy(mesh).unwrap();
    }
}

async fn views_follow_reallocations_and_device_loss_but_reject_deleted_sources(backend: Backends) {
    let mut world = World::new(backend).await;
    let id = texture(&mut world.scene.textures, 1, &[RED]);
    let mesh = sample(&mut world, id, View::default());
    assert_eq!(rows(&world.capture(1, 1).await), ["R"]);
    world
        .scene
        .textures
        .replace(id, 2, 2, [GREEN; 4].as_flattened().to_vec())
        .unwrap();
    assert_eq!(rows(&world.capture(1, 1).await), ["G"]);
    world.scene.textures.unload(id).unwrap();
    assert_eq!(rows(&world.capture(1, 1).await), ["G"]);
    world
        .scene
        .textures
        .replace(id, 1, 1, BLUE.to_vec())
        .unwrap();
    replace_device(&mut world, 2).await;
    assert_eq!(rows(&world.capture(1, 1).await), ["B"]);
    world.scene.textures.destroy(id);
    let dest = world.target(1, 1);
    let reason = world.render_to(dest).unwrap_err().to_string();
    assert!(reason.contains("destroyed"), "{reason}");
    world.scene.destroy(mesh).unwrap();
    assert_eq!(rows(&world.capture(1, 1).await), ["."]);
}

async fn srgb_views_decode_the_stored_sample_when_enabled(backend: Backends) {
    let mut world = World::new(backend).await;
    let id = texture(&mut world.scene.textures, 1, &[[128, 128, 128, 255]]);
    let flags = world
        .renderer
        .gpu()
        .adapter()
        .get_downlevel_capabilities()
        .flags;
    let mesh = sample(
        &mut world,
        id,
        View {
            format: Some(TextureFormat::Rgba8UnormSrgb),
            ..View::default()
        },
    );
    if flags.contains(DownlevelFlags::VIEW_FORMATS) {
        assert_near(
            pixel(&world.capture(1, 1).await, 0, 0),
            [55, 55, 55, 255],
            1,
        );
    } else {
        let dest = world.target(1, 1);
        let reason = world.render_to(dest).unwrap_err().to_string();
        assert!(reason.contains("cannot view"), "{reason}");
    }
    world.scene.destroy(mesh).unwrap();
    sample(&mut world, id, View::default());
    assert_near(
        pixel(&world.capture(1, 1).await, 0, 0),
        [128, 128, 128, 255],
        0,
    );
    assert!(world.renderer.gpu().take_errors().is_empty());
}

async fn array_faces_obey_device_restrictions(backend: Backends) {
    let mut world = World::new(backend).await;
    let descriptor = TextureDescriptor {
        shape: TextureShape::D2Array { layers: 2 },
        ..TextureDescriptor::new(1, 1)
    };
    let id = world
        .scene
        .textures
        .create(descriptor, [RED, GREEN].as_flattened().to_vec())
        .unwrap();
    let flags = world
        .renderer
        .gpu()
        .adapter()
        .get_downlevel_capabilities()
        .flags;
    for (layer, expected) in [(1, "G"), (0, "R")] {
        let mesh = sample(
            &mut world,
            id,
            View {
                dimension: Some(Dimension::D2),
                base_array_layer: layer,
                ..View::default()
            },
        );
        if flags.contains(DownlevelFlags::ARBITRARY_BINDING_VIEW_DIMENSIONS) {
            assert_eq!(rows(&world.capture(1, 1).await), [expected]);
        } else {
            let dest = world.target(1, 1);
            let reason = world.render_to(dest).unwrap_err().to_string();
            assert!(reason.contains("cannot bind"), "{reason}");
        }
        world.scene.destroy(mesh).unwrap();
    }
    assert!(world.renderer.gpu().take_errors().is_empty());
}

async fn impossible_views_fail_before_the_bind_group(backend: Backends) {
    let mut world = World::new(backend).await;
    let id = texture(&mut world.scene.textures, 1, &[WHITE]);
    let target = world.target(1, 1);
    for view in [
        View {
            base_mip_level: 1,
            ..View::default()
        },
        View {
            array_layer_count: Some(u32::MAX),
            ..View::default()
        },
        View {
            aspect: TextureAspect::DepthOnly,
            ..View::default()
        },
        View {
            format: Some(TextureFormat::Rgba8Uint),
            ..View::default()
        },
        View {
            dimension: Some(Dimension::D3),
            ..View::default()
        },
    ] {
        let mesh = sample(&mut world, id, view);
        let reason = world.render_to(target).unwrap_err().to_string();
        assert!(reason.contains("texture view `uSource`"), "{reason}");
        world.scene.destroy(mesh).unwrap();
    }
    sample(&mut world, id, View::default());
    assert_eq!(rows(&world.capture(1, 1).await), ["W"]);
    assert!(world.renderer.gpu().take_errors().is_empty());
}

fn quad(world: &mut World, shader: Shader) -> NodeId {
    let geometry = mesh_geometry(
        &[[-1., -1.], [1., -1.], [1., 1.], [-1., 1.]],
        &[[0.; 2]; 4],
        Some(&[0, 1, 2, 0, 2, 3]),
    );
    let node = world.scene.create_view(Mesh::with_shader(geometry, shader));
    world.scene.add_child(world.root, node).unwrap();
    node
}

async fn stencil_sampling_needs_a_selectable_aspect(backend: Backends) {
    let mut world = World::new(backend).await;
    let id = world.target(1, 1);
    let texture = world
        .renderer
        .gpu()
        .device()
        .create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d::default(),
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            texture_binding_view_dimension: None,
            format: wgpu::TextureFormat::Depth24PlusStencil8,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
    world
        .renderer
        .bind_texture(&world.scene.textures, id, texture);
    let view = View {
        aspect: TextureAspect::StencilOnly,
        ..View::default()
    };
    let code = ShaderSource::new(
        "stencil view",
        "
        @group(0) @binding(0) var image: texture_2d<u32>;
        @vertex fn vs_main(@location(0) aPosition: vec2f) -> @builtin(position) vec4f {
            return vec4f(aPosition, 0.0, 1.0);
        }
        @fragment fn fs_main() -> @location(0) vec4f {
            let value = textureLoad(image, vec2i(0), 0).r;
            return vec4f(1.0, f32(value), 0.0, 1.0);
        }
    ",
    );
    let shader = Shader::new(code).with("image", ShaderResource::TextureView { id, view });
    quad(&mut world, shader);
    if backend == Backends::GL {
        let target = world.target(1, 1);
        let reason = world.render_to(target).unwrap_err().to_string();
        assert!(reason.contains("stencil aspect"), "{reason}");
    } else {
        assert_eq!(rows(&world.capture(1, 1).await), ["R"]);
    }
    assert!(world.renderer.gpu().take_errors().is_empty());
}

async fn shared_mip_ranges_are_checked_across_groups_and_external_aliases(backend: Backends) {
    let mut world = World::new(backend).await;
    let descriptor = TextureDescriptor {
        mip_level_count: 2,
        style: NEAREST,
        ..TextureDescriptor::new(2, 2)
    };
    let library = &mut world.scene.textures;
    let levels = vec![[RED; 4].as_flattened().to_vec(), GREEN.to_vec()];
    let source = library
        .create_with_mipmaps(descriptor.clone(), levels)
        .unwrap();
    let external = world.renderer.texture(library, source).unwrap();
    let alias = library.create_target(descriptor).unwrap();
    world.renderer.bind_texture(library, alias, external);
    let target = world.target(1, 1);
    let code = ShaderSource::new(
        "two views",
        "
        @group(0) @binding(0) var first: texture_2d<f32>;
        @group(1) @binding(0) var second: texture_2d<f32>;
        @vertex fn vs_main(@location(0) aPosition: vec2f) -> @builtin(position) vec4f {
            return vec4f(aPosition, 0.0, 1.0);
        }
        @fragment fn fs_main() -> @location(0) vec4f {
            let a = textureLoad(first, vec2i(0), 0);
            let b = textureLoad(second, vec2i(0), 0);
            return vec4f(a.r, b.g, 0.0, 1.0);
        }
    ",
    );
    for other in [source, alias] {
        for (base, count) in [(0, Some(1)), (1, None), (0, Some(2))] {
            let view = View {
                base_mip_level: base,
                mip_level_count: count,
                ..View::default()
            };
            let shader = Shader::new(code.clone())
                .with("first", ShaderResource::Texture(source))
                .with("second", ShaderResource::TextureView { id: other, view });
            let node = quad(&mut world, shader);
            if backend == Backends::GL && count != Some(2) {
                let reason = world.render_to(target).unwrap_err().to_string();
                assert!(reason.contains("two mip ranges"), "{reason}");
            } else {
                let expected = if base == 1 { [255, 255, 0, 255] } else { RED };
                assert_eq!(pixel(&world.capture(1, 1).await, 0, 0), expected);
            }
            world.scene.destroy(node).unwrap();
        }
    }
    assert!(world.renderer.gpu().take_errors().is_empty());
}

on_all_backends!(
    stencil_sampling_needs_a_selectable_aspect,
    shared_mip_ranges_are_checked_across_groups_and_external_aliases,
    the_selected_level_is_level_zero_of_the_view,
    views_follow_reallocations_and_device_loss_but_reject_deleted_sources,
    srgb_views_decode_the_stored_sample_when_enabled,
    array_faces_obey_device_restrictions,
    impossible_views_fail_before_the_bind_group,
);

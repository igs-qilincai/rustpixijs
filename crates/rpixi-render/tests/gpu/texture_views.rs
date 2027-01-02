//! Layers and faces whose binding dimension cannot be inferred from the layer count.

use rpixi_core::interface::{
    AlphaMode, Filter, FilterProgram, NodeId, Payload, PipeId, RenderError, RenderOptions,
    RenderTarget, Renderer, Shader, ShaderResource, ShaderSource, TextureDescriptor, TextureFormat,
    TextureId, TextureRegion, TextureShape,
};
use rpixi_core::objects::{Mesh, mesh_geometry};
use rpixi_render::registry::{FilterPass, FilterPipe, PipeContext};
use rpixi_render::wgpu::{self, Backends};

use crate::harness::*;
use crate::random::{Drawing, replace_device};
use crate::world::World;

fn show(world: &mut World, id: TextureId, kind: &str, sample: &str) -> NodeId {
    show_resource(world, ShaderResource::Texture(id), kind, sample)
}

pub(super) fn show_resource(
    world: &mut World,
    resource: ShaderResource,
    kind: &str,
    sample: &str,
) -> NodeId {
    let code = format!(
        "
        @group(0) @binding(0) var uSource: texture_{kind}<f32>;
        @group(0) @binding(1) var uSourceSampler: sampler;
        @vertex fn vs_main(@location(0) aPosition: vec2f) -> @builtin(position) vec4f {{
            return vec4f(aPosition, 0.0, 1.0);
        }}
        @fragment fn fs_main(@builtin(position) pos: vec4f) -> @location(0) vec4f {{
            {sample}
        }}
    "
    );
    let shader = Shader::new(ShaderSource::new("sample a view", code)).with("uSource", resource);
    let geometry = mesh_geometry(
        &[[-1., -1.], [1., -1.], [1., 1.], [-1., 1.]],
        &[[0.; 2]; 4],
        Some(&[0, 1, 2, 0, 2, 3]),
    );
    let node = world.scene.create_view(Mesh::with_shader(geometry, shader));
    world.scene.add_child(world.root, node).unwrap();
    node
}

fn clear(
    world: &mut World,
    id: TextureId,
    mip_level: u32,
    layer: u32,
    color: [f32; 4],
) -> Result<(), rpixi_core::interface::RenderError> {
    let options = RenderOptions {
        target: RenderTarget::Texture {
            id,
            mip_level,
            layer,
            frame: None,
        },
        clear: Some(color),
        transform: None,
    };
    let (renderer, mut frame) = world.parts();
    renderer.render(&mut frame, &options)
}

async fn binding_dimension_distinguishes_arrays_and_cubes(backend: Backends) {
    check_dimensions(backend, false).await;
}

async fn mipmaps_preserve_the_binding_dimension(backend: Backends) {
    check_dimensions(backend, true).await;
}

async fn check_dimensions(backend: Backends, generated: bool) {
    let mut world = World::new(backend).await;
    for shape in [
        TextureShape::D2Array { layers: 1 },
        TextureShape::D2Array { layers: 6 },
        TextureShape::Cube,
    ] {
        let descriptor = TextureDescriptor {
            shape,
            mip_level_count: if generated { 2 } else { 1 },
            generate_mipmaps: generated,
            ..TextureDescriptor::new(2, 2)
        };
        let id = world.scene.textures.create_target(descriptor).unwrap();
        clear(&mut world, id, 0, 0, [1., 0., 0., 1.]).unwrap();
        assert_eq!(world.renderer.stats().texture_uploads, 0, "{shape:?}");
        if shape.layers(0) > 1 {
            clear(&mut world, id, 0, 5, [0., 1., 0., 1.]).unwrap();
        }
        let mesh = match shape {
            TextureShape::Cube => show(
                &mut world,
                id,
                "cube",
                "
                let direction = select(vec3f(1.0, 0.0, 0.0), vec3f(0.0, 0.0, -1.0), pos.x > 1.0);
                return textureSampleLevel(uSource, uSourceSampler, direction, 1.0);
            ",
            ),
            _ => show(
                &mut world,
                id,
                "2d_array",
                "
                let layer = select(0, i32(textureNumLayers(uSource)) - 1, pos.x > 1.0);
                return textureSampleLevel(uSource, uSourceSampler, vec2f(0.5), layer, 1.0);
            ",
            ),
        };
        let expected = if shape.layers(0) == 1 { "RR" } else { "RG" };
        assert_eq!(rows(&world.capture(2, 1).await), [expected], "{shape:?}");
        world.scene.destroy(mesh).unwrap();
        if shape == TextureShape::Cube {
            let library = &mut world.scene.textures;
            let texture = world.renderer.texture(library, id).unwrap();
            if texture.texture_binding_view_dimension() == Some(wgpu::TextureViewDimension::Cube) {
                let array = library
                    .create_target(TextureDescriptor {
                        shape: TextureShape::D2Array { layers: 6 },
                        ..TextureDescriptor::new(2, 2)
                    })
                    .unwrap();
                world.renderer.bind_texture(library, array, texture);
                assert!(world.renderer.texture(library, array).is_none());
                world.renderer.unbind_texture(library, array);
            }
        }
        world.scene.textures.destroy(id);
    }
    assert!(world.renderer.gpu().take_errors().is_empty());
}

// Ported from PixiJS v8.24.0 src/rendering/renderers/__tests__/RenderTargetSystem.test.ts
// and gpu/texture/__tests__/GpuTextureSystem.test.ts (MIT, see THIRD_PARTY_NOTICES.md).
async fn slice_indices_shrink_with_the_mip_level(backend: Backends) {
    let mut world = World::new(backend).await;
    let id = world
        .scene
        .textures
        .create_target(TextureDescriptor {
            shape: TextureShape::D3 { depth: 5 },
            mip_level_count: 3,
            style: NEAREST,
            ..TextureDescriptor::new(4, 4)
        })
        .unwrap();
    clear(&mut world, id, 1, 0, [1., 0., 0., 1.]).unwrap();
    clear(&mut world, id, 1, 1, [0., 1., 0., 1.]).unwrap();
    clear(&mut world, id, 2, 0, [0., 0., 1., 1.]).unwrap();
    clear(&mut world, id, 0, 4, [1., 1., 1., 1.]).unwrap();
    for (mip, slice) in [(0, 5), (1, 2), (2, 1), (3, 0), (0, u32::MAX)] {
        assert!(matches!(
            clear(&mut world, id, mip, slice, [0.; 4]),
            Err(RenderError::Target(_))
        ));
    }
    show(
        &mut world,
        id,
        "3d",
        "
        let x = i32(pos.x);
        let mip = select(select(1, 2, x == 2), 0, x == 3);
        let slice = select(select(x, 0, x == 2), 4, x == 3);
        return textureLoad(uSource, vec3i(0, 0, slice), mip);
    ",
    );
    assert_eq!(rows(&world.capture(4, 1).await), ["RGBW"]);
}

async fn volume_mips_average_the_full_voxel_and_skip_odd_edges(backend: Backends) {
    let mut world = World::new(backend).await;
    let descriptor = TextureDescriptor {
        shape: TextureShape::D3 { depth: 5 },
        mip_level_count: 3,
        generate_mipmaps: true,
        style: NEAREST,
        ..TextureDescriptor::new(3, 3)
    };
    let pixels = (0..45)
        .flat_map(|i| {
            if i % 3 == 2 || i % 9 >= 6 || i >= 36 {
                BLUE
            } else if i < 18 {
                RED
            } else {
                GREEN
            }
        })
        .collect();
    let id = world.scene.textures.create(descriptor, pixels).unwrap();
    show(
        &mut world,
        id,
        "3d",
        "
        let x = i32(pos.x);
        return textureLoad(uSource, vec3i(0, 0, x % 2), select(1, 2, x == 2));
    ",
    );
    let image = world.capture(3, 1).await;
    assert_near(pixel(&image, 0, 0), RED, 1);
    assert_near(pixel(&image, 1, 0), GREEN, 1);
    assert_near(pixel(&image, 2, 0), [128, 128, 0, 255], 1);
    world
        .scene
        .textures
        .write_texels(id, 0, 0..9, [BLUE; 9].as_flattened())
        .unwrap();
    for reopen in [false, true] {
        if reopen {
            replace_device(&mut world, 2).await;
        }
        let image = world.capture(3, 1).await;
        assert_near(pixel(&image, 0, 0), [128, 0, 128, 255], 1);
        assert_near(pixel(&image, 1, 0), GREEN, 1);
        assert_near(pixel(&image, 2, 0), [64, 128, 64, 255], 1);
    }
}

async fn half_float_volume_uses_the_entire_depth_chain(backend: Backends) {
    let mut world = World::new(backend).await;
    let format = wgpu::TextureFormat::Rgba16Float;
    let supported = world
        .renderer
        .gpu()
        .format_features(format)
        .allowed_usages
        .contains(wgpu::TextureUsages::RENDER_ATTACHMENT);
    let descriptor = TextureDescriptor {
        shape: TextureShape::D3 { depth: 8 },
        mip_level_count: 4,
        generate_mipmaps: true,
        format: TextureFormat::Rgba16Float,
        style: NEAREST,
        ..TextureDescriptor::new(1, 1)
    };
    let pixels = [0u16, 0x3c00, 0, 0x3c00].repeat(8);
    let id = world
        .scene
        .textures
        .create(descriptor, bytemuck::cast_slice(&pixels).to_vec())
        .unwrap();
    if supported {
        show(
            &mut world,
            id,
            "3d",
            "return textureLoad(uSource, vec3i(0), 3);",
        );
        assert_eq!(rows(&world.capture(1, 1).await), ["G"]);
    } else {
        assert!(world.renderer.texture(&world.scene.textures, id).is_none());
    }
}

async fn volumes_require_filtering_before_allocating_a_mip_chain(backend: Backends) {
    let mut settings = options(backend);
    settings.gpu.disabled_features |= wgpu::Features::FLOAT32_FILTERABLE;
    let mut world = World::with(settings).await;
    let descriptor = TextureDescriptor {
        shape: TextureShape::D3 { depth: 2 },
        mip_level_count: 2,
        generate_mipmaps: true,
        format: TextureFormat::Rgba32Float,
        ..TextureDescriptor::new(2, 2)
    };
    let library = &mut world.scene.textures;
    let impossible = library.create_target(descriptor).unwrap();
    assert!(world.renderer.texture(library, impossible).is_none());
    assert!(world.renderer.gpu().take_errors().is_empty());
}

async fn failed_reads_finish_their_mipmaps_before_release(backend: Backends) {
    let mut world = World::new(backend).await;
    let descriptor = TextureDescriptor {
        mip_level_count: 2,
        generate_mipmaps: true,
        ..TextureDescriptor::new(2, 2)
    };
    let library = &mut world.scene.textures;
    let id = library
        .create(descriptor, [GREEN; 4].as_flattened().to_vec())
        .unwrap();
    let valid = TextureRegion {
        mip_level: 1,
        width: 1,
        height: 1,
        ..TextureRegion::default()
    };
    let invalid = TextureRegion { width: 2, ..valid };
    let renderer = &mut world.renderer;
    for unload in [false, true] {
        library.unload(id).unwrap();
        let error = renderer
            .read_texture(library, id, Some(invalid), TIMEOUT)
            .await
            .unwrap_err();
        assert!(matches!(error, RenderError::Size { .. }));
        // The next read either reuses the generated level or uploads a fresh copy.
        if unload {
            library.unload(id).unwrap();
        }
        let image = renderer
            .read_texture(library, id, Some(valid), TIMEOUT)
            .await
            .unwrap();
        assert_eq!(rows(&image), ["G"]);
        assert!(renderer.gpu().take_errors().is_empty());
    }
    library.unload(id).unwrap();
    let _ = renderer
        .read_texture(library, id, Some(invalid), TIMEOUT)
        .await
        .unwrap_err();
    let reopening = renderer.start_reopening();
    let error = renderer
        .read_texture(library, id, Some(valid), TIMEOUT)
        .await
        .unwrap_err();
    assert!(matches!(
        error,
        RenderError::Destroyed | RenderError::Lost(_)
    ));
    renderer
        .finish_reopening(reopening.open(None).await.unwrap())
        .unwrap();
    let image = renderer
        .read_texture(library, id, Some(valid), TIMEOUT)
        .await
        .unwrap();
    assert_eq!(rows(&image), ["G"]);
    assert!(renderer.gpu().take_errors().is_empty());
}

// Calling FilterPass::begin directly tests the attachment selected by a custom filter, even
// when the renderer can merge normal shader filters into the next pass.
struct VolumeFilter(Shader);

impl FilterPipe for VolumeFilter {
    fn apply(
        &mut self,
        ctx: &mut PipeContext<'_>,
        encoder: &mut wgpu::CommandEncoder,
        pass: &FilterPass<'_>,
    ) -> Result<(), RenderError> {
        assert_eq!(
            pass.depth_slice,
            *pass.parameters.get::<Option<u32>>().unwrap()
        );
        ctx.draw_filter(encoder, pass, &self.0, pass.filter.blend, &[])?;
        if pass.depth_slice.is_some() {
            drop(pass.begin(encoder));
        }
        Ok(())
    }
    fn reset(&mut self) {}
}

async fn filter_intermediates_are_2d_and_only_the_last_pass_selects_a_slice(backend: Backends) {
    let mut world = World::new(backend).await;
    let id = world
        .scene
        .textures
        .create_target(TextureDescriptor {
            shape: TextureShape::D3 { depth: 2 },
            ..TextureDescriptor::new(4, 4)
        })
        .unwrap();
    let pipe = PipeId("volume output");
    let shader = rpixi_render::filter::fragment_source(
        "identity",
        "
        @fragment fn mainFragment(@location(0) uv: vec2f) -> @location(0) vec4f {
            return textureSample(uTexture, uSampler, uv);
        }",
    );
    world
        .renderer
        .extensions()
        .add_filter(pipe, VolumeFilter(Shader::new(shader)));
    let filter = |slice: Option<u32>| {
        Filter::new(FilterProgram::Pipe {
            pipe,
            parameters: Payload::new(slice),
        })
    };
    for (slice, color) in [(0, 0xff0000), (1, 0x00ff00)] {
        let node = world.rect(world.root, [0., 0., 4., 4.], color);
        world.filter(node, [filter(None), filter(Some(slice))]);
        clear(&mut world, id, 0, slice, [0.; 4]).unwrap();
        world.scene.destroy(node).unwrap();
    }
    show(
        &mut world,
        id,
        "3d",
        "return textureLoad(uSource, vec3i(2, 2, i32(pos.x)), 0);",
    );
    assert_eq!(rows(&world.capture(2, 1).await), ["RG"]);
}

async fn msaa_restores_the_bound_face_of_an_external_texture(backend: Backends) {
    let mut world = World::new(backend).await;
    for shape in [TextureShape::Cube, TextureShape::D2Array { layers: 6 }] {
        let descriptor = TextureDescriptor {
            shape,
            style: NEAREST,
            ..TextureDescriptor::new(2, 2)
        };
        let id = world
            .scene
            .textures
            .create_target(descriptor.clone())
            .unwrap();
        clear(&mut world, id, 0, 4, [0., 1., 0., 1.]).unwrap();
        let library = &mut world.scene.textures;
        let external = world.renderer.texture(library, id).unwrap();
        let bound = library
            .create_target(TextureDescriptor {
                antialias: true,
                ..descriptor
            })
            .unwrap();
        world.renderer.bind_texture(library, bound, external);
        let rect = world.rect(world.root, [0., 0., 1., 2.], 0xff0000);
        let (renderer, mut frame) = world.parts();
        renderer
            .render(
                &mut frame,
                &RenderOptions {
                    target: RenderTarget::Texture {
                        id: bound,
                        mip_level: 0,
                        layer: 4,
                        frame: None,
                    },
                    clear: None,
                    transform: None,
                },
            )
            .unwrap();
        world.scene.destroy(rect).unwrap();
        world.renderer.unbind_texture(&world.scene.textures, bound);
        let mesh = match shape {
            TextureShape::Cube => show(
                &mut world,
                id,
                "cube",
                "return textureSampleLevel(uSource, uSourceSampler, vec3f(pos.x - 1.0, 0.0, 1.0), 0.0);",
            ),
            _ => show(
                &mut world,
                id,
                "2d_array",
                "return textureLoad(uSource, vec2i(i32(pos.x), 0), 4, 0);",
            ),
        };
        assert_eq!(rows(&world.capture(2, 1).await), ["RG"], "{shape:?}");
        world.scene.destroy(mesh).unwrap();
    }
}

async fn buffer_uploads_respect_the_layer_default_and_explicit_alpha(backend: Backends) {
    let mut world = World::new(backend).await;
    for shape in [
        TextureShape::D2Array { layers: 1 },
        TextureShape::D2Array { layers: 2 },
        TextureShape::D3 { depth: 1 },
        TextureShape::D3 { depth: 2 },
    ] {
        for mode in [
            None,
            Some(AlphaMode::PremultiplyOnUpload),
            Some(AlphaMode::Straight),
            Some(AlphaMode::Premultiplied),
        ] {
            let mut desc = TextureDescriptor::buffer(1, 1, shape, TextureFormat::Rgba8Unorm);
            if let Some(mode) = mode {
                desc.alpha_mode = mode;
            }
            let data = [120, 0, 0, 128].repeat(shape.layers(0) as usize);
            let id = world.scene.textures.create(desc, data).unwrap();
            let (kind, read) = if matches!(shape, TextureShape::D3 { .. }) {
                ("3d", "textureLoad(uSource,vec3i(0),0)")
            } else {
                ("2d_array", "textureLoad(uSource,vec2i(0),0,0)")
            };
            let node = show(
                &mut world,
                id,
                kind,
                &format!("return vec4f({read}.rgb,1.);"),
            );
            let raw = mode.map_or(shape.layers(0) > 1, |mode| {
                mode != AlphaMode::PremultiplyOnUpload
            });
            let image = world.capture(1, 1).await;
            assert_near(
                pixel(&image, 0, 0),
                [if raw { 120 } else { 60 }, 0, 0, 255],
                1,
            );
            world.scene.destroy(node).unwrap();
            world.scene.textures.destroy(id);
        }
    }
    assert!(world.renderer.gpu().take_errors().is_empty());
}

// Ported from PixiJS v8.24.0 src/rendering/renderers/shared/texture/__tests__/BufferImageSource.test.ts
// (MIT, see THIRD_PARTY_NOTICES.md).
async fn only_the_selected_texels_cross_layers_on_upload(backend: Backends) {
    let mut world = World::new(backend).await;
    for shape in [
        TextureShape::D2Array { layers: 3 },
        TextureShape::D3 { depth: 3 },
    ] {
        let desc = TextureDescriptor::buffer(3, 2, shape, TextureFormat::Rgba8Unorm);
        let id = world
            .scene
            .textures
            .create(desc, [RED; 18].as_flattened().to_vec())
            .unwrap();
        let (kind, read) = if matches!(shape, TextureShape::D3 { .. }) {
            ("3d", "textureLoad(uSource,p,0)")
        } else {
            ("2d_array", "textureLoad(uSource,p.xy,p.z,0)")
        };
        let node = show(
            &mut world,
            id,
            kind,
            &format!(
                "
            let i = i32(pos.x);
            let p = vec3i(i%3, (i/3)%2, i/6);
            return {read};
        "
            ),
        );
        assert_eq!(rows(&world.capture(18, 1).await), ["RRRRRRRRRRRRRRRRRR"]);
        world.renderer.take_stats();
        world
            .scene
            .textures
            .write_texels(id, 0, 4..15, [GREEN; 11].as_flattened())
            .unwrap();
        world.renderer.texture(&world.scene.textures, id).unwrap();
        assert_eq!(world.renderer.take_stats().uploaded_bytes, 11 * 4);
        assert_eq!(rows(&world.capture(18, 1).await), ["RRRRGGGGGGGGGGGRRR"]);
        assert_eq!(world.renderer.stats().texture_uploads, 0);
        world.scene.destroy(node).unwrap();
        world.scene.textures.destroy(id);
    }
    assert!(world.renderer.gpu().take_errors().is_empty());
}

on_all_backends!(
    only_the_selected_texels_cross_layers_on_upload,
    buffer_uploads_respect_the_layer_default_and_explicit_alpha,
    filter_intermediates_are_2d_and_only_the_last_pass_selects_a_slice,
    msaa_restores_the_bound_face_of_an_external_texture,
    failed_reads_finish_their_mipmaps_before_release,
    volumes_require_filtering_before_allocating_a_mip_chain,
    binding_dimension_distinguishes_arrays_and_cubes,
    mipmaps_preserve_the_binding_dimension,
    slice_indices_shrink_with_the_mip_level,
    volume_mips_average_the_full_voxel_and_skip_odd_edges,
    half_float_volume_uses_the_entire_depth_chain,
);

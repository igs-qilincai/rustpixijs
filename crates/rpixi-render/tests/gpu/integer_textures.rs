// Ported from PixiJS v8.24.0 src/rendering/renderers/{gpu,gl}/texture/__tests__/{Gpu,Gl}IntegerTexture.test.ts
// (MIT, see THIRD_PARTY_NOTICES.md).

use rpixi_core::graphics::{BatchMode, Graphics};
use rpixi_core::interface::{
    AlphaMode, CompareFunction, NodeId, RenderOptions, Renderer, SamplerStyle, Shader,
    ShaderResource, ShaderSource, TextureDescriptor, TextureFormat as F, TextureId, TextureShape,
};
use rpixi_core::objects::{Mesh, MeshBatchMode, mesh_geometry};
use rpixi_core::scene::Sprite;
use rpixi_render::wgpu::{self, Backends};

use crate::harness::*;
use crate::random::Drawing;
use crate::world::World;

const VERTEX: &str = "
    @vertex
    fn vs_main(@location(0) aPosition: vec2f) -> @builtin(position) vec4f {
        return vec4f(aPosition, 0.0, 1.0);
    }
";

pub(super) fn draw(world: &mut World, shader: Shader) -> NodeId {
    let geometry = mesh_geometry(
        &[[-1., -1.], [1., -1.], [1., 1.], [-1., 1.]],
        &[[0.; 2]; 4],
        Some(&[0, 1, 2, 0, 2, 3]),
    );
    let mesh = world.scene.create_view(Mesh::with_shader(geometry, shader));
    world.scene.add_child(world.root, mesh).unwrap();
    mesh
}

pub(super) fn reader(id: TextureId, scalar: &str, condition: &str) -> Shader {
    let code = format!(
        "
        {VERTEX}
        @group(0) @binding(0) var uData: texture_2d<{scalar}>;
        @fragment
        fn fs_main() -> @location(0) vec4f {{
            let a = textureLoad(uData, vec2i(0, 0), 0);
            let ok = {condition};
            return select(vec4f(1.0, 0.0, 0.0, 1.0), vec4f(0.0, 1.0, 0.0, 1.0), ok);
        }}
    "
    );
    Shader::new(ShaderSource::new("read integers", code)).with("uData", ShaderResource::Texture(id))
}

/// All 18 formats have integer samples. A zero alpha must leave the first component untouched,
/// even with an explicit premultiply-on-upload mode.
async fn integer_uploads_keep_their_values(backend: Backends) {
    let mut world = World::new(backend).await;
    for (signed, formats) in [
        (
            false,
            [
                F::R8Uint,
                F::Rg8Uint,
                F::Rgba8Uint,
                F::R16Uint,
                F::Rg16Uint,
                F::Rgba16Uint,
                F::R32Uint,
                F::Rg32Uint,
                F::Rgba32Uint,
            ],
        ),
        (
            true,
            [
                F::R8Sint,
                F::Rg8Sint,
                F::Rgba8Sint,
                F::R16Sint,
                F::Rg16Sint,
                F::Rgba16Sint,
                F::R32Sint,
                F::Rg32Sint,
                F::Rgba32Sint,
            ],
        ),
    ] {
        for (index, format) in formats.into_iter().enumerate() {
            let mut descriptor = TextureDescriptor::buffer(1, 1, TextureShape::D2, format);
            assert_eq!(descriptor.alpha_mode, AlphaMode::Straight);
            descriptor.style = NEAREST;
            descriptor.alpha_mode = AlphaMode::PremultiplyOnUpload;
            let bytes = 1 << (index / 3);
            let mut data = vec![0; format.block_size().bytes];
            data[..bytes].fill(0xff);
            let id = world.scene.textures.create(descriptor, data).unwrap();
            let condition = match (signed, bytes) {
                (true, _) => "a.r == -1",
                (false, 1) => "a.r == 255u",
                (false, 2) => "a.r == 65535u",
                _ => "a.r == 0xffffffffu",
            };
            let shader = reader(id, if signed { "i32" } else { "u32" }, condition);
            let mesh = draw(&mut world, shader);
            assert_eq!(rows(&world.capture(1, 1).await), ["G"], "{format:?}");
            world.scene.destroy(mesh).unwrap();
            world.scene.textures.destroy(id);
        }
    }
}

async fn exact_bits_survive_upload_and_style_changes(backend: Backends) {
    let mut world = World::new(backend).await;
    let texels = [1_u32, 0xffffffff, 7, 0, 0x80000000, 2, 0x7f800001, 42];
    let descriptor = TextureDescriptor {
        format: F::Rgba32Uint,
        ..TextureDescriptor::new(2, 1)
    };
    let id = world
        .scene
        .textures
        .create(descriptor, bytemuck::cast_slice(&texels).to_vec())
        .unwrap();
    let shader = reader(
        id,
        "u32",
        "
        all(a == vec4u(1u, 0xffffffffu, 7u, 0u)) &&
        all(textureLoad(uData, vec2i(1, 0), 0) == vec4u(0x80000000u, 2u, 0x7f800001u, 42u))
    ",
    );
    let mesh = draw(&mut world, shader);
    for style in [SamplerStyle::default(), NEAREST, SamplerStyle::default()] {
        world.scene.textures.set_style(id, style).unwrap();
        assert_eq!(rows(&world.capture(4, 4).await), ["GGGG"; 4]);
    }
    world.scene.destroy(mesh).unwrap();

    // Stock meshes must skip the integer texture. A sprite batch after them must still draw.
    let geometry = mesh_geometry(
        &[[0., 0.], [1., 0.], [1., 1.], [0., 1.]],
        &[[0.; 2]; 4],
        Some(&[0, 1, 2, 0, 2, 3]),
    );
    for mode in [MeshBatchMode::Auto, MeshBatchMode::NoBatch] {
        let mut mesh = Mesh::new(geometry.clone(), id);
        mesh.batch_mode = mode;
        let node = world.scene.create_view(mesh);
        world.scene.add_child(world.root, node).unwrap();
    }
    let blue = texture(&mut world.scene.textures, 1, &[BLUE]);
    let sprite = world.add(world.root, Sprite::new(blue));
    world.scene.set_position(sprite, [1., 0.]).unwrap();
    assert_eq!(rows(&world.capture(2, 1).await), [".B"]);
}

async fn an_integer_attachment_never_blends(backend: Backends) {
    let mut world = World::new(backend).await;
    let descriptor = TextureDescriptor {
        format: F::Rgba8Uint,
        ..TextureDescriptor::new(2, 2)
    };
    let id = world.scene.textures.create_target(descriptor).unwrap();
    let code = format!(
        "
        {VERTEX}
        @fragment
        fn fs_main() -> @location(0) vec4u {{ return vec4u(13u, 77u, 113u, 0u); }}
    "
    );
    let writer = Shader::new(ShaderSource::new("write integers", code));
    let mesh = draw(&mut world, writer);
    world.render_to(id).unwrap();
    world.scene.destroy(mesh).unwrap();
    draw(
        &mut world,
        reader(id, "u32", "all(a == vec4u(13u, 77u, 113u, 0u))"),
    );
    assert_eq!(rows(&world.capture(2, 2).await), ["GG"; 2]);
}

async fn integer_clears_skip_premultiplication_and_float_draws_are_rejected(backend: Backends) {
    let mut world = World::new(backend).await;
    let descriptor = TextureDescriptor {
        format: F::Rgba8Uint,
        ..TextureDescriptor::new(2, 2)
    };
    let id = world.scene.textures.create_target(descriptor).unwrap();
    let options = RenderOptions {
        target: target(id),
        clear: Some([7., 52., 18., 0.]),
        transform: None,
    };
    let (renderer, mut frame) = world.parts();
    renderer.render(&mut frame, &options).unwrap();
    let read = draw(
        &mut world,
        reader(id, "u32", "all(a == vec4u(7u, 52u, 18u, 0u))"),
    );
    assert_eq!(rows(&world.capture(1, 1).await), ["G"]);
    world.scene.destroy(read).unwrap();
    // Planning this sprite queues a blit. It must finish before destroying the texture,
    // even when the integer attachment rejects the draw.
    let sprite_texture = world
        .scene
        .textures
        .create(
            TextureDescriptor {
                generate_mipmaps: true,
                mip_level_count: 2,
                ..TextureDescriptor::new(2, 2)
            },
            vec![255; 16],
        )
        .unwrap();
    let sprite = world.add(world.root, Sprite::new(sprite_texture));
    assert!(
        world
            .render_to(id)
            .unwrap_err()
            .to_string()
            .contains("integer fragment")
    );
    world.scene.destroy(sprite).unwrap();
    world.scene.textures.destroy(sprite_texture);
    assert_eq!(rows(&world.capture(1, 1).await), ["."]);
    assert!(world.renderer.gpu().take_errors().is_empty());
    let graphics = Graphics::new();
    graphics.context().set_batch_mode(BatchMode::NoBatch);
    graphics.rect(0., 0., 1., 1.).fill(0xffffff);
    world.add(world.root, graphics);
    assert!(
        world
            .render_to(id)
            .unwrap_err()
            .to_string()
            .contains("integer fragment")
    );
    assert_eq!(rows(&world.capture(1, 1).await), ["W"]);
    assert!(world.renderer.gpu().take_errors().is_empty());
}

async fn incompatible_bindings_do_not_reach_the_device(backend: Backends) {
    let mut world = World::new(backend).await;
    let target = world.target(2, 2);
    for (format, shape, reason) in [
        (F::Rgba8Sint, TextureShape::D2, "Uint samples"),
        (F::Rgba8Unorm, TextureShape::D2, "Uint samples"),
        (F::Rgba8Uint, TextureShape::D2Array { layers: 1 }, "D2 view"),
    ] {
        let descriptor = TextureDescriptor {
            format,
            shape,
            ..TextureDescriptor::new(1, 1)
        };
        let id = world.scene.textures.create(descriptor, vec![0; 4]).unwrap();
        let mesh = draw(&mut world, reader(id, "u32", "a.r == 0u"));
        let error = world.render_to(target).unwrap_err().to_string();
        assert!(error.contains(reason), "{error}");
        world.scene.destroy(mesh).unwrap();
    }
    let mut descriptor = TextureDescriptor::new(1, 1);
    descriptor.style.compare = Some(CompareFunction::Less);
    let id = world
        .scene
        .textures
        .create(descriptor, vec![255; 4])
        .unwrap();
    let code = format!("
        {VERTEX}
        @group(0) @binding(0) var uData: texture_2d<f32>;
        @group(0) @binding(1) var uDataSampler: sampler;
        @fragment
        fn fs_main() -> @location(0) vec4f {{ return textureSample(uData, uDataSampler, vec2f(0.5)); }}
    ");
    let shader = Shader::new(ShaderSource::new("invalid sampler", code))
        .with("uData", ShaderResource::Texture(id));
    let mesh = draw(&mut world, shader);
    let error = world.render_to(target).unwrap_err().to_string();
    assert!(error.contains("sampler_comparison"), "{error}");
    world.scene.destroy(mesh).unwrap();
    let white = texture(&mut world.scene.textures, 1, &[WHITE]);
    world.add(world.root, Sprite::new(white));
    assert_eq!(rows(&world.capture(1, 1).await), ["W"]);
    assert!(world.renderer.gpu().take_errors().is_empty());
}

async fn allocation_respects_format_capabilities(backend: Backends) {
    let mut world = World::new(backend).await;
    let packed = TextureDescriptor {
        format: F::Rg11b10Ufloat,
        ..TextureDescriptor::new(2, 2)
    };
    let id = world.scene.textures.create_target(packed).unwrap();
    let supported = world
        .renderer
        .gpu()
        .format_features(wgpu::TextureFormat::Rg11b10Ufloat)
        .allowed_usages
        .contains(wgpu::TextureUsages::RENDER_ATTACHMENT);
    assert_eq!(world.render_to(id).is_ok(), supported);

    let integers = TextureDescriptor {
        format: F::Rgba8Uint,
        generate_mipmaps: true,
        mip_level_count: 2,
        ..TextureDescriptor::new(2, 2)
    };
    let id = world.scene.textures.create(integers, vec![23; 16]).unwrap();
    assert!(world.renderer.texture(&world.scene.textures, id).is_none());
    let explicit = TextureDescriptor {
        format: F::Rgba8Uint,
        mip_level_count: 2,
        ..TextureDescriptor::new(2, 2)
    };
    let id = world.scene.textures.create_target(explicit).unwrap();
    let external = world.renderer.texture(&world.scene.textures, id).unwrap();
    for format in [F::Rgba8Unorm, F::Rgba8Uint] {
        let descriptor = TextureDescriptor {
            format,
            generate_mipmaps: true,
            mip_level_count: 2,
            ..TextureDescriptor::new(2, 2)
        };
        let id = world.scene.textures.create_target(descriptor).unwrap();
        let library = &world.scene.textures;
        world.renderer.bind_texture(library, id, external.clone());
        assert!(world.renderer.texture(library, id).is_none());
        assert_eq!(
            world.renderer.unbind_texture(library, id),
            Some(external.clone())
        );
    }
    assert!(world.renderer.gpu().take_errors().is_empty());
}

on_all_backends!(
    integer_clears_skip_premultiplication_and_float_draws_are_rejected,
    allocation_respects_format_capabilities,
    integer_uploads_keep_their_values,
    exact_bits_survive_upload_and_style_changes,
    an_integer_attachment_never_blends,
    incompatible_bindings_do_not_reach_the_device,
);

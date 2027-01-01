//! Layers and faces whose binding dimension cannot be inferred from the layer count.

use rpixi_core::interface::{
    NodeId, RenderOptions, RenderTarget, Renderer, Shader, ShaderResource, ShaderSource,
    TextureDescriptor, TextureId, TextureShape,
};
use rpixi_core::objects::{Mesh, mesh_geometry};
use rpixi_render::wgpu::{self, Backends};

use crate::harness::*;
use crate::random::Drawing;
use crate::world::World;

fn show(world: &mut World, id: TextureId, kind: &str, sample: &str) -> NodeId {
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
    let shader = Shader::new(ShaderSource::new("sample a view", code))
        .with("uSource", ShaderResource::Texture(id));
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
    let mut world = World::new(backend).await;
    for shape in [
        TextureShape::D2Array { layers: 1 },
        TextureShape::D2Array { layers: 6 },
        TextureShape::Cube,
    ] {
        let descriptor = TextureDescriptor {
            shape,
            ..TextureDescriptor::new(2, 2)
        };
        let id = world.scene.textures.create_target(descriptor).unwrap();
        clear(&mut world, id, 0, 0, [1., 0., 0., 1.]).unwrap();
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
                return textureSampleLevel(uSource, uSourceSampler, direction, 0.0);
            ",
            ),
            _ => show(
                &mut world,
                id,
                "2d_array",
                "
                let layer = select(0, i32(textureNumLayers(uSource)) - 1, pos.x > 1.0);
                return textureSampleLevel(uSource, uSourceSampler, vec2f(0.5), layer, 0.0);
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

on_all_backends!(binding_dimension_distinguishes_arrays_and_cubes);

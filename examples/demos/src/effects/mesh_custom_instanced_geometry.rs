// Ported from PixiJS v8.24.0 examples/mesh_custom_instanced_geometry/index.ts and instancedGeometry.wgsl.

use rpixi::app::Context;
use rpixi::{
    Attribute, Buffer, BufferUsage, GLOBAL_UNIFORMS_WGSL, LOCAL_UNIFORMS_WGSL, Mesh, Shader,
    ShaderResource, ShaderSource, StepMode, UniformGroup, UniformValue, VertexFormat,
    mesh_geometry,
};
use rpixi_core::interface::Texture;

use crate::demo::{Demo, DemoApp, DemoResult};

pub const DEMO: Demo = Demo::new("mesh_custom_instanced_geometry", start);
const COUNT: usize = 1000;

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    let image = cx
        .app
        .assets
        .load("https://pixijs.com/assets/bg_scene_rotate.jpg");
    let app = demo.clone();
    demo.wait_for(cx, image, move |cx, image: Texture| {
        let buffer = Buffer::new(BufferUsage::Vertex, vec![0; COUNT * 8]);
        let mut triangles = (0..COUNT)
            .map(|_| {
                (
                    800. * app.random(),
                    600. * app.random(),
                    1. + app.random() * 2.,
                )
            })
            .collect::<Vec<_>>();
        let mut geometry = mesh_geometry(
            &[[-10., -10.], [10., -20.], [10., 10.]],
            &[[0., 0.], [1., 0.], [1., 1.], [0., 1.]],
            None,
        );
        geometry.attributes.push(Attribute {
            name: "aPositionOffset".into(),
            buffer: buffer.clone(),
            format: VertexFormat::Float32x2,
            stride: 0,
            offset: 0,
            step: StepMode::Instance,
        });
        geometry.instance_count = Some(COUNT as u32);
        let code = "
            struct Output {
                @builtin(position) position: vec4f,
                @location(0) vUV: vec2f,
            }
            @vertex
            fn vs_main(
                @location(0) aPosition: vec2f,
                @location(1) aUV: vec2f,
                @location(2) aPositionOffset: vec2f,
            ) -> Output {
                let mvp = globalUniforms.uProjectionMatrix * globalUniforms.uWorldTransformMatrix
                    * localUniforms.uTransformMatrix;
                return Output(vec4f(mvp * vec3f(aPosition + aPositionOffset, 1.0), 1.0), aUV);
            }
            struct WaveUniforms { time: f32 }
            @group(2) @binding(1) var uTexture: texture_2d<f32>;
            @group(2) @binding(2) var uSampler: sampler;
            @group(2) @binding(3) var<uniform> waveUniforms: WaveUniforms;
            @fragment
            fn fs_main(@location(0) vUV: vec2f) -> @location(0) vec4f {
                let shift = sin(waveUniforms.time + vUV.x * 14.0) * 0.1;
                return textureSample(uTexture, uSampler, vUV + vec2f(shift));
            }
        ";
        let source = ShaderSource::new(
            "instanced triangles",
            format!("{GLOBAL_UNIFORMS_WGSL}{LOCAL_UNIFORMS_WGSL}{code}"),
        );
        let wave = UniformGroup::new([("time", UniformValue::F32(1.))]);
        let shader = Shader::new(source)
            .with("uTexture", ShaderResource::Texture(image.source()))
            .with("uSampler", ShaderResource::Texture(image.source()))
            .with("waveUniforms", ShaderResource::Uniforms(wave));
        let node = cx.scene.create_view(Mesh::with_shader(geometry, shader));
        cx.scene.add_child(app.stage(), node)?;

        let mut data = Vec::with_capacity(COUNT * 8);
        app.on_tick(cx, move |_, _| {
            data.clear();
            for (x, y, speed) in &mut triangles {
                *x = (*x + *speed) % 800.;
                data.extend((*x as f32).to_ne_bytes());
                data.extend((*y as f32).to_ne_bytes());
            }
            buffer.write(0, &data)?;
            Ok(())
        });
        Ok(())
    });
    Ok(())
}

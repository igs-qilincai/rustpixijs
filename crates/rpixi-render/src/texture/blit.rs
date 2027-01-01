//! Copies textures by drawing them, for mipmaps and for refilling multisampled targets.
//!
//! The mipmaps are ported from PixiJS v8.24.0
//! src/rendering/renderers/gpu/texture/utils/{GpuMipmapGenerator,Gpu3dMipmapGenerator}.ts
//! (MIT, see THIRD_PARTY_NOTICES.md).

use std::collections::HashMap;

use crate::gpu::{Gpu, MOST_PASSES, PassTimes};
use wgpu::TextureViewDimension as View;

/// WebGL2 fixes the sampling dimension at allocation time. An array layer or cube face can
/// be attached for rendering on its own, but must still be sampled via the entire array or cube.
fn shader(dimension: View) -> String {
    let (kind, sample) = match dimension {
        View::D2 => ("2d", "return textureSample(source, source_sampler, in.uv);"),
        View::D2Array => (
            "2d_array",
            "return textureSampleLevel(source, source_sampler, in.uv, i32(in.layer), 0.0);",
        ),
        View::Cube => (
            "cube",
            "
            let p = in.uv * 2.0 - 1.0;
            var dirs = array<vec3f, 6>(
                vec3f(1.0, -p.y, -p.x), vec3f(-1.0, -p.y, p.x),
                vec3f(p.x, 1.0, p.y), vec3f(p.x, -1.0, -p.y),
                vec3f(p.x, -p.y, 1.0), vec3f(-p.x, -p.y, -1.0)
            );
            return textureSampleLevel(source, source_sampler, dirs[in.layer], 0.0);
        ",
        ),
        // Odd sizes leave out the last texel. A dimension that is already one uses clamp-to-edge.
        View::D3 => (
            "3d",
            "
            let size = textureDimensions(source, 0);
            let out_size = max(size.xy / 2u, vec2u(1u));
            let voxel = vec3f(floor(in.uv * vec2f(out_size)), f32(in.layer));
            let uvw = (voxel * 2.0 + 1.0) / vec3f(size);
            return textureSampleLevel(source, source_sampler, uvw, 0.0);
        ",
        ),
        _ => unreachable!("a texture shape has a supported dimension"),
    };
    format!(
        "
        @group(0) @binding(0) var source: texture_{kind}<f32>;
        @group(0) @binding(1) var source_sampler: sampler;
        struct Varying {{
            @builtin(position) position: vec4f,
            @location(0) uv: vec2f,
            @location(1) @interpolate(flat) layer: u32,
        }}
        @vertex
        fn vs_main(@builtin(vertex_index) vertex: u32) -> Varying {{
            let index = vertex % 3u;
            let uv = vec2f(f32((index << 1u) & 2u), f32(index & 2u));
            return Varying(vec4f(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 0.0, 1.0), uv, vertex / 3u);
        }}
        @fragment
        fn fs_main(in: Varying) -> @location(0) vec4f {{ {sample} }}
    "
    )
}

struct Shared {
    module: wgpu::ShaderModule,
    bind_group_layout: wgpu::BindGroupLayout,
    layout: wgpu::PipelineLayout,
    sampler: wgpu::Sampler,
}

/// Creates nothing before it is used.
#[derive(Default)]
pub(crate) struct Blitter {
    shared: HashMap<View, Shared>,
    /// By input dimension, format and number of samples of the output.
    pipelines: HashMap<(View, wgpu::TextureFormat, u32), wgpu::RenderPipeline>,
}

impl Shared {
    fn new(gpu: &Gpu, dimension: View) -> Self {
        let device = gpu.device();
        let entry = |binding, ty| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty,
            count: None,
        };
        let texture = wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: dimension,
            multisampled: false,
        };
        let sampler = wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering);
        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("blit"),
            entries: &[entry(0, texture), entry(1, sampler)],
        });
        Self {
            module: device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("blit"),
                source: wgpu::ShaderSource::Wgsl(shader(dimension).into()),
            }),
            layout: device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("blit"),
                bind_group_layouts: &[Some(&bind_group_layout)],
                immediate_size: 0,
            }),
            bind_group_layout,
            sampler: device.create_sampler(&wgpu::SamplerDescriptor {
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                ..Default::default()
            }),
        }
    }
}

/// What a texture needs for [`Blitter::mipmaps`].
pub(crate) const MIPMAP_USAGES: wgpu::TextureUsages =
    wgpu::TextureUsages::RENDER_ATTACHMENT.union(wgpu::TextureUsages::TEXTURE_BINDING);

impl Blitter {
    /// Fills `output` with `source`, which has the same format and one level.
    pub fn copy(
        &mut self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        source: &wgpu::TextureView,
        (level, layer): (u32, u32),
        output: &wgpu::TextureView,
    ) {
        let format = output.texture().format();
        let samples = output.texture().sample_count();
        let texture = source.texture();
        // Restoring MSAA from an external array or cube on WebGL2 also needs the
        // dimension the texture was allocated with, even for a single face.
        if let Some(dimension @ (View::D2Array | View::Cube)) =
            texture.texture_binding_view_dimension()
        {
            let whole = texture.create_view(&wgpu::TextureViewDescriptor {
                dimension: Some(dimension),
                base_mip_level: level,
                mip_level_count: Some(1),
                ..Default::default()
            });
            self.prepare(gpu, &whole, dimension, format, samples)
                .draw(gpu, encoder, output, layer);
            return;
        }
        self.prepare(gpu, source, View::D2, format, samples)
            .draw(gpu, encoder, output, 0);
    }

    /// Complete each mip before reading it. One bind group serves all slices of a level.
    pub fn mipmaps(
        &mut self,
        gpu: &Gpu,
        texture: &wgpu::Texture,
        dimension: View,
        commands: &mut Vec<wgpu::CommandBuffer>,
        waiting: &mut u32,
    ) {
        let create = || gpu.device().create_command_encoder(&Default::default());
        let mut encoder = create();
        let level_view = |level| {
            texture.create_view(&wgpu::TextureViewDescriptor {
                dimension: Some(dimension),
                base_mip_level: level,
                mip_level_count: Some(1),
                ..Default::default()
            })
        };
        let mut source = level_view(0);
        for level in 1..texture.mip_level_count() {
            let blit = self.prepare(gpu, &source, dimension, texture.format(), 1);
            let output = level_view(level);
            let size = texture.size().mip_level_size(level, texture.dimension());
            for layer in 0..size.depth_or_array_layers {
                if *waiting >= MOST_PASSES {
                    commands.push(std::mem::replace(&mut encoder, create()).finish());
                    gpu.submit(commands.drain(..));
                    *waiting = 0;
                }
                let single;
                let view = if matches!(dimension, View::D2Array | View::Cube) {
                    single = subresource(texture, level, layer);
                    &single
                } else {
                    &output
                };
                blit.draw(gpu, &mut encoder, view, layer);
                *waiting += 1;
            }
            source = output;
        }
        commands.push(encoder.finish());
    }

    fn prepare(
        &mut self,
        gpu: &Gpu,
        source: &wgpu::TextureView,
        dimension: View,
        format: wgpu::TextureFormat,
        samples: u32,
    ) -> Blit<'_> {
        let device = gpu.device();
        let shared = self
            .shared
            .entry(dimension)
            .or_insert_with(|| Shared::new(gpu, dimension));
        let pipeline = self
            .pipelines
            .entry((dimension, format, samples))
            .or_insert_with(|| {
                device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some("blit"),
                    layout: Some(&shared.layout),
                    vertex: wgpu::VertexState {
                        module: &shared.module,
                        entry_point: Some("vs_main"),
                        compilation_options: Default::default(),
                        buffers: &[],
                    },
                    primitive: Default::default(),
                    depth_stencil: None,
                    multisample: wgpu::MultisampleState {
                        count: samples,
                        ..Default::default()
                    },
                    fragment: Some(wgpu::FragmentState {
                        module: &shared.module,
                        entry_point: Some("fs_main"),
                        compilation_options: Default::default(),
                        targets: &[Some(format.into())],
                    }),
                    multiview_mask: None,
                    cache: None,
                })
            });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("blit"),
            layout: &shared.bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(source),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&shared.sampler),
                },
            ],
        });
        Blit {
            pipeline,
            bind_group,
        }
    }
}

struct Blit<'a> {
    pipeline: &'a wgpu::RenderPipeline,
    bind_group: wgpu::BindGroup,
}

impl Blit<'_> {
    fn draw(
        &self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        output: &wgpu::TextureView,
        layer: u32,
    ) {
        let times = gpu.time_next_pass();
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("blit"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: output,
                depth_slice: (output.texture().dimension() == wgpu::TextureDimension::D3)
                    .then_some(layer),
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: times.as_ref().map(PassTimes::writes),
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(self.pipeline);
        pass.set_bind_group(0, &self.bind_group, &[]);
        // Pass the layer through the first vertex. WebGL2 does not support first_instance.
        let first = 3 * layer;
        pass.draw(first..first + 3, 0..1);
    }
}

#[test]
fn mipmap_shaders_are_valid_for_their_binding_dimensions() {
    use naga::valid::{Capabilities, ValidationFlags, Validator};
    for dimension in [View::D2, View::D2Array, View::Cube, View::D3] {
        let source = shader(dimension);
        let module = naga::front::wgsl::parse_str(&source)
            .unwrap_or_else(|e| panic!("{}", e.emit_to_string(&source)));
        Validator::new(ValidationFlags::all(), Capabilities::empty())
            .validate(&module)
            .unwrap();
    }
}

/// One mip level. A 3D view includes the entire volume at that level, so its
/// slice is selected by the render attachment instead of the view.
pub(crate) fn subresource(texture: &wgpu::Texture, level: u32, layer: u32) -> wgpu::TextureView {
    if texture.dimension() == wgpu::TextureDimension::D3 {
        return texture.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::D3),
            base_mip_level: level,
            mip_level_count: Some(1),
            ..Default::default()
        });
    }
    texture.create_view(&wgpu::TextureViewDescriptor {
        dimension: Some(wgpu::TextureViewDimension::D2),
        base_mip_level: level,
        mip_level_count: Some(1),
        base_array_layer: layer,
        array_layer_count: Some(1),
        ..Default::default()
    })
}

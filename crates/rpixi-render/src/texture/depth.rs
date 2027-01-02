//! A render pass can copy part of a depth texture, including one sample of a multisampled image.
//! A native texture copy would require the entire subresource and would overwrite stencil too.

use rpixi_core::interface::RenderError;

use crate::gpu::{Gpu, PassTimes};
use crate::registry::{GpuResources, Handle};
use crate::target::DEPTH_STENCIL;

#[derive(Default)]
pub(crate) struct DepthCopy {
    pipelines: [Option<wgpu::RenderPipeline>; 2],
    offset: Option<Handle<wgpu::Buffer>>,
    nearest: Option<wgpu::Sampler>,
}

/// Offset in the source, offset in the destination, common length.
fn clip(src: i32, dst: i32, size: u32, available: u32, room: u32) -> Option<(u32, u32, u32)> {
    let (src, dst) = (i64::from(src), i64::from(dst));
    let start = 0.max(-src).max(-dst);
    let end = i64::from(size)
        .min(i64::from(available) - src)
        .min(i64::from(room) - dst);
    (end > start).then(|| {
        (
            (src + start) as u32,
            (dst + start) as u32,
            (end - start) as u32,
        )
    })
}

fn shader(multisampled: bool, gl: bool) -> String {
    let (ty, sampler, read) = if multisampled {
        (
            "texture_depth_multisampled_2d",
            "",
            "textureLoad(image,coord,0)",
        )
    } else if gl {
        // A depth image with WebGL's default linear filtering is incomplete.
        // Force nearest sampling at the center of the selected texel.
        (
            "texture_2d<f32>",
            "@group(0) @binding(2) var nearest:sampler;",
            "textureSampleLevel(image,nearest,(vec2f(coord)+0.5)/vec2f(textureDimensions(image)),0.).r",
        )
    } else {
        ("texture_depth_2d", "", "textureLoad(image,coord,0)")
    };
    format!(
        "
        @group(0) @binding(0) var image: {ty};
        struct Offset {{ xy: vec4i }}
        @group(0) @binding(1) var<uniform> offset: Offset;
        {sampler}
        @vertex fn vs_main(@builtin(vertex_index) i:u32) -> @builtin(position) vec4f {{
            let x = f32((i << 1u) & 2u);
            let y = f32(i & 2u);
            return vec4f(2. * x - 1., 2. * y - 1., 0., 1.);
        }}
        @fragment fn fs_main(@builtin(position) p:vec4f) -> @builtin(frag_depth) f32 {{
            let coord=vec2i(p.xy) + offset.xy.xy;
            return {read};
        }}
    "
    )
}

fn pipeline(gpu: &Gpu, multisampled: bool) -> wgpu::RenderPipeline {
    let device = gpu.device();
    let gl_layout = gpu.is_gl().then(|| {
        let slot = |binding, ty| wgpu::BindGroupLayoutEntry {
            binding,
            ty,
            visibility: wgpu::ShaderStages::FRAGMENT,
            count: None,
        };
        let group = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("copy depth"),
            entries: &[
                slot(
                    0,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                ),
                slot(
                    1,
                    wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                ),
                slot(
                    2,
                    wgpu::BindingType::Sampler(wgpu::SamplerBindingType::NonFiltering),
                ),
            ],
        });
        device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("copy depth"),
            bind_group_layouts: &[Some(&group)],
            immediate_size: 0,
        })
    });
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("copy depth"),
        source: wgpu::ShaderSource::Wgsl(shader(multisampled, gpu.is_gl()).into()),
    });
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("copy depth"),
        layout: gl_layout.as_ref(),
        vertex: wgpu::VertexState {
            module: &module,
            entry_point: Some("vs_main"),
            compilation_options: Default::default(),
            buffers: &[],
        },
        primitive: Default::default(),
        depth_stencil: Some(wgpu::DepthStencilState {
            format: DEPTH_STENCIL,
            depth_write_enabled: Some(true),
            depth_compare: Some(wgpu::CompareFunction::Always),
            stencil: Default::default(),
            bias: Default::default(),
        }),
        multisample: Default::default(),
        fragment: Some(wgpu::FragmentState {
            module: &module,
            entry_point: Some("fs_main"),
            compilation_options: Default::default(),
            targets: &[],
        }),
        multiview_mask: None,
        cache: None,
    })
}

impl DepthCopy {
    pub(super) fn release_idle(&mut self, resources: &mut GpuResources, max_idle_ms: f64) {
        if let Some(handle) = self.offset
            && resources.buffers.collectable(handle, max_idle_ms)
        {
            resources.release_buffer(handle);
            self.offset = None;
        }
    }

    pub(crate) fn draw(
        &mut self,
        gpu: &Gpu,
        resources: &mut GpuResources,
        (image, level): (&wgpu::Texture, u32),
        destination: &wgpu::TextureView,
        (src, size, dst): ([i32; 2], [u32; 2], [i32; 2]),
    ) -> Result<bool, RenderError> {
        let out = destination.texture();
        if out.sample_count() != 1 {
            return Err(RenderError::Attachment(
                "copy depth destination must have one sample".into(),
            ));
        }
        if image == out {
            return Err(RenderError::Attachment(
                "cannot copy depth into the same texture".into(),
            ));
        }
        let multisampled = image.sample_count() > 1;
        if gpu.is_gl() && multisampled {
            return Err(RenderError::Attachment(
                "WebGL2 cannot copy multisampled depth".into(),
            ));
        }
        if !image.usage().contains(wgpu::TextureUsages::TEXTURE_BINDING) {
            return Err(RenderError::Attachment(
                "copy depth source is not sampleable".into(),
            ));
        }
        let Some((sx, dx, w)) = clip(
            src[0],
            dst[0],
            size[0],
            (image.width() >> level).max(1),
            out.width(),
        ) else {
            return Ok(false);
        };
        let Some((sy, dy, h)) = clip(
            src[1],
            dst[1],
            size[1],
            (image.height() >> level).max(1),
            out.height(),
        ) else {
            return Ok(false);
        };
        let handle = *self.offset.get_or_insert_with(|| {
            resources.create_buffer(
                gpu,
                &wgpu::BufferDescriptor {
                    label: Some("depth copy offset"),
                    size: 16,
                    usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                },
            )
        });
        let buffer = resources
            .buffers
            .touch(handle)
            .ok_or_else(|| RenderError::Gpu("depth copy buffer was released".into()))?;
        let view = image.create_view(&wgpu::TextureViewDescriptor {
            label: Some("depth copy source"),
            format: Some(wgpu::TextureFormat::Depth24Plus),
            dimension: Some(wgpu::TextureViewDimension::D2),
            usage: Some(wgpu::TextureUsages::TEXTURE_BINDING),
            aspect: wgpu::TextureAspect::DepthOnly,
            base_mip_level: level,
            mip_level_count: Some(1),
            ..Default::default()
        });
        let device = gpu.device();
        let pipeline = self.pipelines[usize::from(multisampled)]
            .get_or_insert_with(|| pipeline(gpu, multisampled));
        let mut entries = vec![
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&view),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: buffer.as_entire_binding(),
            },
        ];
        if gpu.is_gl() {
            let nearest = self
                .nearest
                .get_or_insert_with(|| device.create_sampler(&wgpu::SamplerDescriptor::default()));
            entries.push(wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::Sampler(nearest),
            });
        }
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("depth copy"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &entries,
        });
        let mut encoder = device.create_command_encoder(&Default::default());
        let times = gpu.time_next_pass();
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("copy depth"),
                color_attachments: &[],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: destination,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: times.as_ref().map(PassTimes::writes),
                ..Default::default()
            });
            pass.set_scissor_rect(dx, dy, w, h);
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, &group, &[]);
            pass.draw(0..3, 0..1);
            if gpu.is_gl() {
                pass.set_scissor_rect(0, 0, out.width(), out.height());
            }
        }
        let offset = [sx as i32 - dx as i32, sy as i32 - dy as i32, 0, 0];
        gpu.queue()
            .write_buffer(buffer, 0, bytemuck::bytes_of(&offset));
        gpu.submit([encoder.finish()]);
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test as test;

    #[test]
    fn clipped_copies_never_shift_the_remaining_pixels() {
        for src in -8..=8 {
            for dst in -8..=8 {
                for n in 0..=16 {
                    let indices = (0..n)
                        .map(|i| (src + i, dst + i))
                        .filter(|(s, d)| (0..5).contains(s) && (0..7).contains(d))
                        .collect::<Vec<_>>();
                    let expected = indices
                        .first()
                        .map(|&(s, d)| (s as u32, d as u32, indices.len() as u32));
                    assert_eq!(clip(src, dst, n as u32, 5, 7), expected);
                }
            }
        }
        assert_eq!(clip(i32::MIN, i32::MIN, u32::MAX, 3, 4), Some((0, 0, 3)));
        assert_eq!(clip(i32::MAX, i32::MIN, u32::MAX, 4, 3), None);
    }

    #[test]
    fn shaders_read_a_depth_texel_or_the_first_sample() {
        for (multisampled, gl) in [(false, false), (true, false), (false, true)] {
            let module = naga::front::wgsl::parse_str(&shader(multisampled, gl)).unwrap();
            if gl {
                let image = module
                    .global_variables
                    .iter()
                    .find(|(_, v)| v.name.as_deref() == Some("image"))
                    .unwrap()
                    .1;
                assert!(matches!(
                    module.types[image.ty].inner,
                    naga::TypeInner::Image {
                        class: naga::ImageClass::Sampled {
                            kind: naga::ScalarKind::Float,
                            multi: false
                        },
                        ..
                    }
                ));
            }
            naga::valid::Validator::new(
                naga::valid::ValidationFlags::all(),
                naga::valid::Capabilities::empty(),
            )
            .validate(&module)
            .unwrap();
        }
    }
}

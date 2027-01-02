//! Changing part of a binding and leaving the tracked pass must both invalidate previous state.

use rpixi_core::interface::{BlendMode, Custom, ElementKey, Payload, PipeId, RenderError};
use rpixi_render::registry::{Clear, CustomItem, CustomPipe, DrawPass, PipeContext, TargetInfo};
use rpixi_render::wgpu::{self, Backends, IndexFormat, util::DeviceExt};

use crate::harness::*;

struct Triangle;

impl CustomPipe for Triangle {
    fn clears(&self, _: &Custom) -> bool {
        true
    }

    fn prepare(
        &mut self,
        _: &mut PipeContext<'_>,
        _: &CustomItem<'_>,
        _: &TargetInfo,
    ) -> Result<(), RenderError> {
        Ok(())
    }

    fn draw(
        &mut self,
        ctx: &mut PipeContext<'_>,
        pass: &mut DrawPass<'_>,
        _: &CustomItem<'_>,
        target: &TargetInfo,
    ) -> Result<(), RenderError> {
        let device = ctx.gpu.device();
        let buffer = |usage, contents: &[u8]| {
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: None,
                contents,
                usage,
            })
        };

        // A collapsed triangle followed by one filling the target. The first three indices
        // likewise give an empty triangle. Offsets are the only difference.
        let vertices = buffer(
            wgpu::BufferUsages::VERTEX,
            bytemuck::cast_slice(&[0f32, 0., 0., 0., 0., 0., -1., -1., 3., -1., -1., 3.]),
        );
        let indices = buffer(
            wgpu::BufferUsages::INDEX,
            bytemuck::cast_slice(&[0u32, 0, 0, 0, 1, 2]),
        );
        let mut colors = [0f32; 68];
        colors[..4].copy_from_slice(&[0., 0., 1., 1.]);
        colors[64..].copy_from_slice(&[0., 1., 0., 1.]);
        let colors = buffer(wgpu::BufferUsages::UNIFORM, bytemuck::cast_slice(&colors));
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: true,
                    min_binding_size: wgpu::BufferSize::new(16),
                },
                count: None,
            }],
        });
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                    buffer: &colors,
                    offset: 0,
                    size: wgpu::BufferSize::new(16),
                }),
            }],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: None,
            source: wgpu::ShaderSource::Wgsl(
                "
                @vertex fn vs(@location(0) p: vec2f) -> @builtin(position) vec4f {
                    return vec4f(p, 0., 1.);
                }
                @group(0) @binding(0) var<uniform> tint: vec4f;
                @fragment fn fs() -> @location(0) vec4f { return tint; }
            "
                .into(),
            ),
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: None,
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: None,
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: 8,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x2],
                })],
            },
            primitive: Default::default(),
            depth_stencil: target.depth_stencil_state(),
            multisample: wgpu::MultisampleState {
                count: target.sample_count,
                ..Default::default()
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: None,
                compilation_options: Default::default(),
                targets: &[Some(target.format.into())],
            }),
            multiview_mask: None,
            cache: None,
        });
        let bundle = device
            .create_render_bundle_encoder(&wgpu::RenderBundleEncoderDescriptor {
                label: None,
                color_formats: &[Some(target.format)],
                depth_stencil: target
                    .depth_stencil
                    .map(|format| wgpu::RenderBundleDepthStencil {
                        format,
                        depth_read_only: target.depth_read_only,
                        stencil_read_only: target.stencil_read_only,
                    }),
                sample_count: target.sample_count,
                multiview: None,
            })
            .finish(&Default::default());

        let bind = |pass: &mut DrawPass<'_>| {
            pass.set_pipeline(&pipeline);
            pass.set_vertex_buffer(0, vertices.slice(24..));
            pass.set_index_buffer(indices.slice(12..), IndexFormat::Uint32);
            pass.set_bind_group(0, &group, &[256]);
        };
        bind(pass);
        pass.clear(ctx, &Clear::all([1., 0., 0., 1.]))?;
        bind(pass);
        pass.draw_indexed(0..3, 0, 0..1);
        ctx.stats.draw_calls += 1;

        // Leave the first green pixel alone. For the rest, clear one to blue before each
        // check so omitting a draw (e.g. keeping collapsed geometry) also fails the test.
        for x in 1..9 {
            pass.set_scissor_rect(x, 0, 1, 1);
            bind(pass);
            pass.set_bind_group(0, Some(&group), &[0]);
            pass.draw_indexed(0..3, 0, 0..1);
            ctx.stats.draw_calls += 1;
            // Keep the last three pixels blue as controls for a change to just the
            // dynamic offset, vertex offset and index offset respectively.
            if x == 6 {
                continue;
            }
            bind(pass);
            match x {
                1 => pass.execute_bundles([&bundle]),
                2 => {
                    let raw: &mut wgpu::RenderPass<'_> = pass;
                    raw.set_bind_group(0, &group, &[0]);
                }
                3 => pass.set_bind_group(0, &group, &[0]),
                4 | 7 => pass.set_vertex_buffer(0, Some(vertices.slice(..24))),
                _ => pass.set_index_buffer(indices.slice(..12), IndexFormat::Uint32),
            }
            if x < 6 {
                bind(pass);
            }
            pass.draw_indexed(0..3, 0, 0..1);
            ctx.stats.draw_calls += 1;
        }
        pass.set_scissor_rect(0, 0, target.width, target.height);
        Ok(())
    }

    fn reset(&mut self) {}
}

async fn rebinds_after_clear_bundle_raw_pass_and_offset_changes(backend: Backends) {
    let mut stage = Stage::new(backend).await;
    let id = PipeId("rebind");
    stage.renderer.extensions().add_pipe(id, Triangle);
    let node = stage.builder.node();
    stage.write(|writer| {
        writer.begin_node(node);
        writer.custom(ElementKey(0), id, BlendMode::Normal, Payload::new(()))
    });
    assert_eq!(rows(&stage.capture(9, 1).await), ["GGGGGGBBB"]);
}

on_all_backends!(rebinds_after_clear_bundle_raw_pass_and_offset_changes);

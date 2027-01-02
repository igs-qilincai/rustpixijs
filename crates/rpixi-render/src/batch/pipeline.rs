//! Pipelines and bind groups of the batcher.

use std::collections::hash_map::Entry;

use rpixi_core::interface::Topology;

use super::MAX_TEXTURES;
use super::material::Materials;
use crate::gpu::Gpu;
use crate::hash::IdMap;
use crate::mask::StencilUse;
use crate::registry::{TargetInfo, TextureBinding};
use crate::shader::{Blend, GlobalUniforms};
use crate::texture::{BindingKey, TextureBindGroups};

/// What a pipeline has to match besides the batch.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct TargetFormat {
    pub colors: [Option<wgpu::TextureFormat>; 4],
    pub depth_stencil: Option<wgpu::TextureFormat>,
    pub depth_read_only: bool,
    pub stencil_read_only: bool,
    pub samples: u32,
    pub write_mask: wgpu::ColorWrites,
    pub stencil: StencilUse,
}

impl TargetFormat {
    pub const fn new(target: &TargetInfo) -> Self {
        Self {
            colors: target.color_formats,
            depth_stencil: target.depth_stencil,
            depth_read_only: target.depth_read_only,
            stencil_read_only: target.stencil_read_only,
            samples: target.sample_count,
            write_mask: target.write_mask,
            stencil: target.stencil,
        }
    }

    /// Missing fragment outputs preserve what the pass loaded at those locations.
    pub(crate) fn color_states(
        &self,
        gpu: &Gpu,
        blend: Blend,
        outputs: u8,
    ) -> Vec<Option<wgpu::ColorTargetState>> {
        self.colors
            .iter()
            .flatten()
            .enumerate()
            .map(|(index, &format)| {
                let flags = gpu.format_features(format).flags;
                let can_blend = flags.contains(wgpu::TextureFormatFeatureFlags::BLENDABLE);
                let writes = outputs & (1 << index) != 0;
                Some(wgpu::ColorTargetState {
                    format,
                    blend: blend.state().filter(|_| can_blend),
                    write_mask: if writes {
                        self.write_mask
                    } else {
                        wgpu::ColorWrites::empty()
                    },
                })
            })
            .collect()
    }

    pub fn depth_stencil_state(&self) -> Option<wgpu::DepthStencilState> {
        let StencilUse {
            operation,
            read_mask,
            write_mask,
        } = self.stencil;
        let face = wgpu::StencilFaceState {
            compare: wgpu::CompareFunction::Equal,
            pass_op: operation,
            ..Default::default()
        };
        self.depth_stencil.map(|format| wgpu::DepthStencilState {
            format,
            depth_write_enabled: Some(false),
            depth_compare: Some(wgpu::CompareFunction::Always),
            stencil: wgpu::StencilState {
                front: face,
                back: face,
                read_mask: read_mask.into(),
                write_mask: if self.stencil_read_only {
                    0
                } else {
                    write_mask.into()
                },
            },
            bias: Default::default(),
        })
    }
}

/// How many textures a shader can read. Unused slots have to be bound too, which costs time in every draw call.
pub(super) const TEXTURE_CLASSES: [usize; 5] = [1, 2, 4, 8, MAX_TEXTURES];

/// Position of the smallest class with room for this many textures.
pub(super) fn texture_class(textures: usize) -> u8 {
    let smaller = TEXTURE_CLASSES.iter().filter(|class| **class < textures);
    smaller.count().min(TEXTURE_CLASSES.len() - 1) as u8
}

/// The part of a pipeline that depends on the batch.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct BatchFormat {
    pub material: u16,
    /// Position in [`TEXTURE_CLASSES`].
    pub class: u8,
    pub blend: Blend,
    pub topology: Topology,
}

struct Layouts {
    globals: wgpu::BindGroupLayout,
    /// For each of [`TEXTURE_CLASSES`].
    textures: [wgpu::BindGroupLayout; TEXTURE_CLASSES.len()],
    pipelines: [wgpu::PipelineLayout; TEXTURE_CLASSES.len()],
}

#[derive(Default)]
pub(crate) struct Pipelines {
    layouts: Option<Layouts>,
    pipelines: IdMap<(BatchFormat, TargetFormat), wgpu::RenderPipeline>,
    pub bind_groups: TextureBindGroups,
}

pub(crate) const fn primitive_topology(topology: Topology) -> wgpu::PrimitiveTopology {
    match topology {
        Topology::PointList => wgpu::PrimitiveTopology::PointList,
        Topology::LineList => wgpu::PrimitiveTopology::LineList,
        Topology::LineStrip => wgpu::PrimitiveTopology::LineStrip,
        Topology::TriangleList => wgpu::PrimitiveTopology::TriangleList,
        Topology::TriangleStrip => wgpu::PrimitiveTopology::TriangleStrip,
    }
}

impl Layouts {
    fn new(gpu: &Gpu) -> Self {
        let device = gpu.device();
        let globals = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("globals"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: true,
                    min_binding_size: wgpu::BufferSize::new(size_of::<GlobalUniforms>() as u64),
                },
                count: None,
            }],
        });
        let textures = TEXTURE_CLASSES.map(|count| {
            let entry = |binding, ty| wgpu::BindGroupLayoutEntry {
                binding,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty,
                count: None,
            };
            let texture = wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            };
            let sampler = wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering);
            let entries: Vec<_> = (0..count as u32)
                .flat_map(|slot| [entry(slot * 2, texture), entry(slot * 2 + 1, sampler)])
                .collect();
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("batch textures"),
                entries: &entries,
            })
        });
        let pipelines = textures.each_ref().map(|textures| {
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("batch"),
                bind_group_layouts: &[Some(&globals), Some(textures)],
                immediate_size: 0,
            })
        });
        Self {
            globals,
            textures,
            pipelines,
        }
    }
}

impl Pipelines {
    fn layouts(&mut self, gpu: &Gpu) -> &Layouts {
        self.layouts.get_or_insert_with(|| Layouts::new(gpu))
    }

    /// The layout of `@group(0)`, whose only binding has a dynamic offset.
    pub fn globals_layout(&mut self, gpu: &Gpu) -> &wgpu::BindGroupLayout {
        &self.layouts(gpu).globals
    }

    /// Positions of materials no longer mean what they did.
    pub fn forget_materials(&mut self) {
        self.pipelines.clear();
    }

    pub(super) fn pipeline(
        &mut self,
        gpu: &Gpu,
        materials: &mut Materials,
        batch: &BatchFormat,
        target: &TargetFormat,
    ) -> Option<&wgpu::RenderPipeline> {
        match self.pipelines.entry((*batch, *target)) {
            Entry::Occupied(known) => Some(known.into_mut()),
            Entry::Vacant(new) => {
                let layouts = self.layouts.get_or_insert_with(|| Layouts::new(gpu));
                let pipeline = Self::create(gpu, layouts, materials, batch, target)?;
                Some(new.insert(pipeline))
            }
        }
    }

    fn create(
        gpu: &Gpu,
        layouts: &Layouts,
        materials: &mut Materials,
        batch: &BatchFormat,
        target: &TargetFormat,
    ) -> Option<wgpu::RenderPipeline> {
        let material = materials.get_mut(batch.material)?;
        let module = material.module(gpu, batch.class, target.samples).clone();
        let topology = primitive_topology(batch.topology);
        let colors = target.color_states(gpu, batch.blend, 1);
        let layout = &layouts.pipelines[usize::from(batch.class)];
        Some(
            gpu.device()
                .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some(material.material.id().0),
                    layout: Some(layout),
                    vertex: wgpu::VertexState {
                        module: &module,
                        entry_point: Some("vs_main"),
                        compilation_options: Default::default(),
                        buffers: &[Some(wgpu::VertexBufferLayout {
                            array_stride: material.stride as u64,
                            step_mode: wgpu::VertexStepMode::Vertex,
                            attributes: material.attributes(),
                        })],
                    },
                    primitive: wgpu::PrimitiveState {
                        topology,
                        strip_index_format: topology
                            .is_strip()
                            .then_some(wgpu::IndexFormat::Uint32),
                        ..Default::default()
                    },
                    depth_stencil: target.depth_stencil_state(),
                    multisample: wgpu::MultisampleState {
                        count: target.samples,
                        ..Default::default()
                    },
                    fragment: Some(wgpu::FragmentState {
                        module: &module,
                        entry_point: Some("fs_main"),
                        compilation_options: Default::default(),
                        targets: &colors,
                    }),
                    multiview_mask: None,
                    cache: None,
                }),
        )
    }

    /// Binds up to [`MAX_TEXTURES`] textures, and `white` in the slots that are left. The keys are those of
    /// `textures`.
    pub(super) fn bind_textures(
        &mut self,
        gpu: &Gpu,
        keys: &[BindingKey],
        textures: &[&TextureBinding],
        white: &TextureBinding,
    ) -> wgpu::BindGroup {
        let layouts = &mut self.layouts;
        self.bind_groups.get(keys, || {
            let class = usize::from(texture_class(keys.len()));
            let entries: Vec<_> = (0..TEXTURE_CLASSES[class])
                .flat_map(|slot| {
                    let bound = textures.get(slot).copied().unwrap_or(white);
                    [
                        wgpu::BindGroupEntry {
                            binding: slot as u32 * 2,
                            resource: wgpu::BindingResource::TextureView(&bound.view),
                        },
                        wgpu::BindGroupEntry {
                            binding: slot as u32 * 2 + 1,
                            resource: wgpu::BindingResource::Sampler(&bound.sampler),
                        },
                    ]
                })
                .collect();
            let layouts = layouts.get_or_insert_with(|| Layouts::new(gpu));
            gpu.device().create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("batch textures"),
                layout: &layouts.textures[class],
                entries: &entries,
            })
        })
    }

    /// Binds the white pixel like [`Pipelines::bind_image`]. `key` is that of `white`.
    pub fn bind_white(
        &mut self,
        gpu: &Gpu,
        key: BindingKey,
        white: &TextureBinding,
    ) -> wgpu::BindGroup {
        self.bind_textures(gpu, &[key], &[white], white)
    }

    /// Binds a single image that is not in the library.
    pub fn bind_image(
        &mut self,
        gpu: &Gpu,
        view: &wgpu::TextureView,
        sampler: &wgpu::Sampler,
    ) -> wgpu::BindGroup {
        gpu.device().create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("image"),
            layout: &self.layouts(gpu).textures[0],
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(sampler),
                },
            ],
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classes_have_room_for_their_textures() {
        let classes: Vec<_> = (0..=17).map(texture_class).collect();
        assert_eq!(
            classes,
            [0, 0, 1, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 4, 4, 4, 4, 4]
        );
    }
}

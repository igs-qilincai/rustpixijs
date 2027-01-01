//! Pipelines and bind groups of the batcher.

use std::collections::HashMap;
use std::collections::hash_map::Entry;

use rpixi_core::interface::Topology;

use super::MAX_TEXTURES;
use super::material::Materials;
use crate::gpu::Gpu;
use crate::hash::IdMap;
use crate::registry::{TargetInfo, TextureBinding};
use crate::shader::{Blend, GlobalUniforms};
use crate::texture::BindingKey;

/// What drawing does to the stencil, and what it demands of it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[expect(dead_code, reason = "stencil masks are the first to use it")]
pub(crate) enum StencilUse {
    /// Draws where the stencil has the reference value, which is everywhere if there is no mask.
    #[default]
    Test,
    /// Draws nothing, but adds 1 where the stencil has the reference value.
    Increase,
    /// The opposite of `Increase`.
    Decrease,
}

/// What a pipeline has to match besides the batch.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct TargetFormat {
    pub format: wgpu::TextureFormat,
    pub depth_stencil: Option<wgpu::TextureFormat>,
    pub samples: u32,
    pub write_mask: wgpu::ColorWrites,
    pub stencil: StencilUse,
}

impl TargetFormat {
    pub const fn new(target: &TargetInfo) -> Self {
        Self {
            format: target.format,
            depth_stencil: target.depth_stencil,
            samples: target.sample_count,
            write_mask: target.write_mask,
            stencil: StencilUse::Test,
        }
    }

    pub fn depth_stencil_state(&self) -> Option<wgpu::DepthStencilState> {
        let operation = match self.stencil {
            StencilUse::Test => wgpu::StencilOperation::Keep,
            StencilUse::Increase => wgpu::StencilOperation::IncrementClamp,
            StencilUse::Decrease => wgpu::StencilOperation::DecrementClamp,
        };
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
                read_mask: 0xff,
                write_mask: 0xff,
            },
            bias: Default::default(),
        })
    }

    pub const fn color_writes(&self) -> wgpu::ColorWrites {
        match self.stencil {
            StencilUse::Test => self.write_mask,
            _ => wgpu::ColorWrites::empty(),
        }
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

struct CachedBindGroup {
    bind_group: wgpu::BindGroup,
    last_asked: u32,
}

#[derive(Default)]
pub(crate) struct Pipelines {
    layouts: Option<Layouts>,
    pipelines: IdMap<(BatchFormat, TargetFormat), wgpu::RenderPipeline>,
    /// Batches with the same textures share a bind group.
    bind_groups: HashMap<Vec<BindingKey>, CachedBindGroup>,
    /// Counts the calls of [`Pipelines::release_bind_groups`].
    round: u32,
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
        let blendable = wgpu::TextureFormatFeatureFlags::BLENDABLE;
        let can_blend = gpu.format_features(target.format).flags.contains(blendable);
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
                        targets: &[Some(wgpu::ColorTargetState {
                            format: target.format,
                            blend: batch.blend.state().filter(|_| can_blend),
                            write_mask: target.color_writes(),
                        })],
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
        let round = self.round;
        if let Some(cached) = self.bind_groups.get_mut(keys) {
            cached.last_asked = round;
            return cached.bind_group.clone();
        }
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
        let layout = &self.layouts(gpu).textures[class];
        let bind_group = gpu.device().create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("batch textures"),
            layout,
            entries: &entries,
        });
        let cached = CachedBindGroup {
            bind_group: bind_group.clone(),
            last_asked: round,
        };
        self.bind_groups.insert(keys.to_vec(), cached);
        bind_group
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

    /// Forgets bind groups that nobody asked for since the last call but one. Batches keep their own.
    pub fn release_bind_groups(&mut self) {
        let round = self.round;
        self.bind_groups
            .retain(|_, cached| round.wrapping_sub(cached.last_asked) < 2);
        self.round = round.wrapping_add(1);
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

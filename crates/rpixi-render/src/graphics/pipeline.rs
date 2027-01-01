//! Pipelines and bind groups for graphics that are not batched.

use std::collections::HashMap;

use rpixi_core::interface::{RenderError, Topology, VertexFormat};

use super::smooth;
use crate::batch::{MAX_TEXTURES, TargetFormat, primitive_topology, vertex_format};
use crate::buffer::{MirroredBuffer, Patches};
use crate::gpu::Gpu;
use crate::hash::IdMap;
use crate::registry::{GpuResources, TextureBinding};
use crate::shader::{Blend, GlobalUniforms, USE_OF_SLOT, default_batch_shader};
use crate::stats::RenderStats;
use crate::texture::BindingKey;

/// What the vertices of a drawing contain.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(super) enum Format {
    /// The same as in default batches.
    #[default]
    Plain,
    Smooth,
    SmoothTextured,
}

impl Format {
    fn attributes(self) -> &'static [VertexFormat] {
        match self {
            Self::Plain => &[
                VertexFormat::Float32x2,
                VertexFormat::Float32x2,
                VertexFormat::Unorm8x4,
                VertexFormat::Uint16x2,
            ],
            Self::Smooth => smooth::attributes(false),
            Self::SmoothTextured => smooth::attributes(true),
        }
    }

    pub fn stride(self) -> usize {
        let sizes = self.attributes().iter().map(|format| format.size());
        sizes.sum::<u32>() as usize
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) struct Program {
    pub format: Format,
    /// Lets the vertices of plain drawings snap to whole pixels.
    pub is_rounded: bool,
    /// Only for smooth drawings. The shader then needs two more numbers, see [`smooth::wgsl`].
    pub is_dashed: bool,
}

impl Program {
    fn wgsl(self, max_textures: usize) -> String {
        match self.format {
            Format::Plain if self.is_rounded => {
                let from_vertex = "roundAndSlot.x != 0u";
                let wgsl = default_batch_shader(max_textures);
                debug_assert!(wgsl.contains(from_vertex));
                wgsl.replace(from_vertex, "true")
            }
            Format::Plain => default_batch_shader(max_textures),
            Format::Smooth => smooth::wgsl(max_textures, false, self.is_dashed),
            Format::SmoothTextured => smooth::wgsl(max_textures, true, self.is_dashed),
        }
    }
}

/// How many textures a shader can read. Unused slots have to be bound too, which costs time in every draw call.
const TEXTURE_CLASSES: [usize; 5] = [1, 2, 4, 8, MAX_TEXTURES];

/// Position of the smallest class with room for this many textures.
pub(super) fn texture_class(textures: usize) -> u8 {
    let smaller = TEXTURE_CLASSES.iter().filter(|class| **class < textures);
    smaller.count().min(TEXTURE_CLASSES.len() - 1) as u8
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) struct PipelineKey {
    pub program: Program,
    /// Position in [`TEXTURE_CLASSES`].
    pub class: u8,
    pub blend: Blend,
    pub topology: Topology,
    pub target: TargetFormat,
}

struct Layouts {
    uniforms: wgpu::BindGroupLayout,
    /// For each of [`TEXTURE_CLASSES`].
    textures: [wgpu::BindGroupLayout; TEXTURE_CLASSES.len()],
}

impl Layouts {
    fn new(gpu: &Gpu) -> Self {
        let device = gpu.device();
        let uniforms = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("graphics uniforms"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: true,
                    min_binding_size: wgpu::BufferSize::new(UNIFORMS_SIZE as u64),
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
                label: Some("graphics textures"),
                entries: &entries,
            })
        });
        Self { uniforms, textures }
    }
}

struct CachedBindGroup {
    bind_group: wgpu::BindGroup,
    last_asked: u32,
}

#[derive(Default)]
pub(super) struct Pipelines {
    layouts: Option<Layouts>,
    /// By program, class and whether the shader has to contain [`USE_OF_SLOT`].
    modules: HashMap<(Program, u8, bool), wgpu::ShaderModule>,
    pipelines: IdMap<PipelineKey, wgpu::RenderPipeline>,
    bind_groups: IdMap<Vec<BindingKey>, CachedBindGroup>,
    /// Counts the calls of [`Pipelines::release_bind_groups`].
    round: u32,
}

impl Pipelines {
    fn layouts<'a>(layouts: &'a mut Option<Layouts>, gpu: &Gpu) -> &'a Layouts {
        layouts.get_or_insert_with(|| Layouts::new(gpu))
    }

    pub fn pipeline(&mut self, gpu: &Gpu, key: &PipelineKey) -> wgpu::RenderPipeline {
        if let Some(pipeline) = self.pipelines.get(key) {
            return pipeline.clone();
        }
        let pipeline = self.create(gpu, key);
        self.pipelines.insert(*key, pipeline.clone());
        pipeline
    }

    fn create(&mut self, gpu: &Gpu, key: &PipelineKey) -> wgpu::RenderPipeline {
        let device = gpu.device();
        let PipelineKey {
            program,
            class,
            blend,
            topology,
            target,
        } = *key;
        let max_textures = TEXTURE_CLASSES[usize::from(class)];
        let needs_slot = target.samples > 1 || max_textures > 1;
        let module = self.modules.entry((program, class, needs_slot));
        let module = module.or_insert_with(|| {
            let mut wgsl = program.wgsl(max_textures);
            if !needs_slot {
                wgsl = wgsl.replace(USE_OF_SLOT, "");
            }
            device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("graphics"),
                source: wgpu::ShaderSource::Wgsl(wgsl.into()),
            })
        });

        let layouts = Self::layouts(&mut self.layouts, gpu);
        let groups = [
            Some(&layouts.uniforms),
            Some(&layouts.textures[usize::from(class)]),
            Some(&layouts.uniforms),
        ];
        let used = if program.is_dashed { 3 } else { 2 };
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("graphics"),
            bind_group_layouts: &groups[..used],
            immediate_size: 0,
        });
        let mut offset = 0;
        let mut attributes = Vec::new();
        for (location, format) in (0..).zip(program.format.attributes()) {
            attributes.extend(vertex_format(*format).map(|format| wgpu::VertexAttribute {
                format,
                offset,
                shader_location: location,
            }));
            offset += u64::from(format.size());
        }
        let blendable = wgpu::TextureFormatFeatureFlags::BLENDABLE;
        let can_blend = gpu.format_features(target.format).flags.contains(blendable);
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("graphics"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: offset,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &attributes,
                })],
            },
            primitive: wgpu::PrimitiveState {
                topology: primitive_topology(topology),
                ..Default::default()
            },
            depth_stencil: target.depth_stencil_state(),
            multisample: wgpu::MultisampleState {
                count: target.samples,
                ..Default::default()
            },
            fragment: Some(wgpu::FragmentState {
                module,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: target.format,
                    blend: blend.state().filter(|_| can_blend),
                    write_mask: target.color_writes(),
                })],
            }),
            multiview_mask: None,
            cache: None,
        })
    }

    /// The bind group for up to [`MAX_TEXTURES`] textures, which `binding` looks up by their slot if there is none yet.
    /// `white` fills the slots that are left.
    pub fn bind_textures<'a>(
        &mut self,
        gpu: &Gpu,
        keys: &[BindingKey],
        binding: impl Fn(usize) -> Option<&'a TextureBinding>,
        white: &'a TextureBinding,
    ) -> wgpu::BindGroup {
        let round = self.round;
        if let Some(cached) = self.bind_groups.get_mut(keys) {
            cached.last_asked = round;
            return cached.bind_group.clone();
        }
        let class = usize::from(texture_class(keys.len()));
        let entries: Vec<_> = (0..TEXTURE_CLASSES[class])
            .flat_map(|slot| {
                let bound = binding(slot).unwrap_or(white);
                let (view, sampler) = (&bound.view, &bound.sampler);
                [
                    wgpu::BindGroupEntry {
                        binding: slot as u32 * 2,
                        resource: wgpu::BindingResource::TextureView(view),
                    },
                    wgpu::BindGroupEntry {
                        binding: slot as u32 * 2 + 1,
                        resource: wgpu::BindingResource::Sampler(sampler),
                    },
                ]
            })
            .collect();
        let layout = &Self::layouts(&mut self.layouts, gpu).textures[class];
        let bind_group = gpu.device().create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("graphics textures"),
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

    /// Forgets bind groups that nobody asked for since the last call but one.
    pub fn release_bind_groups(&mut self) {
        let round = self.round;
        self.bind_groups
            .retain(|_, cached| round.wrapping_sub(cached.last_asked) < 2);
        self.round = round.wrapping_add(1);
    }
}

/// All backends allow dynamic offsets that are a multiple of this.
const STRIDE: usize = 256;
const UNIFORMS_SIZE: usize = size_of::<GlobalUniforms>();

/// The uniforms of everything that is drawn in one call. Those that stay the same are not uploaded again.
pub(super) struct Uniforms {
    buffer: MirroredBuffer,
    count: usize,
    bind_group: Option<wgpu::BindGroup>,
    patches: Patches,
}

impl Default for Uniforms {
    fn default() -> Self {
        Self {
            buffer: MirroredBuffer::new("graphics uniforms", wgpu::BufferUsages::UNIFORM),
            count: 0,
            bind_group: None,
            patches: Patches::default(),
        }
    }
}

impl Uniforms {
    /// Starts again with the first place.
    pub const fn rewind(&mut self) {
        self.count = 0;
    }

    /// Returns the dynamic offset.
    pub fn push(&mut self, uniforms: &impl bytemuck::NoUninit) -> u32 {
        let offset = self.count * STRIDE;
        self.count += 1;
        // The binding always has the same size, so the last place has to be complete.
        let mut bytes = [0; UNIFORMS_SIZE];
        let uniforms = bytemuck::bytes_of(uniforms);
        bytes[..uniforms.len()].copy_from_slice(uniforms);
        self.buffer.set(offset, &bytes);
        offset as u32
    }

    pub fn upload(
        &mut self,
        gpu: &Gpu,
        resources: &mut GpuResources,
        stats: &mut RenderStats,
        pipelines: &mut Pipelines,
    ) -> Result<(), RenderError> {
        let patches = &mut self.patches;
        let is_new = self.buffer.upload(gpu, resources, stats, patches)?;
        if let Some(commands) = patches.finish(gpu, resources, stats)? {
            gpu.queue().submit([commands]);
        }
        if let Some(buffer) = self.buffer.get().filter(|_| is_new) {
            let binding = wgpu::BufferBinding {
                buffer,
                offset: 0,
                size: wgpu::BufferSize::new(UNIFORMS_SIZE as u64),
            };
            let layout = &Pipelines::layouts(&mut pipelines.layouts, gpu).uniforms;
            let bind_group = gpu.device().create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("graphics uniforms"),
                layout,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::Buffer(binding),
                }],
            });
            self.bind_group = Some(bind_group);
        }
        Ok(())
    }

    pub const fn bind_group(&self) -> Option<&wgpu::BindGroup> {
        self.bind_group.as_ref()
    }
}

//! Compiled shaders and their pipelines.

use std::cell::RefCell;
use std::collections::HashMap;
use std::pin::Pin;
use std::task::{Context, Poll, Waker};

use rpixi_core::interface::{ContentId, ShaderOverrides, ShaderSource, State, Topology};

use super::Blend;
use super::geometry::VertexSlots;
use super::wgsl::{Declarations, Member, Variable};
use crate::batch::{TargetFormat, primitive_topology};
use crate::gpu::Gpu;

type Failure = Pin<Box<dyn Future<Output = Option<wgpu::Error>>>>;

enum Verdict {
    /// Browsers tell later whether something was valid.
    Waiting(Failure),
    Valid,
    Invalid(String),
}

/// Something that the GPU may reject because the application made a mistake.
pub(super) struct Checked<T> {
    value: T,
    verdict: RefCell<Verdict>,
}

impl<T> Checked<T> {
    fn new(gpu: &Gpu, create: impl FnOnce(&wgpu::Device) -> T) -> Self {
        let scope = gpu.device().push_error_scope(wgpu::ErrorFilter::Validation);
        let value = create(gpu.device());
        Self {
            value,
            verdict: RefCell::new(Verdict::Waiting(Box::pin(scope.pop()))),
        }
    }

    /// The error if it is known by now that there is one. Using something invalid would make the GPU reject all commands
    /// of a call.
    pub fn get(&self) -> Result<&T, String> {
        let mut verdict = self.verdict.borrow_mut();
        if let Verdict::Waiting(failure) = &mut *verdict {
            let mut context = Context::from_waker(Waker::noop());
            match failure.as_mut().poll(&mut context) {
                Poll::Ready(None) => *verdict = Verdict::Valid,
                Poll::Ready(Some(error)) => *verdict = Verdict::Invalid(error.to_string()),
                Poll::Pending => {}
            }
        }
        match &*verdict {
            Verdict::Invalid(error) => Err(error.clone()),
            _ => Ok(&self.value),
        }
    }
}

/// A resource variable of a shader.
#[derive(Clone, Debug)]
pub(super) struct Slot {
    pub variable: Variable,
    /// Bytes that a uniform buffer needs at least, if it could be computed.
    pub size: Option<u32>,
}

/// The bind groups for one way of using a program.
pub(super) struct Layout {
    /// Which uniforms have a dynamic offset, by their position among the slots.
    dynamic: u32,
    /// Identifies the first bind group layout. The others have the next numbers.
    pub id: u32,
    pub groups: Vec<wgpu::BindGroupLayout>,
    pipeline: wgpu::PipelineLayout,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) struct PipelineKey {
    pub layout: u32,
    pub vertices: VertexSlots,
    pub target: TargetFormat,
    pub blend: Blend,
    pub topology: Topology,
    pub indexed: bool,
    pub depth_test: bool,
    pub depth_write: bool,
    pub culling: bool,
    pub clockwise: bool,
    /// Bits of the `f32`.
    pub polygon_offset: u32,
    pub overrides: ShaderOverrides,
}

impl PipelineKey {
    pub fn set_state(&mut self, state: &State) {
        self.depth_test = state.depth_test;
        self.depth_write = state.depth_write;
        self.culling = state.culling;
        self.clockwise = state.clockwise_front_face;
        // In the browser, wgpu panics if it is not finite.
        let offset = Some(state.polygon_offset).filter(|offset| offset.is_finite());
        self.polygon_offset = offset.unwrap_or_default().to_bits();
    }
}

pub(super) struct Program {
    label: String,
    entry_points: [String; 2],
    module: Checked<wgpu::ShaderModule>,
    /// Sorted by group and binding.
    pub slots: Vec<Slot>,
    pub inputs: Vec<Member>,
    pub layouts: Vec<Layout>,
    pipelines: HashMap<PipelineKey, Checked<wgpu::RenderPipeline>>,
    pub last_used_ms: f64,
}

/// WebGL2 allows no more.
pub(super) const MAX_GROUPS: usize = 4;

fn binding_type(slot: &Slot, dynamic: bool) -> Result<wgpu::BindingType, String> {
    let Variable {
        name,
        address_space,
        ty,
        ..
    } = &slot.variable;
    if address_space == "uniform" {
        return Ok(wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: dynamic,
            min_binding_size: slot
                .size
                .and_then(|size| wgpu::BufferSize::new(size.into())),
        });
    }
    match ty.as_str() {
        "sampler" => {
            return Ok(wgpu::BindingType::Sampler(
                wgpu::SamplerBindingType::Filtering,
            ));
        }
        "sampler_comparison" => {
            return Ok(wgpu::BindingType::Sampler(
                wgpu::SamplerBindingType::Comparison,
            ));
        }
        _ => {}
    }
    let (kind, component) = ty
        .strip_suffix('>')
        .and_then(|ty| ty.split_once('<'))
        .unwrap_or((ty, ""));
    let (kind, is_depth) = match kind.strip_prefix("texture_depth_") {
        Some(kind) => (kind, true),
        None => (kind.strip_prefix("texture_").unwrap_or_default(), false),
    };
    let view_dimension = match kind {
        "2d" => wgpu::TextureViewDimension::D2,
        "2d_array" => wgpu::TextureViewDimension::D2Array,
        "3d" => wgpu::TextureViewDimension::D3,
        "cube" => wgpu::TextureViewDimension::Cube,
        _ => {
            return Err(format!(
                "`{name}` has the type {ty}, which is not supported"
            ));
        }
    };
    let sample_type = match component {
        _ if is_depth => wgpu::TextureSampleType::Depth,
        "u32" => wgpu::TextureSampleType::Uint,
        "i32" => wgpu::TextureSampleType::Sint,
        _ => wgpu::TextureSampleType::Float { filterable: true },
    };
    Ok(wgpu::BindingType::Texture {
        sample_type,
        view_dimension,
        multisampled: false,
    })
}

impl Program {
    fn new(gpu: &Gpu, source: &ShaderSource) -> Self {
        let declarations = Declarations::parse(source.wgsl());
        let mut slots: Vec<_> = declarations
            .variables
            .iter()
            .map(|variable| Slot {
                size: declarations.size_of(&variable.ty),
                variable: variable.clone(),
            })
            .collect();
        slots.sort_by_key(|slot| (slot.variable.group, slot.variable.binding));
        let inputs = declarations.inputs(source.vertex_entry());
        let descriptor = wgpu::ShaderModuleDescriptor {
            label: Some(source.label()),
            source: wgpu::ShaderSource::Wgsl(source.wgsl().into()),
        };
        Self {
            label: source.label().to_owned(),
            entry_points: [source.vertex_entry(), source.fragment_entry()].map(str::to_owned),
            module: Checked::new(gpu, |device| device.create_shader_module(descriptor)),
            slots,
            inputs: inputs.into_iter().cloned().collect(),
            layouts: Vec::new(),
            pipelines: HashMap::new(),
            last_used_ms: 0.0,
        }
    }

    /// Position of the layout in which the slots of `dynamic` have dynamic offsets.
    pub fn layout(&mut self, gpu: &Gpu, next_id: &mut u32, dynamic: u32) -> Result<usize, String> {
        let known = self.layouts.iter();
        if let Some(position) = known.clone().position(|layout| layout.dynamic == dynamic) {
            return Ok(position);
        }
        self.module.get()?;
        let count = match self.slots.last() {
            Some(slot) => slot.variable.group as usize + 1,
            None => 0,
        };
        if count > MAX_GROUPS {
            return Err(format!("group {} is higher than allowed", count - 1));
        }
        let mut entries: [Vec<wgpu::BindGroupLayoutEntry>; MAX_GROUPS] = Default::default();
        for (index, slot) in self.slots.iter().enumerate() {
            let is_dynamic = dynamic >> index & 1 == 1;
            entries[slot.variable.group as usize].push(wgpu::BindGroupLayoutEntry {
                binding: slot.variable.binding,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: binding_type(slot, is_dynamic)?,
                count: None,
            });
        }
        let device = gpu.device();
        let groups: Vec<_> = entries[..count]
            .iter()
            .map(|entries| {
                device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                    label: Some(&self.label),
                    entries,
                })
            })
            .collect();
        let used: Vec<_> = groups.iter().map(Some).collect();
        let pipeline = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some(&self.label),
            bind_group_layouts: &used,
            immediate_size: 0,
        });
        let id = *next_id;
        *next_id += count as u32 + 1;
        self.layouts.push(Layout {
            dynamic,
            id,
            groups,
            pipeline,
        });
        Ok(self.layouts.len() - 1)
    }

    pub fn pipeline(
        &mut self,
        gpu: &Gpu,
        layout: usize,
        key: &PipelineKey,
    ) -> Result<wgpu::RenderPipeline, String> {
        if let Some(pipeline) = self.pipelines.get(key) {
            return pipeline.get().cloned();
        }
        // Browsers throw an exception for them.
        let mut overrides = key.overrides.values().iter();
        if let Some((name, value)) = overrides.find(|(_, value)| !value.is_finite()) {
            return Err(format!("the constant `{name}` cannot be {value}"));
        }
        let constants = key.overrides.values().iter();
        let constants: Vec<_> = constants
            .map(|(name, value)| (name.as_str(), *value))
            .collect();
        let compilation_options = wgpu::PipelineCompilationOptions {
            constants: &constants,
            ..Default::default()
        };
        let module = self.module.get()?;
        let layout = &self.layouts[layout].pipeline;
        let [vertex_entry, fragment_entry] = &self.entry_points;
        let topology = primitive_topology(key.topology);
        let mut depth_stencil = key.target.depth_stencil_state();
        if let Some(state) = &mut depth_stencil {
            // Without the test nothing is written either, as in WebGL. PixiJS writes with WebGPU, and flat content then
            // hides what has depth.
            if key.depth_test {
                state.depth_compare = Some(wgpu::CompareFunction::Less);
                state.depth_write_enabled = Some(key.depth_write);
            }
            // Other topologies cannot have one.
            if topology.is_triangles() {
                state.bias.slope_scale = f32::from_bits(key.polygon_offset);
            }
        }
        let vertices = key.vertices.layouts();
        let descriptor = wgpu::RenderPipelineDescriptor {
            label: Some(&self.label),
            layout: Some(layout),
            vertex: wgpu::VertexState {
                module,
                entry_point: Some(vertex_entry),
                compilation_options: compilation_options.clone(),
                buffers: &vertices,
            },
            primitive: wgpu::PrimitiveState {
                topology,
                strip_index_format: (topology.is_strip() && key.indexed)
                    .then_some(wgpu::IndexFormat::Uint32),
                front_face: if key.clockwise {
                    wgpu::FrontFace::Cw
                } else {
                    wgpu::FrontFace::Ccw
                },
                cull_mode: key.culling.then_some(wgpu::Face::Back),
                ..Default::default()
            },
            depth_stencil,
            multisample: wgpu::MultisampleState {
                count: key.target.samples,
                ..Default::default()
            },
            fragment: Some(wgpu::FragmentState {
                module,
                entry_point: Some(fragment_entry),
                compilation_options,
                targets: &[Some(wgpu::ColorTargetState {
                    format: key.target.format,
                    blend: key.blend.state(),
                    write_mask: key.target.color_writes(),
                })],
            }),
            multiview_mask: None,
            cache: None,
        };
        let pipeline = Checked::new(gpu, |device| device.create_render_pipeline(&descriptor));
        let result = pipeline.get().cloned();
        self.pipelines.insert(key.clone(), pipeline);
        result
    }
}

#[derive(Default)]
pub(super) struct Programs {
    programs: HashMap<ContentId, Program>,
    pub next_layout: u32,
}

impl Programs {
    pub fn get(&mut self, gpu: &Gpu, source: &ShaderSource) -> (&mut Program, &mut u32) {
        let program = self
            .programs
            .entry(source.id())
            .or_insert_with(|| Program::new(gpu, source));
        (program, &mut self.next_layout)
    }

    pub fn release_idle(&mut self, before_ms: f64) {
        self.programs
            .retain(|_, program| program.last_used_ms >= before_ms);
    }
}

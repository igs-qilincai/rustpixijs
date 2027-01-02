//! Compiled shaders and their pipelines.

use std::cell::{OnceCell, RefCell};
use std::pin::{Pin, pin};
use std::task::{Context, Poll, Waker};

use rpixi_core::interface::{ContentId, ShaderOverrides, ShaderSource, State, Topology};

use super::Blend;
use super::geometry::VertexSlots;
use super::wgsl::{Declarations, Member, UNIFORM_UNIT, Variable, fill_uniforms};
use crate::batch::{TargetFormat, primitive_topology};
use crate::gpu::Gpu;
use crate::hash::IdMap;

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
    /// Matching sampler index for a WebGL2 depth read through a float view.
    depth_sampler: OnceCell<Option<usize>>,
    /// Bytes that a uniform has in the source, if it could be computed. What is bound has a multiple of
    /// [`UNIFORM_UNIT`].
    pub size: Option<u32>,
    /// Shared by the layout and the draw-time checks. Uniform offsets depend on the layout.
    binding: Result<wgpu::BindingType, String>,
}

/// The bind groups for one way of using a program.
pub(super) struct Layout {
    /// Which uniforms have a dynamic offset, by their position among the slots.
    dynamic: u32,
    /// Depth images exposed as float textures and their nearest samplers.
    nearest: u32,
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
    outputs: Option<[Option<Output>; 4]>,
    pub layouts: Vec<Layout>,
    pipelines: IdMap<PipelineKey, Checked<wgpu::RenderPipeline>>,
    pub last_used_ms: f64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Output {
    Float,
    Uint,
    Sint,
}

impl Output {
    fn of_type(declarations: &Declarations, ty: &str) -> Option<Self> {
        let scalar = ty
            .strip_prefix("vec")
            .and_then(|other| other.get(1..))
            .unwrap_or(ty);
        let scalar = match scalar.strip_prefix('<').and_then(|s| s.strip_suffix('>')) {
            Some(component) => declarations.resolve(component.trim_end_matches(',')),
            None => scalar,
        };
        Some(match scalar {
            "f" | "h" | "f32" | "f16" => Self::Float,
            "i" | "i32" => Self::Sint,
            "u" | "u32" => Self::Uint,
            _ => return None,
        })
    }

    fn of_format(format: wgpu::TextureFormat) -> Self {
        match format.sample_type(None, None) {
            Some(wgpu::TextureSampleType::Uint) => Self::Uint,
            Some(wgpu::TextureSampleType::Sint) => Self::Sint,
            _ => Self::Float,
        }
    }
}

/// WebGL2 allows no more.
pub(super) const MAX_GROUPS: usize = 4;

fn binding_type(
    variable: &Variable,
    size: Option<u32>,
    is_too_small: bool,
) -> Result<wgpu::BindingType, String> {
    let Variable {
        name,
        address_space,
        ty,
        ..
    } = variable;
    if address_space == "uniform" {
        if is_too_small {
            return Err(format!(
                "`{name}` is a `{ty}`, but WebGL2 needs uniforms with a multiple of {UNIFORM_UNIT} bytes: put it into a \
                 struct, which is filled up"
            ));
        }
        return Ok(wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: size
                .and_then(|size| size.checked_next_multiple_of(UNIFORM_UNIT))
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

impl Slot {
    /// Only the first WebGL2 depth binding has to check the shader body.
    pub fn depth_sampler(&self, source: &str, slots: &[Self]) -> Option<usize> {
        *self.depth_sampler.get_or_init(|| {
            let name = self.variable.name.as_str();
            let index = slots.iter().position(|s| {
                s.variable.ty == "sampler" && s.variable.name.strip_suffix("Sampler") == Some(name)
            })?;
            super::wgsl::samples_depth(source, name).then_some(index)
        })
    }

    /// Without a sampler all texture accesses are loads or queries. In that
    /// case wgpu's inferred layout permits a depth view as a float texture.
    /// WebGL2 needs an explicit nearest sampler for depth, even on texel fetches.
    fn loads_only(&mut self) {
        if let Ok(wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable },
            ..
        }) = &mut self.binding
        {
            *filterable = false;
        }
    }

    fn new(variable: Variable, size: Option<u32>, is_too_small: bool) -> Self {
        let binding = binding_type(&variable, size, is_too_small);
        Self {
            variable,
            depth_sampler: OnceCell::new(),
            size,
            binding,
        }
    }

    fn layout_type(&self, dynamic: bool, nearest: bool) -> Result<wgpu::BindingType, String> {
        let mut ty = self.binding.clone()?;
        if nearest {
            match &mut ty {
                wgpu::BindingType::Sampler(mode)
                    if *mode == wgpu::SamplerBindingType::Filtering =>
                {
                    *mode = wgpu::SamplerBindingType::NonFiltering
                }
                wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable },
                    ..
                } => *filterable = false,
                _ => {}
            }
        }
        if let wgpu::BindingType::Buffer {
            has_dynamic_offset, ..
        } = &mut ty
        {
            *has_dynamic_offset = dynamic;
        }
        Ok(ty)
    }

    pub fn check_raw_texture(
        &self,
        texture: &wgpu::Texture,
        features: wgpu::Features,
    ) -> Result<(), String> {
        // A raw view might select one array layer, a cube or a single aspect.
        // wgpu exposes the texture behind it, but not the descriptor used for that view.
        let name = &self.variable.name;
        if !texture
            .usage()
            .contains(wgpu::TextureUsages::TEXTURE_BINDING)
            || texture.sample_count() != 1
        {
            return Err(format!(
                "`{name}` needs a single-sampled texture with TEXTURE_BINDING"
            ));
        }
        if let Ok(wgpu::BindingType::Texture { view_dimension, .. }) = &self.binding {
            let enough_layers = *view_dimension != wgpu::TextureViewDimension::Cube
                || texture.depth_or_array_layers() >= 6;
            if texture.dimension() != view_dimension.compatible_texture_dimension()
                || texture
                    .texture_binding_view_dimension()
                    .is_some_and(|fixed| fixed != *view_dimension)
                || !enough_layers
            {
                return Err(format!("`{name}` needs a {view_dimension:?} view"));
            }
        }
        self.check_texture(texture.format(), None, features)
    }

    /// Reject mismatches before creating a bind group. In browsers the device might otherwise
    /// only report the error long after the call that supplied the texture.
    pub fn check_texture(
        &self,
        format: wgpu::TextureFormat,
        dimension: Option<wgpu::TextureViewDimension>,
        features: wgpu::Features,
    ) -> Result<(), String> {
        self.check_view(format, dimension, features, false)
    }

    pub fn check_view(
        &self,
        format: wgpu::TextureFormat,
        dimension: Option<wgpu::TextureViewDimension>,
        features: wgpu::Features,
        nearest: bool,
    ) -> Result<(), String> {
        let name = &self.variable.name;
        let wgpu::BindingType::Texture {
            sample_type,
            view_dimension,
            ..
        } = self.layout_type(false, nearest)?
        else {
            return Err(format!(
                "`{name}` has another type than the texture given for it"
            ));
        };
        if let Some(actual) = dimension
            && actual != view_dimension
        {
            return Err(format!(
                "`{name}` needs a {view_dimension:?} view, got {actual:?}"
            ));
        }
        let matches = |aspect| {
            use wgpu::TextureSampleType::{Depth, Float};
            let actual = format
                .aspect_specific_format(aspect)
                .and_then(|resolved| resolved.sample_type(Some(aspect), Some(features)));
            actual == Some(sample_type)
                || matches!(
                    (sample_type, actual),
                    (Float { filterable: false }, Some(Float { .. } | Depth))
                )
        };
        let compatible = if dimension.is_none() && format.is_combined_depth_stencil_format() {
            matches(wgpu::TextureAspect::DepthOnly) || matches(wgpu::TextureAspect::StencilOnly)
        } else if dimension.is_none() && format.is_multi_planar_format() {
            matches(wgpu::TextureAspect::Plane0) || matches(wgpu::TextureAspect::Plane1)
        } else {
            matches(wgpu::TextureAspect::All)
        };
        if !compatible {
            return Err(format!(
                "`{name}` needs {sample_type:?} samples, got {format:?}"
            ));
        }
        Ok(())
    }

    pub fn check_sampler(&self, comparison: bool) -> Result<(), String> {
        let expected = if comparison {
            "sampler_comparison"
        } else {
            "sampler"
        };
        if self.variable.ty != expected {
            return Err(format!(
                "`{}` needs {}, got {expected}",
                self.variable.name, self.variable.ty
            ));
        }
        Ok(())
    }
}

/// Adds what is wrong and in which line. Only browsers with WebGPU have that in the error itself, and there this is not
/// known at once.
fn with_details(mut error: String, module: &wgpu::ShaderModule) -> String {
    let info = pin!(module.get_compilation_info());
    let mut context = Context::from_waker(Waker::noop());
    if let Poll::Ready(info) = info.poll(&mut context) {
        for message in info.messages {
            error.push('\n');
            error.push_str(message.message.trim());
        }
    }
    error
}

impl Program {
    /// Last output that can reach an attachment. Keep one slot for draws
    /// with no color writes, and all slots when reflection needs diagnostics.
    pub(super) fn color_count(&self, limit: usize) -> usize {
        let Some(outputs) = self.outputs else {
            return limit;
        };
        outputs[..limit]
            .iter()
            .rposition(Option::is_some)
            .map_or(1, |last| last + 1)
    }

    fn new(gpu: &Gpu, source: &ShaderSource) -> Self {
        let (wgsl, declarations) = fill_uniforms(source.wgsl());
        let mut slots: Vec<_> = declarations
            .variables
            .iter()
            .map(|variable| {
                Slot::new(
                    variable.clone(),
                    declarations.size_of(&variable.ty),
                    variable.address_space == "uniform" && declarations.is_too_small(&variable.ty),
                )
            })
            .collect();
        slots.sort_by_key(|slot| (slot.variable.group, slot.variable.binding));
        if !gpu.is_gl()
            && !slots
                .iter()
                .any(|slot| matches!(slot.binding, Ok(wgpu::BindingType::Sampler(_))))
        {
            for slot in &mut slots {
                slot.loads_only();
            }
        }
        for slot in &slots {
            let Variable { name, ty, .. } = &slot.variable;
            if slot.variable.address_space == "uniform" && declarations.has_narrow_columns(ty) {
                let label = source.label();
                log::warn!(
                    "`{name}` in the shader `{label}` has a matrix with two rows, which WebGL2 reads from the wrong \
                     places; vec4f works everywhere"
                );
            }
        }
        let inputs = declarations.inputs(source.vertex_entry());
        let outputs = declarations
            .outputs(source.fragment_entry())
            .and_then(|locations| {
                let mut outputs = [None; 4];
                for (location, ty) in locations {
                    if let Some(output) = outputs.get_mut(location as usize) {
                        *output = Some(Output::of_type(&declarations, ty)?);
                    }
                }
                Some(outputs)
            });
        let descriptor = wgpu::ShaderModuleDescriptor {
            label: Some(source.label()),
            source: wgpu::ShaderSource::Wgsl(wgsl),
        };
        Self {
            label: source.label().to_owned(),
            entry_points: [source.vertex_entry(), source.fragment_entry()].map(str::to_owned),
            module: Checked::new(gpu, |device| device.create_shader_module(descriptor)),
            slots,
            inputs: inputs.into_iter().cloned().collect(),
            outputs,
            layouts: Vec::new(),
            pipelines: IdMap::default(),
            last_used_ms: 0.0,
        }
    }

    fn module(&self) -> Result<&wgpu::ShaderModule, String> {
        let details = |error| with_details(error, &self.module.value);
        self.module.get().map_err(details)
    }

    /// Position of the layout in which the slots of `dynamic` have dynamic offsets.
    pub fn layout(
        &mut self,
        gpu: &Gpu,
        next_id: &mut u32,
        dynamic: u32,
        nearest: u32,
    ) -> Result<usize, String> {
        let known = self.layouts.iter();
        if let Some(position) = known
            .clone()
            .position(|layout| layout.dynamic == dynamic && layout.nearest == nearest)
        {
            return Ok(position);
        }
        self.module()?;
        let count = match self.slots.last() {
            Some(slot) => slot.variable.group as usize + 1,
            None => 0,
        };
        if count > MAX_GROUPS {
            return Err(format!("group {} is higher than allowed", count - 1));
        }
        let mut entries: [Vec<wgpu::BindGroupLayoutEntry>; MAX_GROUPS] = Default::default();
        for (index, slot) in self.slots.iter().enumerate() {
            let is_dynamic = index < 32 && dynamic >> index & 1 == 1;
            entries[slot.variable.group as usize].push(wgpu::BindGroupLayoutEntry {
                binding: slot.variable.binding,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: slot.layout_type(is_dynamic, index < 32 && nearest >> index & 1 == 1)?,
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
            nearest,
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
            // The pipeline of a broken module only says that the module is broken.
            let cause = |error| self.module().err().unwrap_or(error);
            return pipeline.get().cloned().map_err(cause);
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
        let module = self.module()?;
        if self.outputs.is_none() && key.target.colors[1].is_some() {
            return Err(
                "multiple color attachments need literal fragment locations and known scalar types"
                    .into(),
            );
        }
        let mut output_mask = 0;
        for (index, slot) in key.target.colors.iter().enumerate() {
            if let Some(format) = *slot
                && let Some(kind) = self.outputs.and_then(|outputs| outputs[index])
            {
                if kind != Output::of_format(format) {
                    return Err(format!(
                        "fragment output {index} ({kind:?}) is incompatible with {format:?}"
                    ));
                }
                output_mask |= 1 << index;
            }
        }
        // Preserve the original single-target path for shaders using a constant
        // expression as a location, beyond this lightweight parser.
        if self.outputs.is_none() && key.target.colors[0].is_some() {
            output_mask = 1;
        }
        let colors = key.target.color_states(gpu, key.blend, output_mask);
        if colors.len() > 1
            && !gpu
                .adapter()
                .get_downlevel_capabilities()
                .flags
                .contains(wgpu::DownlevelFlags::INDEPENDENT_BLEND)
            && colors.iter().flatten().any(|other| {
                colors[0].as_ref().is_some_and(|first| {
                    first.write_mask != other.write_mask || first.blend != other.blend
                })
            })
        {
            return Err(
                "the device cannot vary blending or write masks between color attachments".into(),
            );
        }
        let layout = &self.layouts[layout].pipeline;
        let [vertex_entry, fragment_entry] = &self.entry_points;
        let topology = primitive_topology(key.topology);
        let mut depth_stencil = key.target.depth_stencil_state();
        if let Some(state) = &mut depth_stencil {
            // Without the test nothing is written either, as in WebGL. PixiJS writes with WebGPU, and flat content then
            // hides what has depth.
            if key.depth_test {
                state.depth_compare = Some(wgpu::CompareFunction::Less);
                state.depth_write_enabled = Some(key.depth_write && !key.target.depth_read_only);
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
                targets: &colors,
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
    programs: IdMap<ContentId, Program>,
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

    pub fn release_idle(&mut self, now_ms: f64, max_idle_ms: f64) {
        self.programs.retain(|_, program| {
            !crate::registry::expired(now_ms, program.last_used_ms, max_idle_ms)
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slot(ty: &str) -> Slot {
        Slot::new(
            Variable {
                name: "image".into(),
                group: 1,
                binding: 2,
                address_space: String::new(),
                ty: ty.into(),
            },
            None,
            false,
        )
    }

    #[test]
    fn loading_without_a_sampler_accepts_depth_and_float_views() {
        use wgpu::TextureFormat as F;
        let mut image = slot("texture_2d<f32>");
        image.loads_only();
        let check = |format| {
            image.check_texture(
                format,
                Some(wgpu::TextureViewDimension::D2),
                wgpu::Features::empty(),
            )
        };
        for format in [F::R32Float, F::Rgba8Unorm, F::Depth24Plus, F::Depth32Float] {
            check(format).unwrap();
        }
        for format in [F::R32Uint, F::R32Sint, F::Stencil8, F::Depth24PlusStencil8] {
            assert!(check(format).is_err());
        }
    }

    #[test]
    fn raw_depth_stencil_views_can_bind_either_aspect() {
        use wgpu::TextureFormat as F;
        for format in [F::Depth24PlusStencil8, F::Depth32FloatStencil8] {
            for (ty, allowed) in [
                ("texture_depth_2d", true),
                ("texture_2d<u32>", true),
                ("texture_2d<i32>", false),
                ("texture_2d<f32>", false),
            ] {
                let check = |view| slot(ty).check_texture(format, view, wgpu::Features::empty());
                assert_eq!(check(None).is_ok(), allowed);
                assert!(check(Some(wgpu::TextureViewDimension::D2)).is_err());
            }
        }
    }

    #[test]
    fn raw_plane_views_have_the_sample_type_of_the_resolved_format() {
        for format in [wgpu::TextureFormat::NV12, wgpu::TextureFormat::P010] {
            let check = |ty| slot(ty).check_texture(format, None, wgpu::Features::empty());
            assert!(check("texture_2d<f32>").is_ok());
            assert!(check("texture_2d<u32>").is_err());
        }
    }

    #[test]
    fn texture_types_must_match_the_view_and_sample_type() {
        use wgpu::TextureFormat as F;
        use wgpu::TextureViewDimension::{Cube, D2, D2Array, D3};
        let none = wgpu::Features::empty();
        let formats = [
            ("texture_2d<u32>", F::Rgba32Uint, D2),
            ("texture_2d_array<i32>", F::Rg8Sint, D2Array),
            ("texture_cube<f32>", F::Rg11b10Ufloat, Cube),
            ("texture_3d<f32>", F::R16Float, D3),
        ];
        for (expected, _, _) in formats {
            for (ty, actual, view) in formats {
                let result = slot(expected).check_texture(actual, Some(view), none);
                assert_eq!(result.is_ok(), expected == ty);
            }
        }
        let image = slot("texture_2d<u32>");
        assert!(image.check_texture(F::R8Sint, Some(D2), none).is_err());
        assert!(image.check_texture(F::R8Unorm, Some(D2), none).is_err());
        let float = slot("texture_2d<f32>");
        assert!(float.check_texture(F::R32Float, Some(D2), none).is_err());
        float
            .check_texture(F::R32Float, Some(D2), wgpu::Features::FLOAT32_FILTERABLE)
            .unwrap();
        for compare in [false, true] {
            assert_eq!(slot("sampler").check_sampler(compare).is_ok(), !compare);
            assert_eq!(
                slot("sampler_comparison").check_sampler(compare).is_ok(),
                compare
            );
        }
    }
}

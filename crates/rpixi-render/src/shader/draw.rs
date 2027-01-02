//! Draws geometry with a shader of the application or of a pipe.

use rpixi_core::interface::{
    BlendMode, Buffer, BufferUsage, Geometry, RenderError, Shader, ShaderResource, State,
    TextureAspect, UniformGroup,
};
use rpixi_core::math::Matrix;

use super::bindings::{BindGroupKey, BindGroups, Buffers, GIVEN, MAX_UNIFORM_SIZE};
use super::geometry::{SlotSource, VertexSlots, draw_range};
use super::program::{MAX_GROUPS, PipelineKey, Programs};
use super::wgsl::UNIFORM_UNIT;
use super::{Blend, GlobalUniforms, columns, premultiplied};
use crate::batch::TargetFormat;
use crate::gpu::Gpu;
use crate::registry::{CustomItem, DrawPass, GpuResources, Handle, PipeContext, TargetInfo};
use crate::stats::RenderStats;

/// An adapter can allow filtering one of the float formats without allowing all of them.
/// Only use these effective features when asking for the sample type of this format.
fn sampling_features(gpu: &Gpu, format: wgpu::TextureFormat) -> wgpu::Features {
    let mut features = gpu.features();
    if features.contains(wgpu::Features::TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES)
        && format.sample_type(None, Some(features))
            == Some(wgpu::TextureSampleType::Float { filterable: false })
        && gpu
            .adapter()
            .get_texture_format_features(format)
            .flags
            .contains(wgpu::TextureFormatFeatureFlags::FILTERABLE)
    {
        features |= wgpu::Features::FLOAT32_FILTERABLE;
    }
    features
}

/// What meshes have for themselves, laid out like the struct of the same name in PixiJS.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct LocalUniforms {
    transform: [[f32; 4]; 3],
    color: [f32; 4],
    round_pixels: f32,
    padding: [f32; 3],
}

/// The declaration of [`LocalUniforms`] in WGSL, bound as `localUniforms`.
pub const LOCAL_UNIFORMS_WGSL: &str = "\
struct LocalUniforms {
    uTransformMatrix: mat3x3f,
    uColor: vec4f,
    uRound: f32,
}
@group(1) @binding(0) var<uniform> localUniforms: LocalUniforms;
";

impl LocalUniforms {
    pub fn new(transform: &Matrix, tint: [u8; 3], alpha: f32, round_pixels: bool) -> Self {
        Self {
            transform: columns(transform),
            color: premultiplied(tint, alpha),
            round_pixels: f32::from(u8::from(round_pixels)),
            padding: [0.0; 3],
        }
    }
}

/// Something for a shader that the application does not set, and that differs from one instruction to the next.
#[derive(Clone, Copy, Debug)]
pub enum ShaderInput<'a> {
    /// The bytes of a uniform struct.
    Uniforms(&'a [u8]),
    /// A part of a buffer that several shaders share.
    Buffer {
        buffer: &'a Buffer,
        /// A multiple of `min_uniform_buffer_offset_alignment` in [`Gpu::limits`](crate::gpu::Gpu::limits), which is
        /// at most 256.
        offset: usize,
        /// `None` for everything after `offset`.
        size: Option<usize>,
    },
    /// A raw view. On WebGL2 the caller must use the same mip range for all bindings of
    /// a given texture in one draw. Raw views do not expose their subresource ranges.
    Texture(&'a wgpu::TextureView),
    Sampler(&'a wgpu::Sampler),
}

impl<'a> ShaderInput<'a> {
    /// Buffers are bound in the same way, no matter who gives them.
    const fn of_buffer(resource: &'a ShaderResource) -> Option<Self> {
        let (buffer, offset, size) = match resource {
            ShaderResource::Buffer(buffer) => (buffer, 0, None),
            ShaderResource::BufferRange {
                buffer,
                offset,
                size,
            } => (buffer, *offset, *size),
            _ => return None,
        };
        Some(Self::Buffer {
            buffer,
            offset,
            size,
        })
    }
}

/// A geometry, the shader to draw it with, and everything around them.
///
/// Resources are found by the names of the variables in the shader: first in `inputs`, then in [`Shader::resources`].
/// Attributes are found by the names of the inputs of the vertex shader. What the shader does not declare is ignored.
#[derive(Clone, Copy, Debug)]
pub struct ShaderCall<'a> {
    pub shader: &'a Shader,
    pub geometry: &'a Geometry,
    pub state: State,
    /// Whether the shader returns colors that are not multiplied by alpha.
    pub straight_alpha: bool,
    pub inputs: &'a [(&'a str, ShaderInput<'a>)],
    /// The first index, or vertex if there are no indices.
    pub start: u32,
    /// Replaces [`Geometry::count`].
    pub count: Option<u32>,
}

impl<'a> ShaderCall<'a> {
    pub const fn new(shader: &'a Shader, geometry: &'a Geometry) -> Self {
        Self {
            shader,
            geometry,
            state: State::DEFAULT_2D,
            straight_alpha: false,
            inputs: &[],
            start: 0,
            count: None,
        }
    }
}

/// Everything on the GPU that a [`ShaderCall`] needs. Only valid during the call of the renderer that prepared it.
#[derive(Clone, Debug)]
pub struct PreparedShader {
    pipeline: wgpu::RenderPipeline,
    groups: [Option<wgpu::BindGroup>; MAX_GROUPS],
    /// Dynamic offsets of each group.
    offsets: [Vec<u32>; MAX_GROUPS],
    vertices: Vec<(wgpu::Buffer, u64)>,
    indices: Option<wgpu::Buffer>,
    range: std::ops::Range<u32>,
    instances: u32,
    stencil_reference: u32,
}

impl PreparedShader {
    pub fn draw(&self, pass: &mut wgpu::RenderPass<'_>, stats: &mut RenderStats) {
        pass.set_pipeline(&self.pipeline);
        pass.set_stencil_reference(self.stencil_reference);
        self.record(pass, stats);
    }

    pub(crate) fn draw_in_pass(&self, pass: &mut DrawPass<'_>, stats: &mut RenderStats) {
        pass.set_pipeline(&self.pipeline);
        pass.set_stencil_reference(self.stencil_reference);
        self.record(pass, stats);
    }

    fn record<'a>(&self, pass: &mut impl wgpu::util::RenderEncoder<'a>, stats: &mut RenderStats) {
        for (index, (group, offsets)) in (0..).zip(self.groups.iter().zip(&self.offsets)) {
            if let Some(group) = group {
                pass.set_bind_group(index, Some(group), offsets);
            }
        }
        for (slot, (buffer, offset)) in (0..).zip(&self.vertices) {
            pass.set_vertex_buffer(slot, Some(buffer.slice(*offset..)));
        }
        let instances = 0..self.instances;
        match &self.indices {
            Some(indices) => {
                pass.set_index_buffer(indices.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(self.range.clone(), 0, instances);
            }
            None => pass.draw(self.range.clone(), instances),
        }
        stats.draw_calls += 1;
    }
}

/// Everything that was created for shaders, shared by all pipes.
#[derive(Default)]
pub struct Shaders {
    programs: Programs,
    buffers: Buffers,
    bind_groups: BindGroups,
    // Kept to not allocate them for every instruction.
    sources: Vec<SlotSource>,
    vertices: VertexSlots,
    key: BindGroupKey,
}

/// What is bound to a slot.
enum Bound<'a> {
    Buffer {
        owner: Option<&'a UniformGroup>,
        buffer: wgpu::Buffer,
        offset: u64,
        size: u64,
    },
    Texture(wgpu::TextureView),
    Sampler(wgpu::Sampler),
    /// Positions in the key.
    GivenTexture(usize),
    GivenSampler(usize),
}

impl Shaders {
    pub(crate) fn color_count(
        &mut self,
        gpu: &Gpu,
        shader: &rpixi_core::interface::Shader,
        limit: usize,
    ) -> usize {
        self.programs.get(gpu, &shader.source).0.color_count(limit)
    }

    /// Uploads what was collected for the current call.
    pub(crate) fn flush(&mut self, gpu: &Gpu, resources: &GpuResources, stats: &mut RenderStats) {
        self.buffers.flush(gpu, resources, stats);
        // So that nothing outlives its bind group here.
        self.key.views.clear();
        self.key.samplers.clear();
    }

    /// The current frame can use the last copy of a uniform group. Free it only after submission.
    pub(crate) fn end_call(&mut self, resources: &mut GpuResources) {
        let sweep = self.bind_groups.end_call();
        self.buffers.end_call(resources, sweep);
    }

    pub(crate) fn release_idle(&mut self, resources: &mut GpuResources, max_idle_ms: Option<f64>) {
        self.buffers.release_idle(resources, max_idle_ms);
        if let Some(max) = max_idle_ms {
            let now = resources.time().now_ms();
            self.bind_groups.release_idle(now, max);
            self.programs.release_idle(now, max);
        }
    }

    pub(crate) fn clear(&mut self) {
        *self = Self::default();
    }
}

/// WebGL2 stores BASE_LEVEL and MAX_LEVEL on the texture, across all texture units.
/// Follow the GPU object, as two library ids can refer to the same external image.
#[derive(Default)]
struct GlViews(Vec<(wgpu::Texture, std::ops::Range<u32>)>);

impl GlViews {
    fn check(
        &mut self,
        image: &wgpu::Texture,
        resource: Option<&ShaderResource>,
    ) -> Result<(), String> {
        let view = match resource {
            Some(ShaderResource::TextureView { view, .. }) => *view,
            _ => Default::default(),
        };
        if view.aspect == TextureAspect::StencilOnly {
            return Err("WebGL2 cannot sample the stencil aspect".into());
        }
        if image.mip_level_count() > 1 {
            let first = view.base_mip_level;
            let end = view
                .mip_level_count
                .map_or(image.mip_level_count(), |n| first.saturating_add(n));
            let range = first..end;
            if self
                .0
                .iter()
                .any(|(other, levels)| other == image && *levels != range)
            {
                return Err(
                    "WebGL2 cannot sample two mip ranges of one texture in the same draw".into(),
                );
            }
            self.0.push((image.clone(), range));
        }
        Ok(())
    }
}

impl PipeContext<'_> {
    /// Uploads and creates what is needed to draw a geometry with a shader. The place to call it is
    /// [`CustomPipe::prepare`](crate::registry::CustomPipe::prepare); it only takes long the first time.
    ///
    /// `None` if there is nothing to draw or a texture cannot be used now. Fails if the shader does not compile, or if
    /// something is missing or does not fit.
    pub fn prepare_shader(
        &mut self,
        call: &ShaderCall<'_>,
        target: &TargetInfo,
    ) -> Result<Option<PreparedShader>, RenderError> {
        let (range, instances) = draw_range(call.geometry, call.start, call.count);
        if range.is_empty() || instances == 0 {
            return Ok(None);
        }
        self.prepare_range(call, target, range, instances)
            .map_err(|reason| {
                let label = call.shader.source.label();
                RenderError::Gpu(format!("shader `{label}`: {reason}"))
            })
    }

    fn prepare_range(
        &mut self,
        call: &ShaderCall<'_>,
        target: &TargetInfo,
        range: std::ops::Range<u32>,
        instances: u32,
    ) -> Result<Option<PreparedShader>, String> {
        let Shaders {
            programs,
            buffers,
            bind_groups,
            sources,
            vertices,
            key: group_key,
        } = &mut *self.shaders;
        let now = self.resources.time().now_ms();
        let (program, next_layout) = programs.get(self.gpu, &call.shader.source);
        program.last_used_ms = now;

        let input = |name: &str| {
            let mut inputs = call.inputs.iter();
            let found = inputs.find(|(other, _)| *other == name);
            found.map(|(_, input)| *input)
        };
        let mut dynamic = 0;
        let mut nearest = 0;
        for (index, slot) in program.slots.iter().enumerate() {
            let name = slot.variable.name.as_str();
            let supplied = input(name);
            if self.gpu.is_gl()
                && slot.variable.ty == "texture_2d<f32>"
                && supplied.is_none()
                && let Some(ShaderResource::TextureView { view, .. }) = call.shader.get(name)
                && view.aspect == TextureAspect::DepthOnly
            {
                let Some(sampler) = slot.depth_sampler(call.shader.source.wgsl(), &program.slots)
                else {
                    return Err(format!(
                        "texture view `{name}` cannot use textureLoad for WebGL2 depth. Use textureSampleLevel({name}, {name}Sampler, uv, 0.)"
                    ));
                };
                let sampler_name = &program.slots[sampler].variable.name;
                if input(sampler_name).is_some() || call.shader.get(sampler_name).is_some() {
                    return Err(format!(
                        "texture view `{name}` needs the automatic nearest WebGL2 depth sampler `{sampler_name}`"
                    ));
                }
                if index >= 32 || sampler >= 32 {
                    return Err("too many variables".to_owned());
                }
                nearest |= (1 << index) | (1 << sampler);
            }
            let is_dynamic = matches!(supplied, Some(ShaderInput::Uniforms(_)));
            if is_dynamic {
                if index >= 32 {
                    return Err("too many variables".to_owned());
                }
                dynamic |= 1 << index;
            }
        }
        let layout = program.layout(self.gpu, next_layout, dynamic, nearest)?;

        let mut groups = [const { None }; MAX_GROUPS];
        let mut offsets: [Vec<u32>; MAX_GROUPS] = Default::default();
        let mut slots = program.slots.iter().peekable();
        let mut bound = Vec::new();
        let mut gl_views = GlViews::default();
        for (index, group_layout) in program.layouts[layout].groups.iter().enumerate() {
            bound.clear();
            let BindGroupKey {
                entries,
                views,
                samplers,
                ..
            } = &mut *group_key;
            entries.clear();
            views.clear();
            samplers.clear();
            while let Some(slot) = slots.next_if(|slot| slot.variable.group as usize == index) {
                let name = slot.variable.name.as_str();
                let binding = slot.variable.binding;
                let fits = |size: usize| match slot.size {
                    Some(needed) if (needed as usize) > size => Err(format!(
                        "`{name}` needs {needed} bytes, but only {size} were given"
                    )),
                    _ => Ok(()),
                };
                let given = input(name);
                let own = match given {
                    Some(_) => None,
                    None => call.shader.get(name),
                };
                let resource = match given.or_else(|| own.and_then(ShaderInput::of_buffer)) {
                    Some(ShaderInput::Uniforms(bytes)) => {
                        fits(bytes.len())?;
                        // The rest of the place is zero.
                        let size = filled(bytes.len());
                        let place = buffers
                            .dynamic(self.gpu, self.resources, bytes)
                            .ok_or_else(|| format!("`{name}` is too large"))?;
                        offsets[index].push(place.offset);
                        // The offset is given to the pass instead.
                        entries.extend([place.buffer.number(), 0, size as u64]);
                        let buffer = self.resources.buffers.get(place.buffer);
                        Bound::Buffer {
                            owner: None,
                            buffer: buffer.cloned().ok_or("a buffer is gone")?,
                            offset: 0,
                            size: size as u64,
                        }
                    }
                    Some(ShaderInput::Buffer {
                        buffer,
                        offset,
                        size,
                    }) => {
                        let (handle, size) = uniform_buffer(
                            self.gpu,
                            self.resources,
                            self.stats,
                            buffers,
                            (name, buffer, offset, size),
                        )?;
                        fits(size)?;
                        bound_buffer(self.resources, entries, handle, offset, size, None)?
                    }
                    Some(ShaderInput::Texture(view)) => {
                        if self.store.has_attachment(view.texture()) {
                            return Err(format!(
                                "the view `{name}` is an active render attachment"
                            ));
                        }
                        let features = sampling_features(self.gpu, view.texture().format());
                        slot.check_raw_texture(view.texture(), features)?;
                        entries.push(GIVEN);
                        views.push(view.clone());
                        Bound::GivenTexture(views.len() - 1)
                    }
                    Some(ShaderInput::Sampler(sampler)) => {
                        entries.push(GIVEN);
                        samplers.push(sampler.clone());
                        Bound::GivenSampler(samplers.len() - 1)
                    }
                    None => {
                        let shared = own.or_else(|| {
                            // The sampler of a texture.
                            let texture = call.shader.get(name.strip_suffix("Sampler")?)?;
                            matches!(
                                texture,
                                ShaderResource::Texture(_) | ShaderResource::TextureView { .. }
                            )
                            .then_some(texture)
                        });
                        match shared {
                            Some(ShaderResource::Uniforms(group)) => {
                                let (handle, size) = buffers
                                    .uniforms(self.gpu, self.resources, self.stats, group)
                                    .ok_or_else(|| format!("`{name}` has an unknown type"))?;
                                fits(size)?;
                                bound_buffer(self.resources, entries, handle, 0, size, Some(group))?
                            }
                            Some(
                                ShaderResource::Texture(id)
                                | ShaderResource::TextureView { id, .. },
                            ) => {
                                let source = self
                                    .textures
                                    .get(*id)
                                    .ok_or_else(|| format!("the texture `{name}` was destroyed"))?;
                                if self.store.is_attached(*id) {
                                    return Err(format!(
                                        "the texture `{name}` is an active render attachment"
                                    ));
                                }
                                let state = self.store.prepare(
                                    self.gpu,
                                    self.resources,
                                    self.textures,
                                    self.stats,
                                    *id,
                                );
                                let texture = self.store.prepared(*id);
                                let (Some(state), Some(texture)) = (state, texture) else {
                                    return Ok(None);
                                };
                                let format = texture.view.texture().format();
                                let descriptor = source.descriptor();
                                let is_sampler = slot.variable.ty.starts_with("sampler");
                                if self.gpu.is_gl() && !is_sampler {
                                    gl_views.check(texture.view.texture(), shared)?;
                                }
                                if is_sampler {
                                    slot.check_sampler(
                                        descriptor.style.compare.is_some()
                                            && !crate::texture::integer_format(format),
                                    )?;
                                    entries.push(state.key.number());
                                    Bound::Sampler(texture.sampler.clone())
                                } else if let Some(ShaderResource::TextureView { view, .. }) =
                                    shared
                                {
                                    self.store.check_depth_read(
                                        self.gpu,
                                        texture.view.texture(),
                                        view.aspect,
                                    )?;
                                    let sampled = self
                                        .store
                                        .shader_view(*id, descriptor.shape, *view)
                                        .map_err(|why| format!("texture view `{name}`: {why}"))?;
                                    slot.check_view(
                                        sampled.format,
                                        Some(sampled.dimension),
                                        sampling_features(self.gpu, sampled.format),
                                        self.gpu.is_gl() && view.aspect == TextureAspect::DepthOnly,
                                    )?;
                                    entries.push(sampled.key.number());
                                    Bound::Texture(sampled.view)
                                } else {
                                    entries.push(state.key.number());
                                    let dimension =
                                        crate::texture::view_dimension(descriptor.shape);
                                    slot.check_texture(
                                        format,
                                        Some(dimension),
                                        sampling_features(self.gpu, format),
                                    )?;
                                    Bound::Texture(texture.view.clone())
                                }
                            }
                            Some(ShaderResource::Sampler(style)) => {
                                slot.check_sampler(style.compare.is_some())?;
                                let (number, sampler) = self.store.sampler(self.gpu, style);
                                entries.push(number);
                                Bound::Sampler(sampler)
                            }
                            _ => return Err(format!("nothing was given for `{name}`")),
                        }
                    }
                };
                check_kind(&slot.variable, &resource)?;
                bound.push((binding, resource));
            }
            group_key.layout = program.layouts[layout].id + index as u32;
            let create = || {
                let entries: Vec<_> = bound
                    .iter()
                    .map(|(binding, bound)| wgpu::BindGroupEntry {
                        binding: *binding,
                        resource: match bound {
                            Bound::Buffer {
                                buffer,
                                offset,
                                size,
                                ..
                            } => wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                                buffer,
                                offset: *offset,
                                size: wgpu::BufferSize::new(*size),
                            }),
                            Bound::Texture(view) => wgpu::BindingResource::TextureView(view),
                            Bound::Sampler(sampler) => wgpu::BindingResource::Sampler(sampler),
                            Bound::GivenTexture(position) => {
                                wgpu::BindingResource::TextureView(&group_key.views[*position])
                            }
                            Bound::GivenSampler(position) => {
                                wgpu::BindingResource::Sampler(&group_key.samplers[*position])
                            }
                        },
                    })
                    .collect();
                let group = self
                    .gpu
                    .device()
                    .create_bind_group(&wgpu::BindGroupDescriptor {
                        label: Some(call.shader.source.label()),
                        layout: group_layout,
                        entries: &entries,
                    });
                let owners = bound
                    .iter()
                    .filter_map(|(_, resource)| match resource {
                        Bound::Buffer {
                            owner: Some(owner), ..
                        } => Some(owner.downgrade()),
                        _ => None,
                    })
                    .collect();
                (group, owners)
            };
            groups[index] = Some(bind_groups.get_with_uniforms(group_key, now, create));
        }

        vertices.update(call.geometry, &program.inputs, sources)?;
        let mut key = PipelineKey {
            layout: program.layouts[layout].id,
            vertices: std::mem::take(vertices),
            target: TargetFormat::new(target),
            blend: Blend::new(call.state.blend, call.straight_alpha),
            topology: call.geometry.topology,
            indexed: call.geometry.indices.is_some(),
            depth_test: false,
            depth_write: false,
            culling: false,
            clockwise: false,
            polygon_offset: 0,
            overrides: call.shader.overrides.clone(),
        };
        key.set_state(&call.state);
        key.clockwise ^= target.flip_y();
        let pipeline = program.pipeline(self.gpu, layout, &key);
        *vertices = std::mem::take(&mut key.vertices);
        let pipeline = pipeline?;

        let mut vertex_buffers = Vec::with_capacity(sources.len());
        for source in &*sources {
            let attribute = &call.geometry.attributes[source.attribute];
            let (handle, _) =
                buffers.buffer(self.gpu, self.resources, self.stats, &attribute.buffer);
            let buffer = self.resources.buffers.get(handle);
            vertex_buffers.push((buffer.cloned().ok_or("a buffer is gone")?, source.offset));
        }
        let indices = match &call.geometry.indices {
            Some(source) => {
                let (handle, _) = buffers.buffer(self.gpu, self.resources, self.stats, source);
                let buffer = self.resources.buffers.get(handle);
                Some(buffer.cloned().ok_or("a buffer is gone")?)
            }
            None => None,
        };
        Ok(Some(PreparedShader {
            pipeline,
            groups,
            offsets,
            vertices: vertex_buffers,
            indices,
            range,
            instances,
            stencil_reference: target.stencil_reference,
        }))
    }

    /// [`PipeContext::prepare_shader`] for a custom instruction. The shader can also use `globalUniforms`
    /// ([`GLOBAL_UNIFORMS_WGSL`](super::GLOBAL_UNIFORMS_WGSL)) and `localUniforms` ([`LOCAL_UNIFORMS_WGSL`]), and
    /// [`BlendMode::Inherit`] becomes the blend mode of the instruction.
    pub fn prepare_item(
        &mut self,
        call: &ShaderCall<'_>,
        item: &CustomItem<'_>,
        target: &TargetInfo,
    ) -> Result<Option<PreparedShader>, RenderError> {
        let size = (target.width, target.height);
        let globals =
            GlobalUniforms::new(&target.projection, &Matrix::IDENTITY, [255; 3], 1.0, size);
        let round = item.node.round_pixels;
        let locals = LocalUniforms::new(&item.transform, item.tint, item.alpha, round);
        let mut inputs = Vec::with_capacity(call.inputs.len() + 2);
        inputs.extend_from_slice(call.inputs);
        let globals = ShaderInput::Uniforms(bytemuck::bytes_of(&globals));
        inputs.push(("globalUniforms", globals));
        let locals = ShaderInput::Uniforms(bytemuck::bytes_of(&locals));
        inputs.push(("localUniforms", locals));
        let mut call = ShaderCall {
            inputs: &inputs,
            ..*call
        };
        if call.state.blend == BlendMode::Inherit {
            call.state.blend = item.custom.blend;
        }
        self.prepare_shader(&call, target)
    }
}

/// Uploads a buffer for uniforms, of which a part is bound. Without a size, that is everything after the offset. Returns
/// the size.
fn uniform_buffer(
    gpu: &Gpu,
    resources: &mut GpuResources,
    stats: &mut RenderStats,
    buffers: &mut Buffers,
    (name, buffer, offset, size): (&str, &Buffer, usize, Option<usize>),
) -> Result<(Handle<wgpu::Buffer>, usize), String> {
    if buffer.usage() != BufferUsage::Uniform {
        return Err(format!("`{name}` is no buffer for uniforms"));
    }
    let alignment = gpu.limits().min_uniform_buffer_offset_alignment as usize;
    if !offset.is_multiple_of(alignment) {
        return Err(format!(
            "`{name}` starts at {offset}, which is no multiple of {alignment}"
        ));
    }
    let (handle, length) = buffers.buffer(gpu, resources, stats, buffer);
    let rest = length.saturating_sub(offset);
    let size = size.unwrap_or(rest);
    if size > rest || size == 0 {
        return Err(format!("`{name}` is not inside of its buffer"));
    }
    Ok((handle, size))
}

/// The size that is bound for uniforms. The buffers have room for it.
const fn filled(size: usize) -> usize {
    size.next_multiple_of(UNIFORM_UNIT as usize)
}

/// Always adds the same number of entries, so that no two bind groups of a layout have the same key.
fn bound_buffer<'a>(
    resources: &GpuResources,
    entries: &mut Vec<u64>,
    handle: Handle<wgpu::Buffer>,
    offset: usize,
    size: usize,
    owner: Option<&'a UniformGroup>,
) -> Result<Bound<'a>, String> {
    let buffer = resources.buffers.get(handle);
    let (offset, size) = (offset as u64, filled(size).min(MAX_UNIFORM_SIZE) as u64);
    entries.extend([handle.number(), offset, size]);
    Ok(Bound::Buffer {
        owner,
        buffer: buffer.cloned().ok_or("a buffer is gone")?,
        offset,
        size,
    })
}

/// wgpu would panic or reject the frame if a texture was bound as a sampler, for example.
fn check_kind(variable: &super::wgsl::Variable, bound: &Bound<'_>) -> Result<(), String> {
    let fits = match bound {
        Bound::Buffer { .. } => variable.address_space == "uniform",
        Bound::Texture(_) | Bound::GivenTexture(_) => variable.ty.starts_with("texture"),
        Bound::Sampler(_) | Bound::GivenSampler(_) => variable.ty.starts_with("sampler"),
    };
    if fits {
        Ok(())
    } else {
        Err(format!(
            "`{}` has another type than what was given for it",
            variable.name
        ))
    }
}

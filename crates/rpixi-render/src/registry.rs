//! What is known to a renderer: the resources it has on the GPU, and the code that others add to it.
//!
//! All modules of this crate create GPU resources through [`GpuResources`], so that they can be counted and
//! freed when they were not used for a while.

use std::cell::Cell;
use std::collections::HashMap;
use std::marker::PhantomData;
use std::rc::Rc;

use rpixi_core::interface::{
    BatchMaterial, Custom, Filter, MaterialId, NodeState, Payload, PipeId, RenderError, TextureId,
    TextureLibrary,
};
use rpixi_core::math::{Matrix, Point};
use rpixi_core::shapes::Rectangle;

use crate::gpu::Gpu;
use crate::stats::RenderStats;

/// Tells the time since any fixed moment.
pub trait Clock {
    fn now_ms(&self) -> f64;
}

/// The clock of the system.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug)]
pub struct SystemClock(std::time::Instant);

#[cfg(not(target_arch = "wasm32"))]
impl Default for SystemClock {
    fn default() -> Self {
        Self(std::time::Instant::now())
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl Clock for SystemClock {
    fn now_ms(&self) -> f64 {
        self.0.elapsed().as_secs_f64() * 1000.0
    }
}

/// The clock of the browser.
#[cfg(target_arch = "wasm32")]
#[derive(Debug, Default)]
pub struct SystemClock(());

#[cfg(target_arch = "wasm32")]
impl Clock for SystemClock {
    fn now_ms(&self) -> f64 {
        js_sys::Date::now()
    }
}

/// A clock for tests. Clones show the same time.
#[derive(Clone, Debug, Default)]
pub struct ManualClock(Rc<Cell<f64>>);

impl ManualClock {
    pub fn advance(&self, ms: f64) {
        self.0.set(self.0.get() + ms);
    }
}

impl Clock for ManualClock {
    fn now_ms(&self) -> f64 {
        self.0.get()
    }
}

/// Identifies an entry of a [`ResourceTable`]. It stays invalid after the entry was released.
pub struct Handle<T> {
    index: u32,
    generation: u32,
    kind: PhantomData<fn() -> T>,
}

impl<T> Clone for Handle<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> Copy for Handle<T> {}

impl<T> PartialEq for Handle<T> {
    fn eq(&self, other: &Self) -> bool {
        (self.index, self.generation) == (other.index, other.generation)
    }
}

impl<T> Eq for Handle<T> {}

impl<T> std::hash::Hash for Handle<T> {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        (self.index, self.generation).hash(state);
    }
}

impl<T> std::fmt::Debug for Handle<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Handle({}, {})", self.index, self.generation)
    }
}

struct Entry<T> {
    value: T,
    last_used_ms: f64,
}

struct Slot<T> {
    generation: u32,
    entry: Option<Entry<T>>,
}

/// Resources of one kind with the time of their last use.
pub struct ResourceTable<T> {
    slots: Vec<Slot<T>>,
    free: Vec<u32>,
    clock: Rc<dyn Clock>,
}

impl<T> ResourceTable<T> {
    pub fn new(clock: Rc<dyn Clock>) -> Self {
        Self {
            slots: Vec::new(),
            free: Vec::new(),
            clock,
        }
    }

    /// Counts as a use.
    pub fn insert(&mut self, value: T) -> Handle<T> {
        let entry = Some(Entry {
            value,
            last_used_ms: self.clock.now_ms(),
        });
        let index = match self.free.pop() {
            Some(index) => {
                self.slots[index as usize].entry = entry;
                index
            }
            None => {
                self.slots.push(Slot {
                    generation: 0,
                    entry,
                });
                self.slots.len() as u32 - 1
            }
        };
        Handle {
            index,
            generation: self.slots[index as usize].generation,
            kind: PhantomData,
        }
    }

    fn entry(&self, handle: Handle<T>) -> Option<&Entry<T>> {
        let slot = self.slots.get(handle.index as usize)?;
        slot.entry
            .as_ref()
            .filter(|_| slot.generation == handle.generation)
    }

    /// Does not count as a use.
    pub fn get(&self, handle: Handle<T>) -> Option<&T> {
        self.entry(handle).map(|entry| &entry.value)
    }

    /// Marks a resource as used now. Whoever draws with it has to call this in every frame.
    pub fn touch(&mut self, handle: Handle<T>) -> Option<&T> {
        let now = self.clock.now_ms();
        let slot = self.slots.get_mut(handle.index as usize)?;
        let entry = slot.entry.as_mut()?;
        if slot.generation != handle.generation {
            return None;
        }
        entry.last_used_ms = now;
        Some(&entry.value)
    }

    pub fn last_used_ms(&self, handle: Handle<T>) -> Option<f64> {
        self.entry(handle).map(|entry| entry.last_used_ms)
    }

    pub fn remove(&mut self, handle: Handle<T>) -> Option<T> {
        self.entry(handle)?;
        let slot = &mut self.slots[handle.index as usize];
        slot.generation = slot.generation.wrapping_add(1);
        self.free.push(handle.index);
        slot.entry.take().map(|entry| entry.value)
    }

    /// Resources that were not used for longer than `max_idle_ms`.
    pub fn idle(&self, max_idle_ms: f64) -> impl Iterator<Item = Handle<T>> {
        let limit = self.clock.now_ms() - max_idle_ms;
        (0..).zip(&self.slots).filter_map(move |(index, slot)| {
            let entry = slot.entry.as_ref()?;
            (entry.last_used_ms < limit).then_some(Handle {
                index,
                generation: slot.generation,
                kind: PhantomData,
            })
        })
    }

    pub fn len(&self) -> usize {
        self.slots.len() - self.free.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// All buffers and textures of a renderer.
pub struct GpuResources {
    pub buffers: ResourceTable<wgpu::Buffer>,
    pub textures: ResourceTable<wgpu::Texture>,
}

impl Default for GpuResources {
    fn default() -> Self {
        Self::new(Rc::new(SystemClock::default()))
    }
}

impl GpuResources {
    pub fn new(clock: Rc<dyn Clock>) -> Self {
        Self {
            buffers: ResourceTable::new(clock.clone()),
            textures: ResourceTable::new(clock),
        }
    }

    pub fn create_buffer(
        &mut self,
        gpu: &Gpu,
        descriptor: &wgpu::BufferDescriptor<'_>,
    ) -> Handle<wgpu::Buffer> {
        self.buffers.insert(gpu.device.create_buffer(descriptor))
    }

    pub fn create_texture(
        &mut self,
        gpu: &Gpu,
        descriptor: &wgpu::TextureDescriptor<'_>,
    ) -> Handle<wgpu::Texture> {
        self.textures.insert(gpu.device.create_texture(descriptor))
    }

    /// Frees the memory at once. Commands that use the buffer have to be submitted before.
    pub fn release_buffer(&mut self, handle: Handle<wgpu::Buffer>) {
        if let Some(buffer) = self.buffers.remove(handle) {
            buffer.destroy();
        }
    }

    /// Frees the memory at once. Commands that use the texture have to be submitted before.
    pub fn release_texture(&mut self, handle: Handle<wgpu::Texture>) {
        if let Some(texture) = self.textures.remove(handle) {
            texture.destroy();
        }
    }
}

/// A texture of the library as shaders use it.
#[derive(Clone, Debug)]
pub struct TextureBinding {
    pub view: wgpu::TextureView,
    pub sampler: wgpu::Sampler,
}

/// A texture for intermediate results. Its content is undefined at first.
#[derive(Debug)]
pub struct ScratchTexture {
    pub handle: Handle<wgpu::Texture>,
    pub view: wgpu::TextureView,
}

/// The part of the renderer that owns its textures. Registered code reaches it through [`PipeContext`].
pub trait TextureProvider {
    /// See [`PipeContext::texture`].
    fn texture(
        &mut self,
        gpu: &Gpu,
        resources: &mut GpuResources,
        library: &TextureLibrary,
        stats: &mut RenderStats,
        id: TextureId,
    ) -> Result<Option<TextureBinding>, RenderError>;

    /// See [`PipeContext::scratch`].
    fn scratch(
        &mut self,
        gpu: &Gpu,
        resources: &mut GpuResources,
        width: u32,
        height: u32,
        format: wgpu::TextureFormat,
    ) -> Result<ScratchTexture, RenderError>;

    /// See [`PipeContext::recycle`].
    fn recycle(&mut self, texture: ScratchTexture);
}

/// What registered code can use.
pub struct PipeContext<'a> {
    pub gpu: &'a Gpu,
    pub resources: &'a mut GpuResources,
    pub textures: &'a TextureLibrary,
    pub stats: &'a mut RenderStats,
    pub provider: &'a mut dyn TextureProvider,
}

impl PipeContext<'_> {
    /// A texture of the library, with its present content. Counts as a use of the texture, so it has to be called
    /// in every frame. `None` if the texture does not exist, then whatever needs it is left out.
    pub fn texture(&mut self, id: TextureId) -> Result<Option<TextureBinding>, RenderError> {
        self.provider
            .texture(self.gpu, self.resources, self.textures, self.stats, id)
    }

    /// A texture without multisampling that can be drawn into and sampled. It can be larger than requested, and
    /// is only valid until the end of the frame.
    pub fn scratch(
        &mut self,
        width: u32,
        height: u32,
        format: wgpu::TextureFormat,
    ) -> Result<ScratchTexture, RenderError> {
        self.provider
            .scratch(self.gpu, self.resources, width, height, format)
    }

    /// Lets others use a scratch texture within the same frame, after what was recorded so far. Calling it is
    /// optional.
    pub fn recycle(&mut self, texture: ScratchTexture) {
        self.provider.recycle(texture);
    }
}

/// A custom instruction together with where it is drawn.
#[derive(Clone, Copy)]
pub struct CustomItem<'a> {
    pub custom: &'a Custom,
    pub node: &'a NodeState,
    /// From the local coordinates of the node to those in which [`TargetInfo::projection`] starts. Contains the
    /// transforms of the node, of its render group and of the root, or what replaces the latter.
    pub transform: Matrix,
    /// Of the node and its render group.
    pub tint: [u8; 3],
    /// Of the node and its render group, as far as it is not applied to a whole section or cached texture.
    pub alpha: f32,
}

/// Where something is drawn, and what its pipeline has to match.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TargetInfo {
    /// In pixels.
    pub width: u32,
    /// In pixels.
    pub height: u32,
    /// Pixels per logical unit.
    pub resolution: f32,
    /// To clip space, from the logical units of the target of the frame, or from the coordinates of a cached
    /// group while its texture is drawn. Differs between textures that only hold a part, such as the inputs of
    /// filters.
    pub projection: Matrix,
    pub format: wgpu::TextureFormat,
    pub depth_stencil: Option<wgpu::TextureFormat>,
    pub sample_count: u32,
    /// The stencil value that visible pixels have inside of the current masks.
    pub stencil_reference: u32,
}

impl TargetInfo {
    /// The projection for a texture whose top left corner shows `origin`.
    pub fn projection_at(origin: Point, width: u32, height: u32, resolution: f32) -> Matrix {
        let x = 2.0 * resolution / width as f32;
        let y = -2.0 * resolution / height as f32;
        Matrix::new(x, 0.0, 0.0, y, -1.0 - origin.x * x, 1.0 - origin.y * y)
    }
}

/// Draws the custom instructions with its id, such as meshes and particles.
pub trait CustomPipe {
    /// Uploads what the instruction needs. Runs for every instruction before the pass that draws it begins.
    fn prepare(
        &mut self,
        ctx: &mut PipeContext<'_>,
        item: &CustomItem<'_>,
        target: &TargetInfo,
    ) -> Result<(), RenderError>;

    /// Draws in the place of the instruction. It can change any state of the pass except viewport, scissor and
    /// stencil reference.
    fn draw(
        &mut self,
        ctx: &mut PipeContext<'_>,
        pass: &mut wgpu::RenderPass<'_>,
        item: &CustomItem<'_>,
        target: &TargetInfo,
    ) -> Result<(), RenderError>;

    /// The renderer is destroyed, or its device was lost. Handles of resources are invalid from now on.
    fn reset(&mut self);
}

/// Input and output of a filter.
pub struct FilterPass<'a> {
    pub filter: &'a Filter,
    pub parameters: &'a Payload,
    pub input: &'a wgpu::TextureView,
    /// The used part of the input: x, y, width and height in pixels.
    pub input_area: [u32; 4],
    /// Where that part belongs, in the coordinates in which [`TargetInfo::projection`] starts.
    pub area: Rectangle,
    /// Size of the target of the frame in logical units, for patterns that do not move with the content.
    pub frame_size: Point,
    /// From the local coordinates of the node in [`Filter::follow`] to those of `area`.
    pub followed: Option<Matrix>,
    /// What is behind the content, at the same texture coordinates as the input but perhaps with another
    /// resolution. Only there if [`Filter::blend_required`].
    pub backdrop: Option<&'a wgpu::TextureView>,
    pub output: &'a wgpu::TextureView,
    /// Of the output.
    pub target: TargetInfo,
    /// The attachment for [`TargetInfo::depth_stencil`].
    pub depth_stencil: Option<&'a wgpu::TextureView>,
    /// The only part of the output that may change: x, y, width and height in pixels.
    pub scissor: Option<[u32; 4]>,
    /// Whether the output has to be cleared before.
    pub clear: bool,
}

impl FilterPass<'_> {
    /// Begins the pass that draws into the output. Filters use it for their last pass, because it takes care of
    /// clearing and of the masks around the filter. Depth and stencil cannot be written.
    pub fn begin<'e>(&self, encoder: &'e mut wgpu::CommandEncoder) -> wgpu::RenderPass<'e> {
        let load = if self.clear {
            wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT)
        } else {
            wgpu::LoadOp::Load
        };
        let store = wgpu::StoreOp::Store;
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("filter"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: self.output,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations { load, store },
            })],
            depth_stencil_attachment: self.depth_stencil.map(|view| {
                wgpu::RenderPassDepthStencilAttachment {
                    view,
                    depth_ops: None,
                    stencil_ops: None,
                }
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_stencil_reference(self.target.stencil_reference);
        if let Some([x, y, width, height]) = self.scissor {
            pass.set_scissor_rect(x, y, width, height);
        }
        pass
    }
}

/// Runs the filters with its id, which may take several passes. If the output is multisampled, the renderer resolves
/// it later.
pub trait FilterPipe {
    fn apply(
        &mut self,
        ctx: &mut PipeContext<'_>,
        encoder: &mut wgpu::CommandEncoder,
        pass: &FilterPass<'_>,
    ) -> Result<(), RenderError>;

    /// See [`CustomPipe::reset`].
    fn reset(&mut self);
}

/// Code that was added to a renderer. Registering an id again returns what it replaces.
///
/// Instructions and elements with an id that is not registered are left out and logged.
#[derive(Default)]
pub struct Extensions {
    pipes: HashMap<PipeId, Box<dyn CustomPipe>>,
    filters: HashMap<PipeId, Box<dyn FilterPipe>>,
    materials: HashMap<MaterialId, Rc<dyn BatchMaterial>>,
}

impl Extensions {
    pub fn add_pipe(
        &mut self,
        id: PipeId,
        pipe: impl CustomPipe + 'static,
    ) -> Option<Box<dyn CustomPipe>> {
        self.pipes.insert(id, Box::new(pipe))
    }

    pub fn pipe(&mut self, id: PipeId) -> Option<&mut (dyn CustomPipe + 'static)> {
        self.pipes.get_mut(&id).map(|pipe| &mut **pipe)
    }

    pub fn add_filter(
        &mut self,
        id: PipeId,
        filter: impl FilterPipe + 'static,
    ) -> Option<Box<dyn FilterPipe>> {
        self.filters.insert(id, Box::new(filter))
    }

    pub fn filter(&mut self, id: PipeId) -> Option<&mut (dyn FilterPipe + 'static)> {
        self.filters.get_mut(&id).map(|filter| &mut **filter)
    }

    pub fn add_material(
        &mut self,
        material: impl BatchMaterial + 'static,
    ) -> Option<Rc<dyn BatchMaterial>> {
        self.materials.insert(material.id(), Rc::new(material))
    }

    pub fn material(&self, id: MaterialId) -> Option<&Rc<dyn BatchMaterial>> {
        self.materials.get(&id)
    }

    /// Tells everyone that the GPU resources are gone.
    pub fn reset(&mut self) {
        for pipe in self.pipes.values_mut() {
            pipe.reset();
        }
        for filter in self.filters.values_mut() {
            filter.reset();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::task::{Context, Poll, Waker};

    use rpixi_core::interface::testing::FrameBuilder;
    use rpixi_core::interface::{
        BlendMode, ElementKey, FilterProgram, TextureContent, TextureDescriptor,
    };

    use super::*;
    use crate::extract::{create_target, read_texture};
    use crate::gpu::GpuOptions;

    #[test]
    fn projections_include_offset_and_resolution() {
        let projection = TargetInfo::projection_at(Point::new(10.0, 20.0), 200, 100, 2.0);
        let at = |x, y| projection.apply(Point::new(x, y));
        assert_eq!(at(10.0, 20.0), Point::new(-1.0, 1.0));
        assert_eq!(at(110.0, 70.0), Point::new(1.0, -1.0));
    }

    const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
    const STENCIL: wgpu::TextureFormat = wgpu::TextureFormat::Depth24PlusStencil8;
    const ID: PipeId = PipeId("test");

    /// Uploads in every frame and never uses scratch textures again.
    struct Provider;

    impl TextureProvider for Provider {
        fn texture(
            &mut self,
            gpu: &Gpu,
            resources: &mut GpuResources,
            library: &TextureLibrary,
            stats: &mut RenderStats,
            id: TextureId,
        ) -> Result<Option<TextureBinding>, RenderError> {
            let Some(source) = library.get(id) else {
                return Ok(None);
            };
            let TextureContent::Pixels(levels) = source.content() else {
                return Ok(None);
            };
            let (width, height) = source.descriptor().level_size(0);
            let texture = self.scratch(gpu, resources, width, height, FORMAT)?;
            let layout = wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width * 4),
                rows_per_image: None,
            };
            let to = texture.view.texture();
            let size = wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            };
            gpu.queue
                .write_texture(to.as_image_copy(), &levels[0], layout, size);
            stats.texture_uploads += 1;
            Ok(Some(TextureBinding {
                view: texture.view,
                sampler: gpu.device.create_sampler(&Default::default()),
            }))
        }

        fn scratch(
            &mut self,
            gpu: &Gpu,
            resources: &mut GpuResources,
            width: u32,
            height: u32,
            format: wgpu::TextureFormat,
        ) -> Result<ScratchTexture, RenderError> {
            let handle = resources.create_texture(gpu, &attachment(width, height, format));
            let texture = resources.textures.get(handle).unwrap();
            Ok(ScratchTexture {
                handle,
                view: texture.create_view(&Default::default()),
            })
        }

        fn recycle(&mut self, _: ScratchTexture) {}
    }

    fn attachment(
        width: u32,
        height: u32,
        format: wgpu::TextureFormat,
    ) -> wgpu::TextureDescriptor<'static> {
        let mut usage =
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING;
        if format == FORMAT {
            usage |= wgpu::TextureUsages::COPY_DST;
        }
        wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            texture_binding_view_dimension: None,
            format,
            usage,
            view_formats: &[],
        }
    }

    const SHADER: &str = "
struct Quad { axes: vec4f, offset: vec4f, area: vec4f, uv: vec4f, color: vec4f }
@group(0) @binding(0) var<uniform> quad: Quad;
@group(0) @binding(1) var texture_sampler: sampler;
@group(0) @binding(2) var image: texture_2d<f32>;
@group(0) @binding(3) var backdrop: texture_2d<f32>;

struct Varying { @builtin(position) position: vec4f, @location(0) uv: vec2f }

@vertex
fn vertex(@builtin(vertex_index) index: u32) -> Varying {
    let corner = vec2f(f32(index & 1u), f32(index >> 1u));
    let point = quad.area.xy + corner * quad.area.zw;
    let position = mat2x2f(quad.axes.xy, quad.axes.zw) * point + quad.offset.xy;
    return Varying(vec4f(position, 0.0, 1.0), quad.uv.xy + corner * quad.uv.zw);
}

@fragment
fn single(in: Varying) -> @location(0) vec4f {
    return textureSample(image, texture_sampler, in.uv) * quad.color;
}

@fragment
fn mixed(in: Varying) -> @location(0) vec4f {
    let behind = textureSample(backdrop, texture_sampler, in.uv);
    return vec4f(textureSample(image, texture_sampler, in.uv).rgb + behind.rgb * 0.5, 1.0);
}
";

    type Prepared = (wgpu::RenderPipeline, wgpu::BindGroup);

    /// A quad that shows `uv` of the images at `area`.
    fn quad(
        ctx: &mut PipeContext<'_>,
        target: Option<&TargetInfo>,
        fragment: &str,
        (matrix, area, uv, color): (Matrix, [f32; 4], [f32; 4], [f32; 4]),
        images: &[&wgpu::TextureView],
    ) -> Prepared {
        let Matrix { a, b, c, d, tx, ty } = matrix;
        let uniforms = [[a, b, c, d], [tx, ty, 0.0, 0.0], area, uv, color];
        let bytes = bytemuck::bytes_of(&uniforms);
        let buffer = wgpu::BufferDescriptor {
            label: None,
            size: bytes.len() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        };
        let buffer = ctx.resources.create_buffer(ctx.gpu, &buffer);
        let buffer = ctx.resources.buffers.get(buffer).unwrap();
        ctx.gpu.queue.write_buffer(buffer, 0, bytes);

        let device = &ctx.gpu.device;
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: None,
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let stencil = wgpu::StencilFaceState {
            compare: wgpu::CompareFunction::Equal,
            ..Default::default()
        };
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: None,
            layout: None,
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vertex"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleStrip,
                ..Default::default()
            },
            depth_stencil: target
                .and_then(|target| target.depth_stencil)
                .map(|format| wgpu::DepthStencilState {
                    format,
                    depth_write_enabled: Some(false),
                    depth_compare: Some(wgpu::CompareFunction::Always),
                    stencil: wgpu::StencilState {
                        front: stencil,
                        back: stencil,
                        read_mask: 0xff,
                        write_mask: 0,
                    },
                    bias: Default::default(),
                }),
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some(fragment),
                compilation_options: Default::default(),
                targets: &[Some(target.map_or(FORMAT, |target| target.format).into())],
            }),
            multiview_mask: None,
            cache: None,
        });
        let sampler = device.create_sampler(&Default::default());
        let mut entries = vec![
            wgpu::BindGroupEntry {
                binding: 0,
                resource: buffer.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Sampler(&sampler),
            },
        ];
        entries.extend(
            (2..)
                .zip(images)
                .map(|(binding, view)| wgpu::BindGroupEntry {
                    binding,
                    resource: wgpu::BindingResource::TextureView(view),
                }),
        );
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &pipeline.get_bind_group_layout(0),
            entries: &entries,
        });
        (pipeline, group)
    }

    fn draw_quad(ctx: &mut PipeContext<'_>, pass: &mut wgpu::RenderPass<'_>, quad: &Prepared) {
        pass.set_pipeline(&quad.0);
        pass.set_bind_group(0, &quad.1, &[]);
        pass.draw(0..4, 0..1);
        ctx.stats.draw_calls += 1;
    }

    /// Shows a texture on a square of one unit.
    #[derive(Default)]
    struct Square(Option<Prepared>);

    impl CustomPipe for Square {
        fn prepare(
            &mut self,
            ctx: &mut PipeContext<'_>,
            item: &CustomItem<'_>,
            target: &TargetInfo,
        ) -> Result<(), RenderError> {
            let id = item.custom.payload.get::<TextureId>().unwrap();
            let mut matrix = target.projection;
            matrix.append(&item.transform);
            let [red, green, blue] = item.tint.map(|tint| f32::from(tint) / 255.0 * item.alpha);
            let color = [red, green, blue, item.alpha];
            let whole = [0.0, 0.0, 1.0, 1.0];
            let texture = ctx.texture(*id)?;
            self.0 = texture.map(|texture| {
                let data = (matrix, whole, whole, color);
                quad(ctx, Some(target), "single", data, &[&texture.view])
            });
            Ok(())
        }

        fn draw(
            &mut self,
            ctx: &mut PipeContext<'_>,
            pass: &mut wgpu::RenderPass<'_>,
            _: &CustomItem<'_>,
            _: &TargetInfo,
        ) -> Result<(), RenderError> {
            if let Some(quad) = &self.0 {
                draw_quad(ctx, pass, quad);
            }
            Ok(())
        }

        fn reset(&mut self) {
            self.0 = None;
        }
    }

    /// Copies the input, then adds half of the backdrop to the copy.
    struct AddBackdrop;

    impl FilterPipe for AddBackdrop {
        fn apply(
            &mut self,
            ctx: &mut PipeContext<'_>,
            encoder: &mut wgpu::CommandEncoder,
            pass: &FilterPass<'_>,
        ) -> Result<(), RenderError> {
            let (input, backdrop) = (pass.input, pass.backdrop.unwrap());
            let [x, y, width, height] = pass.input_area.map(|value| value as f32);
            let size = input.texture().size();
            let uv = |x: f32, y: f32| [x / size.width as f32, y / size.height as f32];
            let ([u, v], [du, dv]) = (uv(x, y), uv(width, height));

            let copy = ctx.scratch(size.width, size.height, FORMAT)?;
            let flip = Matrix::new(2.0, 0.0, 0.0, -2.0, -1.0, 1.0);
            let whole = [0.0, 0.0, 1.0, 1.0];
            let first = quad(
                ctx,
                None,
                "single",
                (flip, whole, whole, [1.0; 4]),
                &[input],
            );
            draw_quad(
                ctx,
                &mut clear(encoder, &copy.view, None, wgpu::Color::BLACK),
                &first,
            );

            let Rectangle {
                x,
                y,
                width,
                height,
            } = pass.area;
            let data = (
                pass.target.projection,
                [x, y, width, height],
                [u, v, du, dv],
                [1.0; 4],
            );
            let last = quad(
                ctx,
                Some(&pass.target),
                "mixed",
                data,
                &[&copy.view, backdrop],
            );
            draw_quad(ctx, &mut pass.begin(encoder), &last);
            ctx.recycle(copy);
            Ok(())
        }

        fn reset(&mut self) {}
    }

    /// Begins a pass that sets the stencil to 1.
    fn clear<'e>(
        encoder: &'e mut wgpu::CommandEncoder,
        view: &wgpu::TextureView,
        depth_stencil: Option<&wgpu::TextureView>,
        color: wgpu::Color,
    ) -> wgpu::RenderPass<'e> {
        let store = wgpu::StoreOp::Store;
        encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: None,
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(color),
                    store,
                },
            })],
            depth_stencil_attachment: depth_stencil.map(|view| {
                wgpu::RenderPassDepthStencilAttachment {
                    view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store,
                    }),
                    stencil_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1),
                        store,
                    }),
                }
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        })
    }

    fn block_on<T>(future: impl Future<Output = T>) -> T {
        let mut future = std::pin::pin!(future);
        let mut context = Context::from_waker(Waker::noop());
        loop {
            if let Poll::Ready(value) = future.as_mut().poll(&mut context) {
                return value;
            }
        }
    }

    /// Plays the part of the renderer for a square inside of a filter inside of a mask, at two pixels per unit.
    #[test]
    #[cfg_attr(not(target_os = "macos"), ignore = "needs a GPU")]
    fn pipes_and_filters_get_all_they_need() {
        let (gpu, _) = block_on(Gpu::open(&GpuOptions::default(), None)).unwrap();
        let mut resources = GpuResources::default();
        let mut stats = RenderStats::default();
        let mut builder = FrameBuilder::new();
        let descriptor = TextureDescriptor::new(1, 1);
        let red = builder.textures.create(descriptor, vec![255, 0, 0, 255]);
        let node = builder.node();
        let payload = Payload::new(red.unwrap());
        let errors = builder.write(builder.root(), |writer| {
            writer.begin_node(node);
            writer.custom(ElementKey(0), ID, BlendMode::Normal, payload)
        });
        assert_eq!(errors, []);
        let set = &builder.groups.get(builder.root()).unwrap().instructions;
        let mut ctx = PipeContext {
            gpu: &gpu,
            resources: &mut resources,
            textures: &builder.textures,
            stats: &mut stats,
            provider: &mut Provider,
        };
        let mut extensions = Extensions::default();
        assert!(extensions.add_pipe(ID, Square::default()).is_none());
        assert!(extensions.add_filter(ID, AddBackdrop).is_none());

        // The filter covers the pixels 2 to 5 in both directions.
        let area = Rectangle::new(1.0, 0.0, 2.0, 2.0);
        let target = create_target(&gpu, 8, 4).unwrap();
        let output = target.create_view(&Default::default());
        let stencil = ctx.scratch(8, 4, STENCIL).unwrap();
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        drop(clear(
            &mut encoder,
            &output,
            Some(&stencil.view),
            wgpu::Color::GREEN,
        ));

        let input = ctx.scratch(8, 8, FORMAT).unwrap();
        let info = TargetInfo {
            width: 8,
            height: 8,
            resolution: 2.0,
            projection: TargetInfo::projection_at(Point::new(area.x, area.y), 8, 8, 2.0),
            format: FORMAT,
            depth_stencil: None,
            sample_count: 1,
            stencil_reference: 0,
        };
        let item = CustomItem {
            custom: &set.customs()[0],
            node: &set.nodes()[0],
            transform: Matrix::new(1.0, 0.0, 0.0, 1.0, 2.0, 1.0),
            tint: [255; 3],
            alpha: 1.0,
        };
        let pipe = extensions.pipe(ID).unwrap();
        pipe.prepare(&mut ctx, &item, &info).unwrap();
        let mut pass = clear(&mut encoder, &input.view, None, wgpu::Color::TRANSPARENT);
        pipe.draw(&mut ctx, &mut pass, &item, &info).unwrap();
        drop(pass);

        let backdrop = ctx.scratch(8, 8, FORMAT).unwrap();
        encoder.copy_texture_to_texture(
            wgpu::TexelCopyTextureInfo {
                origin: wgpu::Origin3d { x: 2, y: 0, z: 0 },
                ..target.as_image_copy()
            },
            backdrop.view.texture().as_image_copy(),
            wgpu::Extent3d {
                width: 4,
                height: 4,
                depth_or_array_layers: 1,
            },
        );
        let parameters = Payload::new(());
        let filter = Filter::new(FilterProgram::Pipe {
            pipe: ID,
            parameters: parameters.clone(),
        });
        let pass = FilterPass {
            filter: &filter,
            parameters: &parameters,
            input: &input.view,
            input_area: [0, 0, 4, 4],
            area,
            frame_size: Point::new(4.0, 2.0),
            followed: None,
            backdrop: Some(&backdrop.view),
            output: &output,
            target: TargetInfo {
                height: 4,
                projection: TargetInfo::projection_at(Point::default(), 8, 4, 2.0),
                depth_stencil: Some(STENCIL),
                stencil_reference: 1,
                ..info
            },
            depth_stencil: Some(&stencil.view),
            scissor: Some([0, 1, 8, 3]),
            clear: false,
        };
        let filter = extensions.filter(ID).unwrap();
        filter.apply(&mut ctx, &mut encoder, &pass).unwrap();
        gpu.queue.submit([encoder.finish()]);

        let pixels = block_on(read_texture(&gpu, &target)).unwrap();
        assert_eq!(gpu.take_errors(), [""; 0]);
        let rows: Vec<String> = pixels
            .data
            .chunks(32)
            .map(|row| {
                let pixels = row.as_chunks::<4>().0.iter();
                let name = |pixel: &[u8; 4]| match pixel {
                    [0, 255, 0, 255] => '.',
                    [0, 127 | 128, 0, 255] => 'f',
                    [255, 127 | 128, 0, 255] => 'S',
                    _ => '?',
                };
                pixels.map(name).collect()
            })
            .collect();
        assert_eq!(rows, ["........", "..ffff..", "..ffSS..", "..ffSS.."]);
        assert_eq!((stats.draw_calls, stats.texture_uploads), (3, 1));
    }

    #[test]
    fn resources_know_when_they_were_used() {
        let clock = ManualClock::default();
        let mut table = ResourceTable::new(Rc::new(clock.clone()));
        let (a, b) = (table.insert("a"), table.insert("b"));
        clock.advance(100.0);
        assert_eq!(table.touch(a), Some(&"a"));
        assert_eq!(table.get(b), Some(&"b"));
        assert_eq!(table.last_used_ms(a), Some(100.0));
        assert_eq!(table.last_used_ms(b), Some(0.0));

        clock.advance(10.0);
        assert!(table.idle(50.0).eq([b]));
        assert!(table.idle(110.0).eq([]));
        assert!(table.idle(5.0).eq([a, b]));
    }

    #[test]
    fn released_handles_stay_invalid() {
        let mut table = ResourceTable::new(Rc::new(ManualClock::default()));
        let old = table.insert(1);
        assert_eq!(table.remove(old), Some(1));
        assert_eq!(table.remove(old), None);
        assert!(table.is_empty());

        // The slot is used again under another handle.
        let new = table.insert(2);
        assert_ne!(old, new);
        assert_eq!(table.touch(old), None);
        assert_eq!(table.get(old), None);
        assert_eq!((table.get(new), table.len()), (Some(&2), 1));
    }

    #[test]
    fn the_system_clock_does_not_run_backwards() {
        let clock = SystemClock::default();
        let first = clock.now_ms();
        assert!(clock.now_ms() >= first);
    }

    #[test]
    fn statistics_start_with_the_work_of_the_views() {
        let counters = rpixi_core::interface::Counters {
            triangulations: 2,
            glyph_rasterizations: 3,
        };
        let mut stats = RenderStats::begin(counters);
        stats.finish(&GpuResources::default());
        let expected = RenderStats {
            triangulations: 2,
            glyph_rasterizations: 3,
            ..RenderStats::default()
        };
        assert_eq!(stats, expected);
    }
}

//! What is known to a renderer: the resources it has on the GPU, and the code that others add to it.
//!
//! All modules of this crate create GPU resources through [`GpuResources`], so that they can be counted and
//! freed when they were not used for a while.

use std::cell::Cell;
use std::collections::HashMap;
use std::marker::PhantomData;
use std::rc::{Rc, Weak};

use rpixi_core::bounds::Bounds;
use rpixi_core::interface::{
    BatchMaterial, Custom, Filter, MaterialId, NodeState, Payload, PipeId, RenderError, TextureId,
    TextureLibrary,
};
use rpixi_core::math::{Matrix, Point};
use rpixi_core::shapes::Rectangle;

use crate::batch::TargetFormat;
use crate::filter::{FilterTools, FilterUniforms, Recording};
use crate::gpu::{Gpu, Parts, PassTimes};
use crate::mask::StencilUse;
use crate::shader::Shaders;
use crate::stats::RenderStats;
pub use crate::target::{Clear, DrawPass};
use crate::texture::TextureStore;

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

/// The clock of the browser that never goes back. The times of `requestAnimationFrame` belong to it, too.
#[cfg(target_arch = "wasm32")]
#[derive(Debug)]
pub struct SystemClock(Option<web_sys::Performance>);

#[cfg(target_arch = "wasm32")]
impl Default for SystemClock {
    fn default() -> Self {
        use wasm_bindgen::JsCast;
        // Looked up by name because `window` does not exist in a worker.
        let performance = js_sys::Reflect::get(&js_sys::global(), &"performance".into());
        Self(performance.ok().and_then(|value| value.dyn_into().ok()))
    }
}

#[cfg(target_arch = "wasm32")]
impl Clock for SystemClock {
    fn now_ms(&self) -> f64 {
        self.0
            .as_ref()
            .map_or_else(js_sys::Date::now, web_sys::Performance::now)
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

impl<T> Handle<T> {
    /// Differs between all handles of a table.
    pub(crate) const fn number(self) -> u64 {
        (self.index as u64) << 32 | self.generation as u64
    }
}

struct Entry<T> {
    value: T,
    last_used_ms: f64,
    auto_gc: bool,
}

/// PixiJS 8.24.0 GCSystem.ts collects at the limit, but a zero limit
/// must still leave resources used by this frame alone.
pub(crate) fn expired(now: f64, used: f64, limit: f64) -> bool {
    now.is_finite()
        && used.is_finite()
        && limit.is_finite()
        && limit >= 0.0
        && used < now
        && now - used >= limit
}

struct Slot<T> {
    generation: u32,
    entry: Option<Entry<T>>,
}

/// The time at which the current frame began. Uses are counted by frames, so that not every one asks the system.
#[derive(Clone)]
pub struct FrameTime {
    clock: Rc<dyn Clock>,
    now_ms: Rc<Cell<f64>>,
}

impl FrameTime {
    pub fn new(clock: Rc<dyn Clock>) -> Self {
        let now = clock.now_ms();
        let now_ms = Rc::new(Cell::new(if now.is_finite() { now } else { 0. }));
        Self { clock, now_ms }
    }

    /// Begins a frame.
    pub fn advance(&self) {
        let now = self.clock.now_ms();
        if now.is_finite() {
            self.now_ms.set(now);
        }
    }

    pub fn now_ms(&self) -> f64 {
        self.now_ms.get()
    }

    pub const fn clock(&self) -> &Rc<dyn Clock> {
        &self.clock
    }
}

/// Resources of one kind with the time of their last use.
pub struct ResourceTable<T> {
    slots: Vec<Slot<T>>,
    free: Vec<u32>,
    time: FrameTime,
    /// Alive only during the outermost sweep, even if a callback unwinds.
    sweep: Weak<()>,
}

impl<T> ResourceTable<T> {
    pub const fn new(time: FrameTime) -> Self {
        Self {
            slots: Vec::new(),
            free: Vec::new(),
            time,
            sweep: Weak::new(),
        }
    }

    /// Counts as a use.
    pub fn insert(&mut self, value: T) -> Handle<T> {
        let entry = Some(Entry {
            value,
            last_used_ms: self.time.now_ms(),
            auto_gc: true,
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
        let now = self.time.now_ms();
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

    /// Changes whether automatic collection may remove this entry. Returns
    /// false if the handle is no longer valid. Explicit removal still works.
    pub fn set_auto_gc(&mut self, handle: Handle<T>, enabled: bool) -> bool {
        let Some(slot) = self.slots.get_mut(handle.index as usize) else {
            return false;
        };
        let Some(entry) = slot
            .entry
            .as_mut()
            .filter(|_| slot.generation == handle.generation)
        else {
            return false;
        };
        entry.auto_gc = enabled;
        true
    }

    /// Whether the copy can be discarded now. Unlike [`Self::is_idle`],
    /// collection uses the inclusive age limit and respects opt-outs.
    pub(crate) fn collectable(&self, handle: Handle<T>, max_idle_ms: f64) -> bool {
        self.entry(handle).is_none_or(|entry| {
            entry.auto_gc && expired(self.time.now_ms(), entry.last_used_ms, max_idle_ms)
        })
    }

    /// Removes entries whose age has reached the limit. The callback gets
    /// the invalidated handle and its former value. It can remove, touch or
    /// insert other entries. A nested collection does nothing and new entries
    /// wait until the next call. Returns how many entries this call removed.
    ///
    /// Like the renderer, keeps entries used at the current timestamp even
    /// when the limit is zero. Negative or non-finite limits disable collection.
    /// Only collect tables you own. A pipe must not sweep the renderer's
    /// shared tables, which include the resources of other pipes and targets.
    pub fn collect_idle(
        &mut self,
        max_idle_ms: f64,
        mut unload: impl FnMut(&mut Self, Handle<T>, T),
    ) -> usize {
        if self.sweep.strong_count() != 0 {
            return 0;
        }
        let guard = Rc::new(());
        self.sweep = Rc::downgrade(&guard);
        let now = self.time.now_ms();
        let due = |entry: &Entry<T>| entry.auto_gc && expired(now, entry.last_used_ms, max_idle_ms);
        let snapshot: Vec<_> = (0..)
            .zip(&self.slots)
            .filter_map(|(index, slot)| {
                due(slot.entry.as_ref()?).then_some(Handle {
                    index,
                    generation: slot.generation,
                    kind: PhantomData,
                })
            })
            .collect();
        let mut removed = 0;
        for handle in snapshot {
            if self.entry(handle).is_some_and(due)
                && let Some(value) = self.remove(handle)
            {
                removed += 1;
                unload(self, handle, value);
            }
        }
        removed
    }

    pub fn remove(&mut self, handle: Handle<T>) -> Option<T> {
        self.entry(handle)?;
        let slot = &mut self.slots[handle.index as usize];
        slot.generation = slot.generation.wrapping_add(1);
        self.free.push(handle.index);
        slot.entry.take().map(|entry| entry.value)
    }

    /// Whether the resource was not used for longer than `max_idle_ms`, or does not exist.
    pub fn is_idle(&self, handle: Handle<T>, max_idle_ms: f64) -> bool {
        let limit = self.time.now_ms() - max_idle_ms;
        self.last_used_ms(handle).is_none_or(|used| used < limit)
    }

    /// Resources that were not used for longer than `max_idle_ms`.
    pub fn idle(&self, max_idle_ms: f64) -> impl Iterator<Item = Handle<T>> {
        let limit = self.time.now_ms() - max_idle_ms;
        (0..).zip(&self.slots).filter_map(move |(index, slot)| {
            let entry = slot.entry.as_ref()?;
            (entry.last_used_ms < limit).then_some(Handle {
                index,
                generation: slot.generation,
                kind: PhantomData,
            })
        })
    }

    /// Removes everything. Handles stay invalid.
    pub fn clear(&mut self) {
        for (index, slot) in (0..).zip(&mut self.slots) {
            if slot.entry.take().is_some() {
                slot.generation = slot.generation.wrapping_add(1);
                self.free.push(index);
            }
        }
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
    time: FrameTime,
}

impl Default for GpuResources {
    fn default() -> Self {
        Self::new(Rc::new(SystemClock::default()))
    }
}

impl GpuResources {
    pub fn new(clock: Rc<dyn Clock>) -> Self {
        let time = FrameTime::new(clock);
        Self {
            buffers: ResourceTable::new(time.clone()),
            textures: ResourceTable::new(time.clone()),
            time,
        }
    }

    pub const fn time(&self) -> &FrameTime {
        &self.time
    }

    pub fn create_buffer(
        &mut self,
        gpu: &Gpu,
        descriptor: &wgpu::BufferDescriptor<'_>,
    ) -> Handle<wgpu::Buffer> {
        self.buffers.insert(gpu.device().create_buffer(descriptor))
    }

    pub fn create_texture(
        &mut self,
        gpu: &Gpu,
        descriptor: &wgpu::TextureDescriptor<'_>,
    ) -> Handle<wgpu::Texture> {
        self.textures
            .insert(gpu.device().create_texture(descriptor))
    }

    pub(crate) fn create_scratch(
        &mut self,
        gpu: &Gpu,
        descriptor: &wgpu::TextureDescriptor<'_>,
    ) -> ScratchTexture {
        let texture = gpu.device().create_texture(descriptor);
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let handle = self.textures.insert(texture);
        ScratchTexture { handle, view }
    }

    /// Frees everything at once.
    pub fn clear(&mut self) {
        for slot in &mut self.buffers.slots {
            if let Some(entry) = &slot.entry {
                entry.value.destroy();
            }
        }
        for slot in &mut self.textures.slots {
            if let Some(entry) = &slot.entry {
                entry.value.destroy();
            }
        }
        self.buffers.clear();
        self.textures.clear();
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
#[derive(Clone, Debug)]
pub struct ScratchTexture {
    pub handle: Handle<wgpu::Texture>,
    pub view: wgpu::TextureView,
}

/// What registered code can use.
pub struct PipeContext<'a> {
    pub gpu: &'a Gpu,
    pub resources: &'a mut GpuResources,
    pub textures: &'a TextureLibrary,
    pub stats: &'a mut RenderStats,
    /// The textures of the library on the GPU.
    pub store: &'a mut TextureStore,
    /// Compiled programs and what is bound to them.
    pub shaders: &'a mut Shaders,
    pub(crate) filters: &'a mut FilterTools,
    pub(crate) parts: &'a mut Parts,
}

impl PipeContext<'_> {
    /// A texture of the library, with its present content. Counts as a use of the texture, so it has to be called
    /// in every frame. `None` if the texture does not exist or cannot be used, then whatever needs it is left out.
    ///
    /// The texture that is being drawn into counts as one that cannot be used.
    pub fn texture(&mut self, id: TextureId) -> Result<Option<TextureBinding>, RenderError> {
        self.store
            .binding(self.gpu, self.resources, self.textures, self.stats, id)
    }

    /// A texture without multisampling that can be drawn into and sampled. It can be larger than requested, and
    /// is only valid until the end of the frame.
    pub fn scratch(
        &mut self,
        width: u32,
        height: u32,
        format: wgpu::TextureFormat,
    ) -> Result<ScratchTexture, RenderError> {
        self.store
            .scratch
            .rounded(self.gpu, self.resources, width, height, format)
    }

    /// Lets others use a scratch texture within the same frame, after what was recorded so far. Calling it is
    /// optional.
    pub fn recycle(&mut self, texture: ScratchTexture) {
        self.store.scratch.recycle(&texture);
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
    /// Where the visible part begins in the attachments, in pixels from the left and top. The viewport already takes it
    /// into account, scissors and copies do not. Only differs from 0 for a
    /// [`RenderTarget`](rpixi_core::interface::RenderTarget) with a frame.
    pub origin: [u32; 2],
    /// Of the visible part, in pixels.
    pub width: u32,
    /// Of the visible part, in pixels.
    pub height: u32,
    /// Pixels per logical unit.
    pub resolution: f32,
    /// To clip space, from the logical units of the target of the frame, or from the coordinates of a cached
    /// group while its texture is drawn. Differs between textures that only hold a part, such as the inputs of
    /// filters.
    pub projection: Matrix,
    /// The first color format, or the depth format when drawing without color.
    pub format: wgpu::TextureFormat,
    /// Active color attachments in fragment location order, starting at zero.
    /// The first is also available through `format`. An empty array of slots means depth only.
    pub color_formats: [Option<wgpu::TextureFormat>; 4],
    pub depth_stencil: Option<wgpu::TextureFormat>,
    /// When set, depth tests can read the attachment but writes are disabled.
    pub depth_read_only: bool,
    /// When set, pipelines must preserve all stencil values.
    pub stencil_read_only: bool,
    pub sample_count: u32,
    /// The stencil value that visible pixels have inside of the current masks.
    pub stencil_reference: u32,
    /// What drawing does where the stencil has this value, and which bits count. While the shapes of a mask are drawn, it
    /// changes the stencil.
    pub stencil: StencilUse,
    /// The color channels that may change. None while the shapes of a mask are drawn.
    pub write_mask: wgpu::ColorWrites,
}

impl TargetInfo {
    /// Whether this draw reverses the vertical direction of the projection. Custom
    /// pipelines with face culling need to reverse their winding in that case.
    pub fn flip_y(&self) -> bool {
        self.projection.d > 0.
    }

    /// The projection for a texture whose top left corner shows `origin`.
    pub fn projection_at(origin: Point, width: u32, height: u32, resolution: f32) -> Matrix {
        let x = 2.0 * resolution / width as f32;
        let y = -2.0 * resolution / height as f32;
        Matrix::new(x, 0.0, 0.0, y, -1.0 - origin.x * x, 1.0 - origin.y * y)
    }

    /// The part of a pipeline that makes masks work, for pipes that create their own. The depth is neither tested nor
    /// written.
    pub fn depth_stencil_state(&self) -> Option<wgpu::DepthStencilState> {
        TargetFormat::new(self).depth_stencil_state()
    }
}

/// Draws the custom instructions with its id, such as meshes and particles.
///
/// Every call of the renderer is submitted on its own. Data that `prepare` writes into a buffer replaces what an
/// earlier instruction of the same call wrote to the same place, so each instruction needs its own place. After
/// `begin`, all places can be used again.
///
/// Something can be drawn more than once in a call: the shapes of a mask are, and a node can be the mask of several others.
/// Masks only work if the pipeline has [`TargetInfo::depth_stencil_state`] and [`TargetInfo::write_mask`].
pub trait CustomPipe {
    /// Whether the instruction needs a target with a depth attachment.
    fn uses_depth(&self, custom: &Custom) -> bool {
        _ = custom;
        false
    }

    /// Whether `draw` uses [`DrawPass::clear`] for the instruction. What was drawn before then has to be stored, which
    /// is not free.
    fn clears(&self, custom: &Custom) -> bool {
        _ = custom;
        false
    }

    /// What the instruction covers, in the coordinates of its node. Needed for blend modes that read the backdrop: with
    /// `None`, they read all of it.
    fn bounds(&self, custom: &Custom) -> Option<Bounds> {
        _ = custom;
        None
    }

    /// A call of the renderer begins that draws at least one instruction of the pipe.
    fn begin(&mut self, ctx: &mut PipeContext<'_>) -> Result<(), RenderError> {
        _ = ctx;
        Ok(())
    }

    /// All instructions are prepared. The place to upload what they have in common.
    fn flush(&mut self, ctx: &mut PipeContext<'_>) -> Result<(), RenderError> {
        _ = ctx;
        Ok(())
    }

    /// Uploads what the instruction needs. Runs for every instruction before the first pass begins.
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
        pass: &mut DrawPass<'_>,
        item: &CustomItem<'_>,
        target: &TargetInfo,
    ) -> Result<(), RenderError>;

    /// A call of the renderer is over that has drawn or uploaded something, whether the pipe took part in it or not. The
    /// place to free what belongs to content that is gone. It runs in every frame, so it should be quick if there is
    /// nothing to do.
    ///
    /// Everything was submitted before, so resources can be freed even if the call used them. It also runs if the call
    /// failed on the way, for example because the device was lost during it.
    fn end(&mut self, resources: &mut GpuResources) {
        _ = resources;
    }

    /// Comes after [`CustomPipe::end`] about every 30 seconds, as long as something is drawn. The place to free what can
    /// be made again and was not used for more than `max_idle_ms`, as [`ResourceTable::idle`] tells. Without a limit, only
    /// caches that are quick to fill should be freed.
    fn release_idle(&mut self, resources: &mut GpuResources, max_idle_ms: Option<f64>) {
        _ = (resources, max_idle_ms);
    }

    /// The device is gone, and everything that was made with it: all handles of resources are invalid from now on, and
    /// objects of wgpu must not be used any more. What does not come from the device, such as settings, can stay.
    ///
    /// This happens when the renderer is destroyed or starts over after a lost device, and can happen several times in
    /// a row. In between, no other method is called. The next one is `begin`, which may come with another device.
    fn reset(&mut self);
}

/// Input and output of a filter.
#[derive(Clone)]
pub struct FilterPass<'a> {
    pub filter: &'a Filter,
    pub parameters: &'a Payload,
    pub input: &'a wgpu::TextureView,
    /// The used part of the input: x, y, width and height in pixels.
    pub input_area: [u32; 4],
    /// Pixels per logical unit of the input.
    pub resolution: f32,
    /// What shaders get as `gfu`.
    pub uniforms: FilterUniforms,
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
    /// Which slice of a 3D output the pass draws into. Intermediate filter targets are 2D.
    pub depth_slice: Option<u32>,
    /// Of the output.
    pub target: TargetInfo,
    /// The attachment for [`TargetInfo::depth_stencil`].
    pub depth_stencil: Option<&'a wgpu::TextureView>,
    /// The only part of the output that may change: x, y, width and height in pixels.
    pub scissor: Option<[u32; 4]>,
    /// Whether the output has to be cleared before.
    pub clear: bool,
    pub(crate) gpu: &'a Gpu,
    /// Only there if the output is not just for the next filter.
    pub(crate) recording: Option<&'a Recording>,
}

impl FilterPass<'_> {
    /// Begins the pass that draws into the output. Filters use it for their last pass, because it takes care of
    /// clearing and of the masks around the filter. Depth and stencil cannot be written.
    pub fn begin<'e>(&self, encoder: &'e mut wgpu::CommandEncoder) -> wgpu::RenderPass<'e> {
        let has_content = self
            .recording
            .is_some_and(|recording| recording.begun.replace(true));
        let load = if self.clear && !has_content {
            wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT)
        } else {
            wgpu::LoadOp::Load
        };
        let store = wgpu::StoreOp::Store;
        let times = self.gpu.time_next_pass();
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("filter"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: self.output,
                depth_slice: self.depth_slice,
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
            timestamp_writes: times.as_ref().map(PassTimes::writes),
            occlusion_query_set: None,
            multiview_mask: None,
        });
        let TargetInfo {
            origin: [left, top],
            width,
            height,
            stencil_reference,
            ..
        } = self.target;
        let [x, y, width, height] = [left, top, width, height].map(|length| length as f32);
        pass.set_viewport(x, y, width, height, 0.0, 1.0);
        pass.set_stencil_reference(stencil_reference);
        if let Some([x, y, width, height]) = self.scissor {
            let y = if self.target.flip_y() {
                crate::target::flipped_top(self.target.origin[1], self.target.height, y, height)
            } else {
                y
            };
            pass.set_scissor_rect(x, y, width, height);
        }
        if let Some(recording) = self.recording {
            for prepared in recording.draws.borrow_mut().drain(..) {
                // They were counted already.
                prepared.draw(&mut pass, &mut RenderStats::default());
            }
        }
        pass
    }
}

/// Runs the filters with its id, which may take several passes. If the output is multisampled, the renderer resolves
/// it later.
///
/// The simplest way to draw a pass is [`PipeContext::draw_filter`].
pub trait FilterPipe {
    /// Extra space around the content, in logical units. Useful if it depends on parameters that can change.
    fn padding(&self, filter: &Filter) -> f32 {
        filter.padding
    }

    fn apply(
        &mut self,
        ctx: &mut PipeContext<'_>,
        encoder: &mut wgpu::CommandEncoder,
        pass: &FilterPass<'_>,
    ) -> Result<(), RenderError>;

    /// See [`CustomPipe::reset`].
    fn reset(&mut self);
}

impl FilterPass<'_> {
    /// The part of the input that is used, in texture coordinates: x, y, width and height.
    pub fn input_uvs(&self) -> [f32; 4] {
        let size = self.input.texture().size();
        let [x, y, width, height] = self.input_area.map(|value| value as f32);
        let (total_width, total_height) = (size.width as f32, size.height as f32);
        [
            x / total_width,
            y / total_height,
            width / total_width,
            height / total_height,
        ]
    }
}

/// Code that was added to a renderer. Registering an id again returns what it replaces.
///
/// Instructions and elements with an id that is not registered are left out and logged.
#[derive(Default)]
pub struct Extensions {
    pub(crate) pipes: HashMap<PipeId, Box<dyn CustomPipe>>,
    pub(crate) filters: HashMap<PipeId, Box<dyn FilterPipe>>,
    materials: HashMap<MaterialId, Rc<dyn BatchMaterial>>,
    /// Counts the materials that were added.
    materials_revision: u32,
    /// All batch shaders, the graphics pipe and blur are still the built-ins.
    /// Other implementations can have side effects, even when preparing a shader.
    pub(crate) stock_draws: bool,
}

impl Extensions {
    pub fn add_pipe(
        &mut self,
        id: PipeId,
        pipe: impl CustomPipe + 'static,
    ) -> Option<Box<dyn CustomPipe>> {
        if id == rpixi_core::graphics::GraphicsDrawing::PIPE {
            self.stock_draws = false;
        }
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
        if id == crate::filter::BLUR {
            self.stock_draws = false;
        }
        self.filters.insert(id, Box::new(filter))
    }

    pub fn filter(&mut self, id: PipeId) -> Option<&mut (dyn FilterPipe + 'static)> {
        self.filters.get_mut(&id).map(|filter| &mut **filter)
    }

    pub fn add_material(
        &mut self,
        material: impl BatchMaterial + 'static,
    ) -> Option<Rc<dyn BatchMaterial>> {
        self.stock_draws = false;
        self.materials_revision += 1;
        self.materials.insert(material.id(), Rc::new(material))
    }

    pub(crate) const fn materials_revision(&self) -> u32 {
        self.materials_revision
    }

    pub fn material(&self, id: MaterialId) -> Option<&Rc<dyn BatchMaterial>> {
        self.materials.get(&id)
    }

    /// Ends a call of the renderer.
    pub(crate) fn end(&mut self, resources: &mut GpuResources) {
        for pipe in self.pipes.values_mut() {
            pipe.end(resources);
        }
    }

    pub(crate) fn release_idle(&mut self, resources: &mut GpuResources, max_idle_ms: Option<f64>) {
        for pipe in self.pipes.values_mut() {
            pipe.release_idle(resources, max_idle_ms);
        }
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
    use super::*;

    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test as test;

    #[test]
    fn replacing_builtin_draws_disables_reordering_even_after_reset() {
        let mut extensions = Extensions::default();
        crate::filter::register(&mut extensions);
        extensions.stock_draws = true;
        crate::mesh::register(&mut extensions, false);
        assert!(extensions.stock_draws);

        crate::filter::register(&mut extensions);
        extensions.reset();
        assert!(!extensions.stock_draws);

        extensions.stock_draws = true;
        extensions.add_material(crate::text::DistanceFieldMaterial);
        assert!(!extensions.stock_draws);
    }

    #[test]
    fn projections_include_offset_and_resolution() {
        let projection = TargetInfo::projection_at(Point::new(10.0, 20.0), 200, 100, 2.0);
        let at = |x, y| projection.apply(Point::new(x, y));
        assert_eq!(at(10.0, 20.0), Point::new(-1.0, 1.0));
        assert_eq!(at(110.0, 70.0), Point::new(1.0, -1.0));
    }

    #[test]
    fn resources_know_when_they_were_used() {
        let clock = ManualClock::default();
        let time = FrameTime::new(Rc::new(clock.clone()));
        let mut table = ResourceTable::new(time.clone());
        let (a, b) = (table.insert("a"), table.insert("b"));
        clock.advance(100.0);
        time.advance();
        assert_eq!(table.touch(a), Some(&"a"));
        assert_eq!(table.get(b), Some(&"b"));
        assert_eq!(table.last_used_ms(a), Some(100.0));
        assert_eq!(table.last_used_ms(b), Some(0.0));

        clock.advance(10.0);
        time.advance();
        assert!(table.idle(50.0).eq([b]));
        assert!(table.idle(110.0).eq([]));
        assert!(table.idle(5.0).eq([a, b]));
        assert!(table.is_idle(b, 50.0) && !table.is_idle(a, 50.0));
    }

    #[test]
    fn collection_includes_the_limit_and_protects_this_frame() {
        let clock = ManualClock::default();
        let time = FrameTime::new(Rc::new(clock.clone()));
        let mut table = ResourceTable::new(time.clone());
        let old = table.insert("old");
        let used = table.insert("used");
        clock.advance(59_999.0);
        time.advance();
        assert_eq!(table.collect_idle(60_000.0, |_, _, _| unreachable!()), 0);
        clock.advance(1.0);
        time.advance();
        assert_eq!(table.touch(used), Some(&"used"));
        assert!(!table.is_idle(old, 60_000.0));
        assert_eq!(table.idle(60_000.0).count(), 0);
        let removed = table.collect_idle(60_000.0, |table, handle, value| {
            assert_eq!((handle, value), (old, "old"));
            assert_eq!(table.get(handle), None);
        });
        assert_eq!(removed, 1);
        assert_eq!(table.collect_idle(0.0, |_, _, _| unreachable!()), 0);
        assert_eq!(table.get(used), Some(&"used"));
        clock.advance(0.25);
        time.advance();
        assert_eq!(table.collect_idle(0.0, |_, _, _| {}), 1);
    }

    #[test]
    fn large_timestamps_and_bad_clock_readings() {
        let start = 2_f64.powi(53);
        assert!(expired(start + 2., start, 2.));
        assert!(!expired(start + 2., start, 2.01));
        assert!(!expired(start, start, 0.));
        assert!(!expired(start, start + 2., 0.));
        for bad in [f64::NAN, f64::NEG_INFINITY, f64::INFINITY] {
            assert!(!expired(bad, 0., 1.));
            assert!(!expired(10., bad, 1.));
            assert!(!expired(10., 0., bad));
            let clock = ManualClock::default();
            clock.advance(5.);
            let time = FrameTime::new(Rc::new(clock.clone()));
            clock.advance(bad);
            time.advance();
            assert_eq!(time.now_ms(), 5.);
            assert_eq!(FrameTime::new(Rc::new(clock)).now_ms(), 0.);
        }
        assert!(!expired(10., 0., -1.));
    }

    #[test]
    fn collection_rechecks_touches_opt_out_and_dependent_removals() {
        let clock = ManualClock::default();
        let time = FrameTime::new(Rc::new(clock.clone()));
        let mut table = ResourceTable::new(time.clone());
        let [a, b, c, d, e, f, g] = [1, 2, 3, 4, 5, 6, 7].map(|value| table.insert(value));
        assert!(table.set_auto_gc(a, false));
        clock.advance(30.);
        time.advance();
        assert!(table.is_idle(a, 10.));
        assert!(!table.collectable(a, 10.));
        let mut unloaded = Vec::new();
        let count = table.collect_idle(10., |table, handle, value| {
            unloaded.push(value);
            if handle == b {
                assert_eq!(table.remove(a), Some(1));
                assert_eq!(table.remove(d), Some(4));
                assert_eq!(table.touch(c), Some(&3));
                assert!(table.set_auto_gc(e, false));
                assert_eq!(table.remove(handle), None);
                assert_eq!(table.collect_idle(0., |_, _, _| unreachable!()), 0);
            }
        });
        assert_eq!((count, unloaded), (3, vec![2, 6, 7]));
        assert!(table.get(f).is_none() && table.get(g).is_none());
        assert_eq!(table.len(), 2);
        assert!(table.set_auto_gc(e, true));
        assert_eq!(
            table.collect_idle(10., |_, handle, value| assert_eq!((handle, value), (e, 5))),
            1
        );
        assert_eq!(table.get(c), Some(&3));
    }

    #[test]
    fn new_and_reused_entries_wait_until_the_next_sweep() {
        let clock = ManualClock::default();
        let time = FrameTime::new(Rc::new(clock.clone()));
        let mut table = ResourceTable::new(time.clone());
        let [a, b, c] = ['a', 'b', 'c'].map(|value| table.insert(value));
        clock.advance(1.);
        time.advance();
        let mut replacements = Vec::new();
        let count = table.collect_idle(1., |table, handle, value| {
            assert_eq!((handle, value), (a, 'a'));
            let revived = table.insert(value);
            assert_ne!(revived, a);
            assert_eq!(table.remove(b), Some('b'));
            let reused = table.insert('d');
            assert_ne!(reused, b);
            assert!(!table.set_auto_gc(b, false));
            assert!(table.touch(b).is_none());
            replacements.extend([revived, reused, table.insert('e')]);
            assert_eq!(table.remove(c), Some('c'));
        });
        assert_eq!(count, 1);
        assert_eq!(
            replacements
                .into_iter()
                .map(|handle| *table.get(handle).unwrap())
                .collect::<String>(),
            "ade"
        );
        clock.advance(1.);
        time.advance();
        assert_eq!(table.collect_idle(1., |table, _, _| table.clear()), 1);
        assert!(table.is_empty());
    }

    #[test]
    fn a_callback_can_restore_one_resource_and_leave_another_in_use() {
        let clock = ManualClock::default();
        let time = FrameTime::new(Rc::new(clock.clone()));
        let mut table = ResourceTable::new(time.clone());
        let [old, used, other] = [1, 2, 3].map(|value| table.insert(value));
        clock.advance(5.);
        time.advance();
        assert_eq!(table.touch(used), Some(&2));
        let mut restored = None;
        let count = table.collect_idle(5., |table, handle, value| {
            assert_eq!((handle, value), (old, 1));
            assert!(table.touch(handle).is_none());
            let fresh = table.insert(value);
            assert_eq!(table.touch(fresh), Some(&1));
            restored = Some(fresh);
            assert_eq!(table.remove(other), Some(3));
        });
        assert_eq!((count, table.len()), (1, 2));
        assert_eq!(table.get(restored.unwrap()), Some(&1));
        assert_eq!(table.get(used), Some(&2));
        assert_eq!(table.collect_idle(5., |_, _, _| unreachable!()), 0);
        table.insert(4);
        clock.advance(5.);
        time.advance();
        let count = table.collect_idle(5., |table, _, _| {
            assert_eq!(table.remove(used), Some(2));
            table.clear();
        });
        assert_eq!(count, 1);
        assert!(table.is_empty());
    }

    #[cfg(panic = "unwind")]
    #[test]
    fn an_interrupted_sweep_can_resume() {
        let clock = ManualClock::default();
        let time = FrameTime::new(Rc::new(clock.clone()));
        let mut table = ResourceTable::new(time.clone());
        table.insert(1);
        table.insert(2);
        clock.advance(1.);
        time.advance();
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            table.collect_idle(1., |_, _, _| panic!("interrupted"))
        }));
        assert!(result.is_err());
        assert_eq!(
            table.collect_idle(1., |_, _, value| assert_eq!(value, 2)),
            1
        );
    }

    #[test]
    fn released_handles_stay_invalid() {
        let mut table = ResourceTable::new(FrameTime::new(Rc::new(ManualClock::default())));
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

        table.clear();
        assert_eq!((table.get(new), table.len()), (None, 0));
        assert_ne!(table.insert(3), new);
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

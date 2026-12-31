//! What is known to a renderer: the resources it has on the GPU, and the code that others add to it.
//!
//! All modules of this crate create GPU resources through [`GpuResources`], so that they can be counted and
//! freed when they were not used for a while.

use std::cell::Cell;
use std::collections::HashMap;
use std::marker::PhantomData;
use std::rc::Rc;

use rpixi_core::interface::{
    BatchMaterial, Custom, Filter, MaterialId, NodeState, Payload, PipeId, RenderError,
    RenderGroup, TextureLibrary,
};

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

/// What registered code can use.
pub struct PipeContext<'a> {
    pub gpu: &'a Gpu,
    pub resources: &'a mut GpuResources,
    pub textures: &'a TextureLibrary,
    pub stats: &'a mut RenderStats,
}

/// A custom instruction together with where it is drawn.
#[derive(Clone, Copy)]
pub struct CustomItem<'a> {
    pub custom: &'a Custom,
    pub node: &'a NodeState,
    /// Its transform, tint and alpha apply on top of those of the node.
    pub group: &'a RenderGroup,
}

/// Properties of the current target that pipelines depend on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TargetInfo {
    /// In pixels.
    pub width: u32,
    /// In pixels.
    pub height: u32,
    /// Pixels per logical unit.
    pub resolution: f32,
    pub format: wgpu::TextureFormat,
    pub depth_stencil: Option<wgpu::TextureFormat>,
    pub sample_count: u32,
    /// The stencil value that visible pixels have inside of the current masks.
    pub stencil_reference: u32,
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
    pub input: &'a wgpu::Texture,
    /// The used part of the input: x, y, width and height in pixels.
    pub input_area: [u32; 4],
    pub output: &'a wgpu::TextureView,
    pub target: TargetInfo,
    /// Whether the filter has to clear the output before it draws.
    pub clear: bool,
}

/// Runs the filters with its id, which may take several passes.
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
    use super::*;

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

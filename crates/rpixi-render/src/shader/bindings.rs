//! Buffers with uniforms and vertices, and the bind groups made of them.

use rpixi_core::interface::{
    Buffer, BufferUsage, ContentId, Pending, Revision, UniformGroup, WeakBuffer, WeakUniformGroup,
};

use super::uniforms;
use super::wgsl::UNIFORM_UNIT;
use crate::gpu::Gpu;
use crate::hash::IdMap;
use crate::registry::{GpuResources, Handle};
use crate::stats::RenderStats;

/// Dynamic offsets are multiples of this on every backend.
const UNIFORM_ALIGNMENT: usize = 256;

/// No uniform struct can be larger in WebGL2.
pub(super) const MAX_UNIFORM_SIZE: usize = 16 * 1024;

const CHUNK_SIZE: usize = 64 * 1024;

fn create(
    gpu: &Gpu,
    resources: &mut GpuResources,
    size: usize,
    usage: wgpu::BufferUsages,
) -> Handle<wgpu::Buffer> {
    let descriptor = wgpu::BufferDescriptor {
        label: Some("shader data"),
        // Empty buffers cannot be bound, and uniforms need a multiple of this.
        size: size.next_multiple_of(UNIFORM_UNIT as usize).max(16) as u64,
        usage: usage | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    };
    resources.create_buffer(gpu, &descriptor)
}

/// Writes bytes whose number may be no multiple of 4. `start` has to be one.
fn write(gpu: &Gpu, stats: &mut RenderStats, buffer: &wgpu::Buffer, start: usize, bytes: &[u8]) {
    let (whole, rest) = bytes.split_at(bytes.len() / 4 * 4);
    if !whole.is_empty() {
        gpu.queue().write_buffer(buffer, start as u64, whole);
    }
    if !rest.is_empty() {
        let mut last = [0; 4];
        last[..rest.len()].copy_from_slice(rest);
        let start = start + whole.len();
        gpu.queue().write_buffer(buffer, start as u64, &last);
    }
    stats.buffer_uploads += 1;
    stats.uploaded_bytes += bytes.len() as u64;
}

enum Source {
    Buffer(WeakBuffer),
    Uniforms(WeakUniformGroup),
}

impl Source {
    fn is_alive(&self) -> bool {
        match self {
            Self::Buffer(buffer) => buffer.is_alive(),
            Self::Uniforms(group) => group.is_alive(),
        }
    }
}

struct Copy {
    handle: Handle<wgpu::Buffer>,
    revision: Revision,
    size: usize,
    source: Source,
}

/// A buffer that is written once per call of the renderer, and divided among many instructions.
struct Chunk {
    handle: Handle<wgpu::Buffer>,
    /// What was uploaded last.
    uploaded: Vec<u8>,
}

/// A place in a [`Chunk`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Dynamic {
    pub buffer: Handle<wgpu::Buffer>,
    pub offset: u32,
}

#[derive(Default)]
pub(super) struct Buffers {
    copies: IdMap<ContentId, Copy>,
    /// Groups created on the previous and current calls, separated at `previous`.
    recent: Vec<ContentId>,
    previous: usize,
    chunks: Vec<Chunk>,
    /// Contents of all chunks one after the other for the current call.
    data: Vec<u8>,
    words: Vec<u32>,
}

impl Buffers {
    /// Uploads what changed in a buffer.
    pub fn buffer(
        &mut self,
        gpu: &Gpu,
        resources: &mut GpuResources,
        stats: &mut RenderStats,
        source: &Buffer,
    ) -> (Handle<wgpu::Buffer>, usize) {
        let id = source.id();
        let known = self.copies.get(&id);
        let known = known.filter(|copy| resources.buffers.get(copy.handle).is_some());
        let seen = known.map(|copy| copy.revision);
        let size = source.read(<[u8]>::len);
        let reusable = known
            .filter(|copy| copy.size == size)
            .map(|copy| copy.handle);
        let old = known.map(|copy| copy.handle);
        let handle = reusable.unwrap_or_else(|| {
            if let Some(old) = old {
                resources.release_buffer(old);
            }
            let usage = match source.usage() {
                BufferUsage::Vertex => wgpu::BufferUsages::VERTEX,
                BufferUsage::Index => wgpu::BufferUsages::INDEX,
                BufferUsage::Uniform => wgpu::BufferUsages::UNIFORM,
            };
            create(gpu, resources, size, usage)
        });
        let seen = seen.filter(|_| reusable.is_some());
        if let Some(buffer) = resources.buffers.touch(handle)
            && seen != Some(source.revision())
        {
            source.pending(seen, |bytes, pending| match pending {
                Pending::Nothing => {}
                Pending::Parts(parts) => {
                    for (_, range) in parts {
                        let start = range.start / 4 * 4;
                        let end = range.end.next_multiple_of(4).min(bytes.len());
                        if let Some(part) = bytes.get(start..end).filter(|part| !part.is_empty()) {
                            write(gpu, stats, buffer, start, part);
                        }
                    }
                }
                Pending::Everything => write(gpu, stats, buffer, 0, bytes),
            });
        }
        self.copies.insert(
            id,
            Copy {
                handle,
                revision: source.revision(),
                size,
                source: Source::Buffer(source.downgrade()),
            },
        );
        (handle, size)
    }

    /// Uploads a group if it changed. `None` if it has a type that is not known.
    pub fn uniforms(
        &mut self,
        gpu: &Gpu,
        resources: &mut GpuResources,
        stats: &mut RenderStats,
        group: &UniformGroup,
    ) -> Option<(Handle<wgpu::Buffer>, usize)> {
        let revision = group.revision();
        let known = self.copies.get_mut(&group.id());
        let known = known.filter(|copy| resources.buffers.get(copy.handle).is_some());
        if let Some(copy) = known {
            if let Some(buffer) = resources.buffers.touch(copy.handle)
                && copy.revision != revision
            {
                // Neither types nor lengths can change.
                group.read(|values| uniforms::pack(values, &mut self.words));
                write(gpu, stats, buffer, 0, bytemuck::cast_slice(&self.words));
                copy.revision = revision;
            }
            return Some((copy.handle, copy.size));
        }
        if !group.read(|values| uniforms::pack(values, &mut self.words)) {
            return None;
        }
        let bytes: &[u8] = bytemuck::cast_slice(&self.words);
        let handle = create(gpu, resources, bytes.len(), wgpu::BufferUsages::UNIFORM);
        if let Some(buffer) = resources.buffers.get(handle) {
            write(gpu, stats, buffer, 0, bytes);
        }
        let copy = Copy {
            handle,
            revision,
            size: bytes.len(),
            source: Source::Uniforms(group.downgrade()),
        };
        self.copies.insert(group.id(), copy);
        self.recent.push(group.id());
        Some((handle, bytes.len()))
    }

    /// Finds a place for uniforms that only one instruction of the current call has. `None` if they are too large.
    pub fn dynamic(
        &mut self,
        gpu: &Gpu,
        resources: &mut GpuResources,
        bytes: &[u8],
    ) -> Option<Dynamic> {
        if bytes.len() > MAX_UNIFORM_SIZE {
            return None;
        }
        let size = bytes.len().next_multiple_of(UNIFORM_ALIGNMENT);
        let used = self.data.len() % CHUNK_SIZE;
        if used + size > CHUNK_SIZE {
            self.data
                .resize(self.data.len().next_multiple_of(CHUNK_SIZE), 0);
        }
        let start = self.data.len();
        self.data.extend_from_slice(bytes);
        self.data.resize(start + size, 0);
        let index = start / CHUNK_SIZE;
        while self.chunks.len() <= index {
            let handle = create(gpu, resources, CHUNK_SIZE, wgpu::BufferUsages::UNIFORM);
            self.chunks.push(Chunk {
                handle,
                uploaded: Vec::new(),
            });
        }
        let buffer = self.chunks[index].handle;
        resources.buffers.touch(buffer);
        Some(Dynamic {
            buffer,
            offset: (start % CHUNK_SIZE) as u32,
        })
    }

    /// Uploads the places that were given out since the last call, if their contents are new.
    pub fn flush(&mut self, gpu: &Gpu, resources: &GpuResources, stats: &mut RenderStats) {
        for (chunk, data) in self.chunks.iter_mut().zip(self.data.chunks(CHUNK_SIZE)) {
            if chunk.uploaded.starts_with(data) {
                continue;
            }
            if let Some(buffer) = resources.buffers.get(chunk.handle) {
                write(gpu, stats, buffer, 0, data);
            }
            chunk.uploaded.clear();
            chunk.uploaded.extend_from_slice(data);
        }
        self.data.clear();
    }

    /// Called after submission, even without idle collection. A scene can replace all of its
    /// groups each frame. Check last call's additions once, then revisit survivors on the
    /// same schedule as bind groups, even if no more groups are created.
    pub fn end_call(&mut self, resources: &mut GpuResources, sweep: bool) {
        if sweep {
            self.copies.retain(|_, copy| {
                if let Source::Uniforms(group) = &copy.source
                    && !group.is_alive()
                {
                    resources.release_buffer(copy.handle);
                    return false;
                }
                true
            });
            self.recent.drain(..self.previous);
        } else {
            for id in self.recent.drain(..self.previous) {
                if let Some(copy) = self.copies.get(&id)
                    && !copy.source.is_alive()
                {
                    resources.release_buffer(copy.handle);
                    self.copies.remove(&id);
                }
            }
        }
        self.previous = self.recent.len();
    }

    /// Frees what belongs to nothing any more, or was not used for a while.
    pub fn release_idle(&mut self, resources: &mut GpuResources, max_idle_ms: Option<f64>) {
        self.copies.retain(|_, copy| {
            let is_gone = !copy.source.is_alive();
            let is_idle =
                max_idle_ms.is_some_and(|max| resources.buffers.collectable(copy.handle, max));
            if is_gone || is_idle {
                resources.release_buffer(copy.handle);
            }
            !is_gone && !is_idle
        });
    }
}

/// For how many calls of the renderer bind groups with given views or samplers are kept. Those can be new every time.
const MAX_IDLE_CALLS: u32 = 16;

/// After this many new ones, the same goes for all others. A texture of a shader can be new in every frame too.
const MIN_NEW: usize = 256;

struct CachedBindGroup<G> {
    bind_group: G,
    /// All groups contributing a uniform buffer. None of them may disappear while this key is in use.
    uniforms: Box<[WeakUniformGroup]>,
    last_used_ms: f64,
    last_call: u32,
}

/// Names a bind group: its layout, and what is bound in the order of the layout.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub(super) struct BindGroupKey {
    pub layout: u32,
    pub entries: Vec<u64>,
    /// What has no number, in the order of the [`GIVEN`] entries.
    pub views: Vec<wgpu::TextureView>,
    pub samplers: Vec<wgpu::Sampler>,
}

/// Stands for a view or a sampler among the entries of a key.
pub(super) const GIVEN: u64 = u64::MAX;

/// Tests use something simpler than bind groups.
pub(super) struct BindGroups<G = wgpu::BindGroup> {
    cached: IdMap<BindGroupKey, CachedBindGroup<G>>,
    /// Counts the calls of the renderer.
    call: u32,
    /// How many without given views or samplers were created since those that are idle were forgotten.
    added: usize,
}

impl<G> Default for BindGroups<G> {
    fn default() -> Self {
        Self {
            cached: IdMap::default(),
            call: 0,
            added: 0,
        }
    }
}

impl<G: Clone> BindGroups<G> {
    #[cfg(test)]
    fn get(&mut self, key: &BindGroupKey, now_ms: f64, create: impl FnOnce() -> G) -> G {
        self.get_with_uniforms(key, now_ms, || (create(), Box::default()))
    }

    pub fn get_with_uniforms(
        &mut self,
        key: &BindGroupKey,
        now_ms: f64,
        create: impl FnOnce() -> (G, Box<[WeakUniformGroup]>),
    ) -> G {
        if let Some(cached) = self.cached.get_mut(key) {
            cached.last_used_ms = now_ms;
            cached.last_call = self.call;
            return cached.bind_group.clone();
        }
        let (bind_group, uniforms) = create();
        let cached = CachedBindGroup {
            bind_group: bind_group.clone(),
            uniforms,
            last_used_ms: now_ms,
            last_call: self.call,
        };
        self.cached.insert(key.clone(), cached);
        self.added += usize::from(!key.entries.contains(&GIVEN));
        bind_group
    }

    /// Returns whether this call also checked the owners of uniform buffers.
    pub fn end_call(&mut self) -> bool {
        self.call = self.call.wrapping_add(1);
        let call = self.call;
        if call.is_multiple_of(MAX_IDLE_CALLS) {
            let has_many = self.added >= MIN_NEW;
            if has_many {
                self.added = 0;
            }
            self.cached.retain(|key, cached| {
                (!has_many && !key.entries.contains(&GIVEN)
                    || call.wrapping_sub(cached.last_call) <= MAX_IDLE_CALLS)
                    && cached.uniforms.iter().all(WeakUniformGroup::is_alive)
            });
            return true;
        }
        false
    }

    /// Keys never come back once a buffer or texture was replaced, so all of them go sooner or later.
    pub fn release_idle(&mut self, now_ms: f64, max_idle_ms: f64) {
        self.cached.retain(|_, cached| {
            !crate::registry::expired(now_ms, cached.last_used_ms, max_idle_ms)
                && cached.uniforms.iter().all(WeakUniformGroup::is_alive)
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(entry: u64) -> BindGroupKey {
        BindGroupKey {
            entries: vec![entry, GIVEN],
            ..BindGroupKey::default()
        }
    }

    #[test]
    fn bind_groups_stay_as_long_as_they_are_used() {
        let mut groups = BindGroups::<u64>::default();
        let numbered = BindGroupKey {
            entries: vec![7],
            ..BindGroupKey::default()
        };
        groups.get(&numbered, 0.0, || 7);
        let mut most = 0;
        for call in 0..200_u32 {
            let now = f64::from(call);
            // Every other call needs it, and a new one every time.
            if call % 2 == 0 {
                let group = groups.get(&key(1), now, || {
                    assert_eq!(call, 0, "created again");
                    1
                });
                assert_eq!(group, 1);
            }
            groups.get(&key(u64::from(call) + 100), now, || 2);
            groups.end_call();
            most = most.max(groups.cached.len());
        }
        assert!(most <= 2 + 2 * MAX_IDLE_CALLS as usize, "{most}");
        // Those that only have numbers wait for the time.
        groups.get(&numbered, 300.0, || unreachable!("created again"));
        groups.release_idle(300.0, 0.0);
        assert_eq!(groups.cached.len(), 1);
    }

    #[test]
    fn every_uniform_in_a_binding_must_still_have_an_owner() {
        use std::rc::Rc;

        let first = UniformGroup::new([("x", 1.0.into())]);
        let second = UniformGroup::new([("y", 2.0.into())]);
        let last = second.clone();
        let numbered = BindGroupKey {
            entries: vec![1, 2],
            ..BindGroupKey::default()
        };
        let mut groups = BindGroups::default();
        let resource = Rc::new(());
        let weak = Rc::downgrade(&resource);
        groups.get_with_uniforms(&numbered, 0.0, || {
            (resource, Box::new([first.downgrade(), second.downgrade()]))
        });
        drop(second);
        for _ in 0..2 * MAX_IDLE_CALLS {
            groups.end_call();
        }
        assert_eq!(weak.strong_count(), 1);
        groups.get(&numbered, 0.0, || unreachable!("a clone still owns it"));
        drop(last);
        for _ in 0..MAX_IDLE_CALLS {
            groups.end_call();
        }
        assert_eq!(weak.strong_count(), 0);
        assert!(groups.cached.is_empty());

        let resource = Rc::new(());
        let weak = Rc::downgrade(&resource);
        groups.get_with_uniforms(&numbered, 0.0, || (resource, Box::new([first.downgrade()])));
        groups.release_idle(0.0, 0.0);
        assert_eq!(weak.strong_count(), 1);
        drop(first);
        groups.release_idle(0.0, 0.0);
        assert_eq!(weak.strong_count(), 0);
    }

    #[test]
    fn transient_bindings_are_bounded_even_without_later_insertions() {
        let mut groups = BindGroups::default();
        let mut peak = 0;
        for call in 0..100 {
            for slot in 0..8 {
                let owner = UniformGroup::new([("x", 1.0.into())]);
                let key = BindGroupKey {
                    entries: vec![call * 8 + slot],
                    ..BindGroupKey::default()
                };
                groups.get_with_uniforms(&key, 0.0, || ((), Box::new([owner.downgrade()])));
            }
            peak = peak.max(groups.cached.len());
            groups.end_call();
        }
        assert!(peak <= 8 * MAX_IDLE_CALLS as usize, "{peak}");
        for _ in 0..MAX_IDLE_CALLS {
            groups.end_call();
        }
        assert!(groups.cached.is_empty());
    }

    #[test]
    fn many_new_numbers_do_not_pile_up() {
        const NEW: u64 = 10;
        let numbered = |entry| BindGroupKey {
            entries: vec![entry],
            ..BindGroupKey::default()
        };
        let mut groups = BindGroups::<u64>::default();
        let mut most = 0;
        for call in 0..1_000 {
            let group = groups.get(&numbered(1), 0.0, || {
                assert_eq!(call, 0, "created again");
                1
            });
            assert_eq!(group, 1);
            for index in 0..NEW {
                groups.get(&numbered(2 + call * NEW + index), 0.0, || 2);
            }
            groups.end_call();
            most = most.max(groups.cached.len());
        }
        let in_time = 2 * MAX_IDLE_CALLS as usize * NEW as usize;
        assert!(most <= MIN_NEW + 2 * in_time, "{most}");
    }
}

//! Buffers on the GPU that grow, and copies of them that know what changed.

use std::ops::Range;

use rpixi_core::interface::RenderError;

use crate::gpu::Gpu;
use crate::registry::{GpuResources, Handle};
use crate::stats::RenderStats;

/// A buffer that is replaced by a larger one when needed.
#[derive(Debug)]
pub(crate) struct GrowingBuffer {
    label: &'static str,
    usage: wgpu::BufferUsages,
    buffer: Option<(Handle<wgpu::Buffer>, wgpu::Buffer)>,
}

impl GrowingBuffer {
    pub const fn new(label: &'static str, usage: wgpu::BufferUsages) -> Self {
        Self {
            label,
            usage,
            buffer: None,
        }
    }

    pub fn get(&self) -> Option<&wgpu::Buffer> {
        self.buffer.as_ref().map(|(_, buffer)| buffer)
    }

    /// Makes room for `size` bytes. Returns whether there is a new buffer, whose content is undefined.
    pub fn reserve(
        &mut self,
        gpu: &Gpu,
        resources: &mut GpuResources,
        size: usize,
    ) -> Result<bool, RenderError> {
        let size = size as u64;
        let current = self.get().map_or(0, wgpu::Buffer::size);
        // A buffer that became much too large is given back.
        if self.buffer.is_some() && size <= current && (current <= 1 << 16 || size >= current / 4) {
            return Ok(false);
        }
        let max = gpu.limits().max_buffer_size;
        if size > max {
            return Err(RenderError::Gpu(format!(
                "a buffer of {size} bytes is not possible, only {max}"
            )));
        }
        let grown = if size > current {
            current + current / 2
        } else {
            0
        };
        let size = size.max(grown).max(256).next_multiple_of(256).min(max);
        self.release(resources);
        let descriptor = wgpu::BufferDescriptor {
            label: Some(self.label),
            size,
            usage: self.usage | wgpu::BufferUsages::COPY_DST,
            // Once a browser has lost its GPU process, mapping throws and wgpu turns that into a panic.
            mapped_at_creation: false,
        };
        let handle = resources.create_buffer(gpu, &descriptor);
        let buffer = resources.buffers.get(handle).cloned();
        self.buffer = buffer.map(|buffer| (handle, buffer));
        Ok(true)
    }

    /// Offset and length have to be multiples of 4 and fit.
    pub fn write(&self, gpu: &Gpu, stats: &mut RenderStats, offset: usize, bytes: &[u8]) {
        if let Some(buffer) = self.get()
            && !bytes.is_empty()
        {
            gpu.queue().write_buffer(buffer, offset as u64, bytes);
            stats.buffer_uploads += 1;
            stats.uploaded_bytes += bytes.len() as u64;
        }
    }

    pub fn release(&mut self, resources: &mut GpuResources) {
        if let Some((handle, _)) = self.buffer.take() {
            resources.release_buffer(handle);
        }
    }
}

const CHUNK: usize = 128;
/// Writing this many unchanged bytes costs less than another call.
const CALL_COST: usize = 16 * 1024;
/// The same for a copy on the GPU, see [`Patches`].
const COPY_COST: usize = 3 * 1024;

/// Which parts of some bytes changed, in units of [`CHUNK`].
#[derive(Debug, Default)]
struct Dirty {
    words: Vec<u64>,
    any: bool,
}

impl Dirty {
    fn mark(&mut self, range: Range<usize>) {
        if range.is_empty() {
            return;
        }
        self.any = true;
        let (first, last) = (range.start / CHUNK, (range.end - 1) / CHUNK);
        if self.words.len() <= last / 64 {
            self.words.resize(last / 64 + 1, 0);
        }
        let words = self.words.iter_mut().enumerate();
        for (index, word) in words.take(last / 64 + 1).skip(first / 64) {
            let mut bits = u64::MAX;
            if index == first / 64 {
                bits &= u64::MAX << (first % 64);
            }
            if index == last / 64 {
                bits &= u64::MAX >> (63 - last % 64);
            }
            *word |= bits;
        }
    }

    /// Calls `add` with ranges that contain all changes, in order, and forgets them.
    fn drain(&mut self, length: usize, mut add: impl FnMut(Range<usize>)) {
        if !std::mem::take(&mut self.any) {
            return;
        }
        for (index, word) in self.words.iter_mut().enumerate() {
            let mut bits = std::mem::take(word);
            while bits != 0 {
                let first = bits.trailing_zeros();
                let count = (bits >> first).trailing_ones();
                bits &= !(u64::MAX >> (64 - count) << first);
                let start = (index * 64 + first as usize) * CHUNK;
                let end = (start + count as usize * CHUNK).min(length);
                // Parts beyond the end changed before the bytes became fewer.
                if start < end {
                    add(start..end);
                }
            }
        }
    }
}

/// Calls `write` with fewer ranges, which also contain gaps of up to `max_gap` bytes.
fn merge(ranges: &[Range<usize>], max_gap: usize, mut write: impl FnMut(Range<usize>)) {
    let mut ranges = ranges.iter().cloned();
    let Some(mut open) = ranges.next() else {
        return;
    };
    for range in ranges {
        if range.start - open.end <= max_gap {
            open.end = range.end;
        } else {
            write(std::mem::replace(&mut open, range));
        }
    }
    write(open);
}

/// Many small changes of large buffers. They travel together in one buffer, and the GPU puts them into place. That is
/// faster than many calls, and than uploading everything between them.
#[derive(Debug)]
pub(crate) struct Patches {
    data: Vec<u8>,
    /// Buffers with the number of copies into each of them.
    targets: Vec<(wgpu::Buffer, usize)>,
    /// Where each part belongs, one after the other in `data`.
    copies: Vec<Range<usize>>,
    staging: GrowingBuffer,
    /// Kept to not allocate it every time.
    ranges: Vec<Range<usize>>,
}

impl Default for Patches {
    fn default() -> Self {
        Self {
            data: Vec::new(),
            targets: Vec::new(),
            copies: Vec::new(),
            staging: GrowingBuffer::new("patches", wgpu::BufferUsages::COPY_SRC),
            ranges: Vec::new(),
        }
    }
}

impl Patches {
    /// Uploads what was collected. The commands have to be submitted before those that need the buffers.
    pub fn finish(
        &mut self,
        gpu: &Gpu,
        resources: &mut GpuResources,
        stats: &mut RenderStats,
    ) -> Result<Option<wgpu::CommandBuffer>, RenderError> {
        if self.copies.is_empty() {
            return Ok(None);
        }
        self.staging.reserve(gpu, resources, self.data.len())?;
        self.staging.write(gpu, stats, 0, &self.data);
        self.data.clear();
        let Some(staging) = self.staging.get() else {
            return Ok(None);
        };
        let mut encoder = gpu.device().create_command_encoder(&Default::default());
        let mut start = 0;
        let mut copies = self.copies.drain(..);
        for (target, count) in self.targets.drain(..) {
            for to in copies.by_ref().take(count) {
                let size = to.len() as u64;
                encoder.copy_buffer_to_buffer(staging, start, &target, to.start as u64, size);
                start += size;
            }
        }
        Ok(Some(encoder.finish()))
    }
}

/// Bytes in memory together with their copy on the GPU. All offsets and lengths are multiples of 4.
#[derive(Debug)]
pub(crate) struct MirroredBuffer {
    /// As words, so that vertices and indices in them are aligned.
    words: Vec<u32>,
    dirty: Dirty,
    buffer: GrowingBuffer,
}

impl MirroredBuffer {
    pub const fn new(label: &'static str, usage: wgpu::BufferUsages) -> Self {
        Self {
            words: Vec::new(),
            dirty: Dirty {
                words: Vec::new(),
                any: false,
            },
            buffer: GrowingBuffer::new(label, usage),
        }
    }

    pub const fn len(&self) -> usize {
        self.words.len() * 4
    }

    pub fn clear(&mut self) {
        self.words.clear();
    }

    pub fn reserve(&mut self, additional: usize) {
        self.words.reserve(additional / 4);
    }

    /// Appends zeros and lends them. The caller has to fill them, they count as changed.
    pub fn append(&mut self, length: usize) -> &mut [u8] {
        let start = self.len();
        self.words.resize((start + length) / 4, 0);
        self.dirty.mark(start..start + length);
        &mut bytemuck::cast_slice_mut(&mut self.words)[start..]
    }

    /// Lends a part that is going to change. Empty if it is out of range.
    pub fn change(&mut self, range: Range<usize>) -> &mut [u8] {
        match bytemuck::cast_slice_mut(&mut self.words).get_mut(range.clone()) {
            Some(bytes) => {
                self.dirty.mark(range);
                bytes
            }
            None => &mut [],
        }
    }

    /// Replaces a part, which only counts as changed if it is different. The rest keeps its length.
    pub fn set(&mut self, offset: usize, bytes: &[u8]) {
        let end = offset + bytes.len();
        if self.len() < end {
            self.words.resize(end / 4, 0);
        } else if bytemuck::cast_slice::<_, u8>(&self.words)[offset..end] == *bytes {
            return;
        }
        bytemuck::cast_slice_mut(&mut self.words)[offset..end].copy_from_slice(bytes);
        self.dirty.mark(offset..end);
    }

    /// Uploads what changed, perhaps as patches if there are any. Returns whether there is a new buffer.
    pub fn upload(
        &mut self,
        gpu: &Gpu,
        resources: &mut GpuResources,
        stats: &mut RenderStats,
        patches: &mut Patches,
    ) -> Result<bool, RenderError> {
        let Self {
            words,
            dirty,
            buffer,
        } = self;
        let bytes: &[u8] = bytemuck::cast_slice(words);
        if bytes.is_empty() || !dirty.any && buffer.get().is_some() {
            return Ok(false);
        }
        let is_new = buffer.reserve(gpu, resources, bytes.len())?;
        if is_new {
            *dirty = Dirty::default();
            buffer.write(gpu, stats, 0, bytes);
        } else {
            let ranges = &mut patches.ranges;
            ranges.clear();
            let mut changed = 0;
            dirty.drain(bytes.len(), |range| {
                changed += range.len();
                ranges.push(range);
            });
            let mut cost = 0;
            merge(ranges, CALL_COST, |range| cost += CALL_COST + range.len());
            let patch_cost = 2 * CALL_COST + ranges.len() * COPY_COST + changed;
            // WebGL2 cannot copy other buffers into one with indices.
            let is_possible = !buffer.usage.contains(wgpu::BufferUsages::INDEX);
            match buffer.get() {
                Some(target) if is_possible && patch_cost < cost => {
                    for range in &*ranges {
                        patches.data.extend_from_slice(&bytes[range.clone()]);
                    }
                    patches.targets.push((target.clone(), ranges.len()));
                    patches.copies.append(ranges);
                }
                _ => merge(ranges, CALL_COST, |range| {
                    buffer.write(gpu, stats, range.start, &bytes[range]);
                }),
            }
        }
        Ok(is_new)
    }

    pub fn get(&self) -> Option<&wgpu::Buffer> {
        self.buffer.get()
    }

    pub fn release(&mut self, resources: &mut GpuResources) {
        self.buffer.release(resources);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drained(ranges: &[[usize; 2]], length: usize) -> Vec<[usize; 2]> {
        let mut dirty = Dirty::default();
        for &[start, end] in ranges {
            dirty.mark(start..end);
        }
        let mut result = Vec::new();
        let mut parts = Vec::new();
        dirty.drain(length, |range| parts.push(range));
        dirty.drain(length, |_| panic!("the changes were not forgotten"));
        merge(&parts, 2 * CHUNK, |range| {
            result.push([range.start, range.end]);
        });
        result
    }

    #[test]
    fn changes_are_joined_if_they_are_close() {
        let far = 100 * CHUNK;
        assert_eq!(drained(&[], 0), [[0; 2]; 0]);
        assert_eq!(drained(&[[3, 3]], CHUNK), [[0; 2]; 0]);
        assert_eq!(drained(&[[3, 4]], CHUNK), [[0, CHUNK]]);
        assert_eq!(
            drained(
                &[[far, far + 1], [0, 4], [3 * CHUNK, 3 * CHUNK + 4]],
                2 * far
            ),
            [[0, 4 * CHUNK], [far, far + CHUNK]]
        );
        let across_words = [60 * CHUNK, 200 * CHUNK];
        assert_eq!(drained(&[across_words], 300 * CHUNK), [across_words]);
        // The second change was in a part that no longer exists.
        assert_eq!(drained(&[[0, 4], [far, far + 1]], CHUNK), [[0, CHUNK]]);
    }

    #[test]
    fn the_same_bytes_are_no_change() {
        let mut buffer = MirroredBuffer::new("test", wgpu::BufferUsages::UNIFORM);
        buffer.set(4, &[1, 2, 3, 4]);
        assert_eq!(
            bytemuck::cast_slice::<_, u8>(&buffer.words),
            [0, 0, 0, 0, 1, 2, 3, 4]
        );
        buffer.dirty = Dirty::default();
        buffer.set(4, &[1, 2, 3, 4]);
        assert!(!buffer.dirty.any);
        buffer.set(0, &[1, 0, 0, 0]);
        assert!(buffer.dirty.any);
    }
}

//! Only commands that change the current pass have to be sent to wgpu.

use wgpu::IndexFormat;

// Cover the slots used by rpixi. A custom pipe can use more, in which case the command always goes through.
const GROUPS: usize = 4;
const VERTICES: usize = 8;

/// Keep the handles themselves. A new pipeline, group or buffer can be created at the same address as the previous
/// one, and the same buffer may be in several slices.
pub(super) struct State<P = wgpu::RenderPipeline, G = wgpu::BindGroup, B = wgpu::Buffer> {
    pipeline: Option<P>,
    pub stencil: Option<u32>,
    groups: [Option<Group<G>>; GROUPS],
    vertices: [Option<Slice<B>>; VERTICES],
    indices: Option<(Slice<B>, IndexFormat)>,
}

impl<P, G, B> Default for State<P, G, B> {
    fn default() -> Self {
        Self {
            pipeline: None,
            stencil: None,
            groups: [const { None }; GROUPS],
            vertices: [const { None }; VERTICES],
            indices: None,
        }
    }
}

struct Group<G> {
    handle: G,
    // A batch or mesh typically has zero or one dynamic offset. Neither needs an allocation.
    first: Option<u32>,
    rest: Vec<u32>,
}

struct Slice<B> {
    buffer: B,
    offset: u64,
    size: u64,
}

impl<P: Clone + Eq, G: Clone + Eq, B: Clone + Eq> State<P, G, B> {
    /// Each method returns true when the pass needs the command.
    pub fn pipeline(&mut self, pipeline: &P) -> bool {
        if self.pipeline.as_ref() == Some(pipeline) {
            return false;
        }
        self.pipeline = Some(pipeline.clone());
        true
    }

    pub fn group(&mut self, index: u32, group: Option<&G>, offsets: &[u32]) -> bool {
        let Some(slot) = self.groups.get_mut(index as usize) else {
            return true;
        };
        let Some(group) = group else {
            *slot = None;
            return true;
        };
        let first = offsets.first().copied();
        let rest = offsets.get(1..).unwrap_or_default();
        if let Some(known) = slot {
            if known.handle != *group {
                known.handle = group.clone();
            } else if known.first == first && known.rest == rest {
                return false;
            }
            known.first = first;
            known.rest.clear();
            known.rest.extend_from_slice(rest);
        } else {
            *slot = Some(Group {
                handle: group.clone(),
                first,
                rest: rest.to_vec(),
            });
        }
        true
    }

    pub fn vertex(&mut self, slot: u32, slice: Option<(&B, u64, u64)>) -> bool {
        let Some(known) = self.vertices.get_mut(slot as usize) else {
            return true;
        };
        let Some((buffer, offset, size)) = slice else {
            *known = None;
            return true;
        };
        if let Some(previous) = known
            && previous.buffer == *buffer
        {
            let changed = previous.offset != offset || previous.size != size;
            previous.offset = offset;
            previous.size = size;
            return changed;
        }
        *known = Some(Slice {
            buffer: buffer.clone(),
            offset,
            size,
        });
        true
    }

    pub fn index(&mut self, buffer: &B, offset: u64, size: u64, format: IndexFormat) -> bool {
        if let Some((previous, old_format)) = &self.indices
            && previous.buffer == *buffer
            && previous.offset == offset
            && previous.size == size
            && *old_format == format
        {
            return false;
        }
        self.indices = Some((
            Slice {
                buffer: buffer.clone(),
                offset,
                size,
            },
            format,
        ));
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    type Commands = State<u32, u32, u32>;

    #[test]
    fn bindings_include_the_slot_and_all_offsets_in_order() {
        let mut state = Commands::default();
        for offsets in [
            &[][..],
            &[0],
            &[256],
            &[256, 512],
            &[512, 256],
            &[512, 256, 0],
            &[],
        ] {
            assert!(state.group(1, Some(&1), offsets));
            assert!(!state.group(1, Some(&1), offsets));
            assert!(state.group(0, Some(&1), offsets));
            assert!(!state.group(1, Some(&1), offsets));
        }
        assert!(state.group(1, Some(&2), &[]));
        assert!(state.group(1, None, &[]));
        assert!(state.group(1, Some(&2), &[]));
        assert!(!state.group(0, Some(&1), &[]));
        assert!(state.group(u32::MAX, Some(&1), &[]));
        assert!(state.group(u32::MAX, Some(&1), &[]));
    }

    #[test]
    fn changing_only_one_part_of_a_slice_needs_a_command() {
        let mut state = Commands::default();
        for slice in [(&1, 0, 4), (&2, 0, 4), (&2, 4, 4), (&2, 4, 8)] {
            assert!(state.vertex(0, Some(slice)));
            assert!(state.vertex(1, Some(slice)));
            assert!(!state.vertex(0, Some(slice)));
            let (b, offset, size) = slice;
            assert!(state.index(b, offset, size, IndexFormat::Uint16));
            assert!(!state.index(b, offset, size, IndexFormat::Uint16));
        }
        assert!(state.index(&2, 4, 8, IndexFormat::Uint32));
        assert!(state.vertex(0, None));
        assert!(state.vertex(0, Some((&2, 4, 8))));
        assert!(!state.vertex(1, Some((&2, 4, 8))));
        assert!(state.vertex(u32::MAX, None));
    }

    #[test]
    fn one_pipeline_and_geometry_different_transforms() {
        let mut state = Commands::default();
        for i in 0..1000 {
            assert_eq!(state.pipeline(&10), i == 0);
            assert_eq!(state.group(0, Some(&1), &[0]), i == 0);
            assert!(state.group(1, Some(&2), &[i * 256]));
            assert_eq!(state.group(2, Some(&3), &[]), i == 0);
            assert_eq!(state.vertex(0, Some((&5, 0, 48))), i == 0);
            assert_eq!(state.index(&6, 0, 24, IndexFormat::Uint32), i == 0);
        }
        assert!(state.pipeline(&20));
        assert!(state.pipeline(&10));
        assert!(!state.pipeline(&10));
    }
}

//! Draw calls that are recorded once and used again.

use std::ops::Range;

use super::pipeline::TargetFormat;
use crate::gpu::Gpu;
use crate::hash::IdMap;

/// With fewer batches, there is little to save.
const MIN_BATCHES: usize = 8;
/// How many calls of the renderer they are kept for without being used. A scene can be drawn into several targets in
/// turn.
const MAX_IDLE: u32 = 16;

/// The [`GlobalUniforms`](crate::shader::GlobalUniforms) of a group.
#[derive(Clone, Copy, Debug)]
pub(crate) struct GroupGlobals<'a> {
    pub bind_group: &'a wgpu::BindGroup,
    /// The dynamic offset for ordinary batches.
    pub usual: u32,
    /// The one for batches inside of a section that is composited on its own.
    pub isolated: u32,
}

/// What recorded draw calls depend on, apart from the batches and their resources.
#[derive(PartialEq, Eq, Hash)]
struct Key {
    batches: Range<u32>,
    target: TargetFormat,
    bind_group: wgpu::BindGroup,
    offsets: [u32; 2],
}

pub(super) struct Bundle {
    pub commands: wgpu::RenderBundle,
    pub draw_calls: u32,
    pub elements: u32,
    /// The same commands, to compare them with those that are needed later.
    #[cfg(debug_assertions)]
    pub list: super::command_list::CommandList,
}

struct Known {
    /// Missing until the same is drawn a second time, because recording takes longer than drawing.
    bundle: Option<Bundle>,
    last_used: u32,
}

/// The bundles of a group. They have to be forgotten when its batches or their resources change, but not when only the
/// content of buffers does.
#[derive(Default)]
pub(super) struct Bundles {
    known: IdMap<Key, Known>,
}

impl Bundles {
    pub fn clear(&mut self) {
        self.known.clear();
    }

    /// Forgets those that were not used for a while.
    pub fn release_idle(&mut self, now: u32) {
        self.known
            .retain(|_, known| now.wrapping_sub(known.last_used) < MAX_IDLE);
    }

    /// Returns the bundle with these batches, which `record` creates if it is worthwhile.
    pub fn get(
        &mut self,
        batches: &Range<u32>,
        target: &TargetFormat,
        globals: &GroupGlobals<'_>,
        now: u32,
        record: impl FnOnce() -> Bundle,
    ) -> Option<&Bundle> {
        if batches.len() < MIN_BATCHES {
            return None;
        }
        let key = Key {
            batches: batches.clone(),
            target: *target,
            bind_group: globals.bind_group.clone(),
            offsets: [globals.usual, globals.isolated],
        };
        let mut is_new = false;
        let known = self.known.entry(key).or_insert_with(|| {
            is_new = true;
            Known {
                bundle: None,
                last_used: now,
            }
        });
        known.last_used = now;
        if !is_new && known.bundle.is_none() {
            known.bundle = Some(record());
        }
        known.bundle.as_ref()
    }
}

/// Starts to record commands for passes with this format.
pub(super) fn encoder<'a>(gpu: &'a Gpu, target: &TargetFormat) -> wgpu::RenderBundleEncoder<'a> {
    let depth_stencil = target
        .depth_stencil
        .map(|format| wgpu::RenderBundleDepthStencil {
            format,
            depth_read_only: target.depth_read_only,
            stencil_read_only: target.stencil_read_only,
        });
    gpu.device()
        .create_render_bundle_encoder(&wgpu::RenderBundleEncoderDescriptor {
            label: Some("batches"),
            color_formats: &target.colors[..target.colors.iter().flatten().count()],
            depth_stencil,
            sample_count: target.samples,
            multiview: None,
        })
}

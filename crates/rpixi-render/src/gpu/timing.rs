//! When passes begin and end on the GPU, for measurements on the desktop.

use std::sync::mpsc;

use rpixi_core::interface::RenderError;

use super::Gpu;

/// As many as a set can have.
const QUERIES: u32 = wgpu::QUERY_SET_MAX_QUERIES;

/// What the passes write into.
#[derive(Default)]
pub(super) struct Timing {
    sets: Vec<wgpu::QuerySet>,
    /// Each has two queries.
    passes: u32,
}

/// Where a pass writes when it begins and ends.
pub struct PassTimes {
    set: wgpu::QuerySet,
    first: u32,
}

impl PassTimes {
    /// For the descriptor of the pass.
    pub const fn writes(&self) -> wgpu::RenderPassTimestampWrites<'_> {
        wgpu::RenderPassTimestampWrites {
            query_set: &self.set,
            beginning_of_pass_write_index: Some(self.first),
            end_of_pass_write_index: Some(self.first + 1),
        }
    }
}

impl Gpu {
    /// Passes after that many are not timed. Metal only allows 32 sets of queries for all devices of a process together,
    /// and a device is lost when it asks for more. So some are left for others, but not enough to time two devices for
    /// that long at once.
    pub const MOST_TIMED_PASSES: usize = 24 * QUERIES as usize / 2;

    /// Lets the GPU note when every pass begins and ends, from now on until [`Gpu::take_pass_times`], but not for more
    /// than [`Gpu::MOST_TIMED_PASSES`].
    ///
    /// Returns whether it can do this at all. It needs [`wgpu::Features::TIMESTAMP_QUERY`], which has to be asked for
    /// with [`GpuOptions::optional_features`](super::GpuOptions::optional_features). Never in browsers, where a page
    /// can add timestamps to all passes by itself.
    ///
    /// Renderers that [share](Gpu::share) a device are timed together. One that opens another device after a loss is
    /// not timed any more.
    pub fn time_passes(&self) -> bool {
        let can_time = !cfg!(target_arch = "wasm32")
            && self.features().contains(wgpu::Features::TIMESTAMP_QUERY);
        if can_time {
            self.0.timing.replace(Some(Timing::default()));
        }
        can_time
    }

    /// Where the next pass has to write, if they are timed. Each call counts as one pass, so it has to get what this
    /// returns. All passes of the renderer do. Pipes that begin some by themselves should call this as well. Otherwise
    /// these are missing, and the renderer does not know that there are too many for a single submission.
    pub fn time_next_pass(&self) -> Option<PassTimes> {
        if cfg!(target_arch = "wasm32") {
            return None;
        }
        let begun = &self.0.begun_passes;
        begun.set(begun.get().wrapping_add(1));
        let mut timing = self.0.timing.borrow_mut();
        let Timing { sets, passes } = timing.as_mut()?;
        if *passes as usize == Self::MOST_TIMED_PASSES {
            return None;
        }
        let first = *passes * 2 % QUERIES;
        if first == 0 {
            sets.push(self.device().create_query_set(&wgpu::QuerySetDescriptor {
                label: Some("pass times"),
                ty: wgpu::QueryType::Timestamp,
                count: QUERIES,
            }));
        }
        let set = sets.last()?.clone();
        *passes += 1;
        Some(PassTimes { set, first })
    }

    /// Changes by one with every pass, whether they are timed or not. Always the same in browsers.
    pub(crate) fn begun_passes(&self) -> u32 {
        self.0.begun_passes.get()
    }

    /// How many passes were noted since [`Gpu::time_passes`]. So whoever draws can tell which ones belong to a frame.
    pub fn timed_passes(&self) -> usize {
        let timing = self.0.timing.borrow();
        timing.as_ref().map_or(0, |timing| timing.passes as usize)
    }

    /// Waits for the GPU, and returns when each pass began and ended, in nanoseconds since the first one began, and in
    /// the order in which they were recorded. Passes can overlap. No more are noted until [`Gpu::time_passes`].
    ///
    /// Fails if the device is lost, or if something that was recorded has not been submitted.
    pub fn take_pass_times(&self) -> Result<Vec<[f64; 2]>, RenderError> {
        let Some(Timing { sets, passes }) = self.0.timing.take() else {
            return Ok(Vec::new());
        };
        if passes == 0 {
            return Ok(Vec::new());
        }
        let failed = |error: &dyn std::fmt::Display| {
            self.explain(RenderError::Gpu(format!("no times of passes: {error}")))
        };
        let device = self.device();
        let wait = || {
            let waited = device.poll(wgpu::PollType::wait_indefinitely());
            waited.map_err(|error| failed(&error))
        };
        // Metal does not wait for the last passes before it copies what they write.
        wait()?;
        let buffer = |usage| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("pass times"),
                size: u64::from(passes) * 2 * u64::from(wgpu::QUERY_SIZE),
                usage,
                mapped_at_creation: false,
            })
        };
        let resolved = buffer(wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC);
        let readable = buffer(wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ);
        let mut encoder = device.create_command_encoder(&Default::default());
        for (index, set) in (0..).zip(&sets) {
            let start = index * QUERIES;
            let count = (passes * 2 - start).min(QUERIES);
            let offset = u64::from(start) * u64::from(wgpu::QUERY_SIZE);
            encoder.resolve_query_set(set, 0..count, &resolved, offset);
        }
        encoder.copy_buffer_to_buffer(&resolved, 0, &readable, 0, None);
        self.submit([encoder.finish()]);

        let (sender, receiver) = mpsc::channel();
        readable.map_async(wgpu::MapMode::Read, .., move |mapped| {
            _ = sender.send(mapped);
        });
        wait()?;
        let mapped = receiver.try_recv().map_err(|error| failed(&error))?;
        mapped.map_err(|error| failed(&error))?;
        let bytes = readable.get_mapped_range(..);
        let bytes = bytes.map_err(|error| failed(&error))?;
        let ticks = bytes.as_chunks().0.iter().copied().map(u64::from_le_bytes);
        let first = ticks.clone().min().unwrap_or_default();
        // wgpu sets everything to zero that was never written.
        if first == 0 {
            return Err(failed(&"some were not submitted"));
        }
        let period = f64::from(self.queue().get_timestamp_period());
        let times: Vec<f64> = ticks.map(|tick| (tick - first) as f64 * period).collect();
        Ok(times.as_chunks().0.to_vec())
    }
}

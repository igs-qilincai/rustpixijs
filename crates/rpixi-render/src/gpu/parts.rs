//! Divides calls with very many passes among several submissions.

use super::Gpu;

/// Passes are submitted in parts of about this many. Metal only has room for 4,096 command buffers that wait for it, and
/// wgpu reports the device as lost when there are more. It takes them when an encoder is finished: two for each pass, and
/// one for whatever is between two passes.
///
/// This is far less than that, because a registered filter can begin some that nobody counts. The GPU also begins with
/// the first part while the others are encoded. With 1,000, some frames of 4,000 passes took ten times as long.
pub(crate) const MOST_PASSES: u32 = 250;

/// What a call of the renderer recorded, except for the encoder that it uses now.
#[derive(Default)]
pub(crate) struct Parts {
    /// Nothing is submitted before the end of the call, because some uploads are only written there.
    full: Vec<wgpu::CommandEncoder>,
    /// How many passes had begun when the current part did.
    begun: u32,
}

impl Parts {
    /// Begins a call. What is left of one that failed is never submitted.
    pub fn start(&mut self, gpu: &Gpu) -> wgpu::CommandEncoder {
        self.full.clear();
        self.begun = gpu.begun_passes();
        gpu.device().create_command_encoder(&Default::default())
    }

    /// Goes on with another encoder if this one has many passes. To be called wherever there can be many more.
    pub fn divide(&mut self, gpu: &Gpu, encoder: &mut wgpu::CommandEncoder) {
        let begun = gpu.begun_passes();
        if begun.wrapping_sub(self.begun) >= MOST_PASSES {
            let next = gpu.device().create_command_encoder(&Default::default());
            self.full.push(std::mem::replace(encoder, next));
            self.begun = begun;
        }
    }

    /// Submits everything, one after the other, so that there are never too many that are finished and not submitted.
    pub fn submit(&mut self, gpu: &Gpu, last: wgpu::CommandEncoder) {
        for encoder in self.full.drain(..).chain([last]) {
            gpu.submit([encoder.finish()]);
        }
    }
}

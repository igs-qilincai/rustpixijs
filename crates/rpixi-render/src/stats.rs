//! Numbers about the last frame.

use rpixi_core::interface::Counters;

use crate::registry::GpuResources;

/// What the last frame did, and what is alive after it. The renderer counts by itself, because not all backends of
/// wgpu do.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RenderStats {
    /// Elements that were drawn.
    pub elements: u32,
    pub draw_calls: u32,
    /// Writes to textures, whole or in part.
    pub texture_uploads: u32,
    /// Writes to buffers.
    pub buffer_uploads: u32,
    /// Bytes of all these writes.
    pub uploaded_bytes: u64,
    /// Render passes, without those that only copy textures.
    pub passes: u32,
    pub triangulations: u32,
    pub glyph_rasterizations: u32,
    pub live_textures: u32,
    pub live_buffers: u32,
}

impl RenderStats {
    /// Starts a frame with the work that was done before drawing.
    pub fn begin(counters: Counters) -> Self {
        Self {
            triangulations: counters.triangulations,
            glyph_rasterizations: counters.glyph_rasterizations,
            ..Self::default()
        }
    }

    /// Adds what an earlier call did.
    pub(crate) fn include_earlier(&mut self, earlier: &Self) {
        for (count, earlier) in [
            (&mut self.elements, earlier.elements),
            (&mut self.draw_calls, earlier.draw_calls),
            (&mut self.texture_uploads, earlier.texture_uploads),
            (&mut self.buffer_uploads, earlier.buffer_uploads),
            (&mut self.passes, earlier.passes),
            (&mut self.triangulations, earlier.triangulations),
            (&mut self.glyph_rasterizations, earlier.glyph_rasterizations),
        ] {
            *count = count.saturating_add(earlier);
        }
        self.uploaded_bytes = self.uploaded_bytes.saturating_add(earlier.uploaded_bytes);
    }

    /// Ends a frame.
    pub fn finish(&mut self, resources: &GpuResources) {
        self.live_textures = resources.textures.len() as u32;
        self.live_buffers = resources.buffers.len() as u32;
    }
}

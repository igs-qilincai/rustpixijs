//! The pass that custom instructions draw into.

mod state;

use std::ops::{Deref, DerefMut, Range};

use state::State;

use rpixi_core::interface::RenderError;

use super::{Attachments, PassOptions};
use crate::registry::PipeContext;

/// What to clear in the middle of a frame.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Clear {
    /// Straight red, green, blue and alpha. `None` keeps the colors.
    pub color: Option<[f32; 4]>,
    /// Sets the depth to 1, which is behind everything.
    pub depth: bool,
    /// Sets the stencil to 0.
    pub stencil: bool,
}

impl Clear {
    /// Everything, with a color in the form of [`Clear::color`].
    pub const fn all(color: [f32; 4]) -> Self {
        Self {
            color: Some(color),
            depth: true,
            stencil: true,
        }
    }
}

/// The pass that a custom instruction draws into. Unchanged bindings are reused between draws.
///
/// You can still borrow the underlying [`wgpu::RenderPass`] with [`DerefMut`]. This forgets what was
/// bound, so that subsequent setters take effect even if the raw pass was changed or ran a bundle.
pub struct DrawPass<'a> {
    /// `None` only between two passes, because wgpu wants one to end before the next begins.
    pass: Option<wgpu::RenderPass<'static>>,
    state: State,
    encoder: &'a mut wgpu::CommandEncoder,
    target: &'a mut Attachments,
    options: PassOptions,
    stencil_reference: u32,
    /// The only part that may change: left, top, width and height in pixels.
    scissor: Option<[u32; 4]>,
    /// With GL, wgpu 31.0.1 only resolves samples and only fills canvases within the last scissor. Can be removed after an
    /// upgrade to a version with <https://github.com/gfx-rs/wgpu/pull/11205> and
    /// <https://github.com/gfx-rs/wgpu/pull/11551>.
    ends_without_scissor: bool,
    /// Whether the current instruction said that it clears.
    pub(crate) may_clear: bool,
}

impl<'a> DrawPass<'a> {
    pub(crate) fn begin(
        ctx: &mut PipeContext<'_>,
        encoder: &'a mut wgpu::CommandEncoder,
        target: &'a mut Attachments,
        options: PassOptions,
        stencil_reference: u32,
        scissor: Option<[u32; 4]>,
    ) -> Self {
        let mut pass = Self {
            pass: None,
            state: State::default(),
            encoder,
            target,
            options,
            stencil_reference,
            scissor,
            ends_without_scissor: ctx.gpu.is_gl(),
            may_clear: false,
        };
        pass.start(ctx);
        pass
    }

    fn start(&mut self, ctx: &mut PipeContext<'_>) {
        let mut pass = self.target.begin(
            ctx.gpu,
            ctx.resources,
            &mut ctx.store.scratch,
            &mut ctx.store.blitter,
            self.encoder,
            &self.options,
        );
        if self.stencil_reference != 0 {
            pass.set_stencil_reference(self.stencil_reference);
        }
        if let Some(rect) = self.scissor {
            let [x, y, width, height] = self.target.scissor(rect);
            pass.set_scissor_rect(x, y, width, height);
        }
        self.state.stencil = Some(self.stencil_reference);
        self.pass = Some(pass.forget_lifetime());
        let split = !self.target.depth_only()
            && self.options.color_count < self.target.additional.len() + 1;
        ctx.stats.passes += 1 + u32::from(split);
    }

    fn end(&mut self) {
        if let Some(mut pass) = self.pass.take()
            && self.ends_without_scissor
            && self.scissor.is_some()
        {
            pass.set_scissor_rect(0, 0, self.target.width, self.target.height);
        }
    }

    /// Goes on with other masks.
    pub(crate) fn set_masks(&mut self, stencil_reference: u32, scissor: Option<[u32; 4]>) {
        if self.scissor != scissor {
            self.scissor = scissor;
            let (width, height) = (self.target.width, self.target.height);
            let [x, y, width, height] = scissor
                .map(|rect| self.target.scissor(rect))
                .unwrap_or([0, 0, width, height]);
            self.raw().set_scissor_rect(x, y, width, height);
        }
        // Pipes may have set it as well, so the last value does not say what it is now.
        self.stencil_reference = stencil_reference;
        self.set_stencil_reference(stencil_reference);
    }

    /// Clears what was drawn into the target so far, also outside of its frame and of masks. Depth and stencil only
    /// matter if the target has them, see [`CustomPipe::uses_depth`](crate::registry::CustomPipe::uses_depth).
    ///
    /// The instruction has to say in [`CustomPipe::clears`](crate::registry::CustomPipe::clears) that it does this.
    /// Pipelines, bind groups and buffers have to be set again afterwards.
    pub fn clear(&mut self, ctx: &mut PipeContext<'_>, clear: &Clear) -> Result<(), RenderError> {
        if !self.may_clear {
            let reason =
                "an instruction cleared its target, but `CustomPipe::clears` did not say so";
            return Err(RenderError::Gpu(reason.to_owned()));
        }
        if *clear == Clear::default() {
            return Ok(());
        }
        self.end();
        self.state = State::default();
        // A single job can contain many clears. Only change encoders after the previous pass has ended.
        ctx.parts.divide(ctx.gpu, self.encoder);
        self.options = PassOptions {
            clear: clear.color,
            clear_depth: clear.depth,
            clear_stencil: clear.stencil,
            ..self.options
        };
        self.start(ctx);
        Ok(())
    }
}

impl Drop for DrawPass<'_> {
    fn drop(&mut self) {
        self.end();
    }
}

impl Deref for DrawPass<'_> {
    type Target = wgpu::RenderPass<'static>;

    fn deref(&self) -> &Self::Target {
        match &self.pass {
            Some(pass) => pass,
            None => unreachable!("it begins again before anyone sees it"),
        }
    }
}

impl DerefMut for DrawPass<'_> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.state = State::default();
        self.raw()
    }
}

impl DrawPass<'_> {
    /// For commands that maintain the record themselves, or leave it unchanged.
    fn raw(&mut self) -> &mut wgpu::RenderPass<'static> {
        match &mut self.pass {
            Some(pass) => pass,
            None => unreachable!("it begins again before anyone sees it"),
        }
    }

    /// Selects a pipeline for subsequent draws.
    pub fn set_pipeline(&mut self, pipeline: &wgpu::RenderPipeline) {
        if self.state.pipeline(pipeline) {
            self.raw().set_pipeline(pipeline);
        }
    }

    /// Sets the stencil reference until the next change of masks or pass.
    pub fn set_stencil_reference(&mut self, reference: u32) {
        if self.state.stencil != Some(reference) {
            self.state.stencil = Some(reference);
            self.raw().set_stencil_reference(reference);
        }
    }

    /// Binds or unbinds a group. Dynamic offsets are in binding order.
    pub fn set_bind_group<'a, BG>(&mut self, index: u32, group: BG, offsets: &[wgpu::DynamicOffset])
    where
        Option<&'a wgpu::BindGroup>: From<BG>,
    {
        let group = group.into();
        if self.state.group(index, group, offsets) {
            self.raw()
                .set_bind_group::<Option<_>>(index, group, offsets);
        }
    }

    /// Binds a range of indices with the given format.
    pub fn set_index_buffer(&mut self, slice: wgpu::BufferSlice<'_>, format: wgpu::IndexFormat) {
        if self
            .state
            .index(slice.buffer(), slice.offset(), slice.size(), format)
        {
            self.raw().set_index_buffer(slice, format);
        }
    }

    /// Binds or unbinds a range of vertices.
    pub fn set_vertex_buffer<'b, B>(&mut self, slot: u32, slice: B)
    where
        Option<wgpu::BufferSlice<'b>>: From<B>,
    {
        let slice: Option<wgpu::BufferSlice<'b>> = slice.into();
        let binding = slice.map(|s| (s.buffer(), s.offset(), s.size()));
        if self.state.vertex(slot, binding) {
            self.raw().set_vertex_buffer::<Option<_>>(slot, slice);
        }
    }

    /// Draws a range of vertices.
    pub fn draw(&mut self, vertices: Range<u32>, instances: Range<u32>) {
        self.raw().draw(vertices, instances);
    }

    /// Draws a range of indices.
    pub fn draw_indexed(&mut self, indices: Range<u32>, base_vertex: i32, instances: Range<u32>) {
        self.raw().draw_indexed(indices, base_vertex, instances);
    }
}

// Batch recording also targets a RenderBundleEncoder, and shaders may also draw into a raw pass.
impl wgpu::util::RenderEncoder<'_> for DrawPass<'_> {
    fn set_pipeline(&mut self, pipeline: &wgpu::RenderPipeline) {
        Self::set_pipeline(self, pipeline);
    }

    fn set_bind_group(&mut self, index: u32, group: Option<&wgpu::BindGroup>, offsets: &[u32]) {
        Self::set_bind_group(self, index, group, offsets);
    }

    fn set_index_buffer(&mut self, slice: wgpu::BufferSlice<'_>, format: wgpu::IndexFormat) {
        Self::set_index_buffer(self, slice, format);
    }

    fn set_vertex_buffer(&mut self, slot: u32, slice: Option<wgpu::BufferSlice<'_>>) {
        Self::set_vertex_buffer(self, slot, slice);
    }

    fn draw(&mut self, vertices: Range<u32>, instances: Range<u32>) {
        Self::draw(self, vertices, instances);
    }

    fn draw_indexed(&mut self, indices: Range<u32>, base_vertex: i32, instances: Range<u32>) {
        Self::draw_indexed(self, indices, base_vertex, instances);
    }

    fn draw_indirect(&mut self, buffer: &wgpu::Buffer, offset: u64) {
        self.raw().draw_indirect(buffer, offset);
    }

    fn draw_indexed_indirect(&mut self, buffer: &wgpu::Buffer, offset: u64) {
        self.raw().draw_indexed_indirect(buffer, offset);
    }

    fn set_immediates(&mut self, offset: u32, data: &[u8]) {
        self.raw().set_immediates(offset, data);
    }
}

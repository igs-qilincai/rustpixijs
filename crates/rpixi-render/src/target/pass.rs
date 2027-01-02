//! The pass that custom instructions draw into.

use std::ops::{Deref, DerefMut};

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

/// The pass that a custom instruction draws into. Dereferences to that of wgpu.
pub struct DrawPass<'a> {
    /// `None` only between two passes, because wgpu wants one to end before the next begins.
    pass: Option<wgpu::RenderPass<'static>>,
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
            self.set_scissor_rect(x, y, width, height);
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
        match &mut self.pass {
            Some(pass) => pass,
            None => unreachable!("it begins again before anyone sees it"),
        }
    }
}

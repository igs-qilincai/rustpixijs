//! Which filter inputs can move past draws on the surrounding layer.

use rpixi_core::graphics::GraphicsDrawing;
use rpixi_core::interface::{FilterProgram, RenderFrame, SectionKind};

use super::{FilterJob, FilterSource, Job, Pass, Plan, QuadImage, Step};

impl Pass {
    /// Batches sample textures prepared before recording. The active attachments
    /// (including other bindings of the same texture) cannot be among them.
    /// Only the stock graphics pipe has the same guarantee for custom steps.
    fn independent(&self, frame: &RenderFrame<'_>) -> bool {
        !self.clears
            && self.steps.iter().all(|step| match step {
                Step::Custom(item) => frame
                    .groups
                    .get(item.group)
                    .and_then(|group| group.instructions.customs().get(item.index as usize))
                    .is_some_and(|c| c.pipe == GraphicsDrawing::PIPE),
                Step::Quad {
                    image: QuadImage::Target(_),
                    ..
                } => false,
                Step::Batches { .. } | Step::Quad { .. } | Step::Nothing | Step::State(_) => true,
            })
    }
}

impl FilterJob {
    /// No application callback can start a pass, change a binding or draw into
    /// another target. The built-in shader interface has read-only inputs.
    fn standard(&self, frame: &RenderFrame<'_>) -> bool {
        match self.source {
            FilterSource::Blend(_) => true,
            FilterSource::Mask(_) => false,
            FilterSource::Section(group, index) => {
                let section = frame
                    .groups
                    .get(group)
                    .and_then(|group| group.instructions.section(index));
                let Some(SectionKind::Filter { filters }) = section.map(|s| &s.kind) else {
                    return false;
                };
                filters.iter().all(|filter| match &filter.program {
                    FilterProgram::Shader(_) => true,
                    FilterProgram::Pipe { pipe, .. } => *pipe == crate::filter::BLUR,
                    _ => false,
                })
            }
        }
    }

    /// Only the pass producing this filter's private texture may move.
    fn owns(&self, input: &Pass) -> bool {
        input.target == self.input
            && input.target != self.output
            && input.last
            && input.resolve
            && input.clear.is_none()
    }
}

impl Plan {
    /// Earlier results can wait for this input only when the draws share the
    /// same attachments and masks. Neither filter may read the previous color.
    pub(crate) fn can_delay(
        &self,
        frame: &RenderFrame<'_>,
        previous: &FilterJob,
        input: &Pass,
        next: &FilterJob,
    ) -> bool {
        !previous.resolve
            && !previous.area.backdrop
            && !next.area.backdrop
            && previous.output == next.output
            && previous.target.color_formats[1].is_none()
            && previous.target.depth_stencil == next.target.depth_stencil
            && previous.target.stencil_reference == next.target.stencil_reference
            && previous.scissor == next.scissor
            && self.targets[previous.output].explicit_depth().is_none()
            && next.owns(input)
            && input.independent(frame)
            && previous.standard(frame)
            && next.standard(frame)
    }

    /// Closing a filter finishes its input first, then the preceding content of
    /// its parent. Draw that content together with the previous filter instead.
    /// Copies of the backdrop still take place immediately before each blend.
    ///
    /// Do this before preparing custom instructions, since the graphics pipe
    /// consumes its prepared draws in order. Never cross a cache update, another
    /// output, an intermediate resolve, or an application pipe.
    pub(crate) fn continue_passes(&mut self, frame: &RenderFrame<'_>) {
        for i in 3..self.jobs.len() {
            let [
                Job::Filter(previous),
                Job::Pass(input),
                Job::Pass(parent),
                Job::Filter(next),
            ] = &self.jobs[i - 3..=i]
            else {
                continue;
            };
            if previous.output == parent.target
                && next.output == parent.target
                && !previous.resolve
                && !parent.last
                && parent.clear.is_none()
                && previous.target.depth_stencil == parent.info.depth_stencil
                && parent.info.color_formats[1].is_none()
                && self.targets[parent.target].explicit_depth().is_none()
                && next.owns(input)
                && input.independent(frame)
                && parent.independent(frame)
                && previous.standard(frame)
                && next.standard(frame)
            {
                self.jobs.swap(i - 2, i - 1);
            }
        }
    }
}

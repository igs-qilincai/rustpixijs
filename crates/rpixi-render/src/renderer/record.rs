//! Turns a plan into commands and submits them.

use std::collections::HashSet;

use rpixi_core::interface::{RenderError, RenderFrame, RenderGroupId};
use rpixi_core::math::{Matrix, Point};

use super::{WgpuRenderer, sample_count};
use crate::batch::TargetFormat;
use crate::extract::Released;
use crate::filter;
use crate::gpu::Gpu;
use crate::registry::{CustomItem, DrawPass, GpuResources, PipeContext, TargetInfo};
use crate::render_group::{CustomStep, Job, PlanContext, Step};
use crate::target::{Attachments, DEPTH_STENCIL, PassOptions};

/// Records something after everything was drawn.
type Finish<'f> = dyn FnMut(
        &Gpu,
        &mut GpuResources,
        (&mut wgpu::CommandEncoder, &Released),
    ) -> Result<(), RenderError>
    + 'f;

/// The parts of a renderer that pipes and filters may use.
macro_rules! pipe_context {
    ($renderer:ident, $frame:ident) => {
        PipeContext {
            gpu: &$renderer.gpu,
            resources: &mut $renderer.resources,
            textures: &*$frame.textures,
            stats: &mut $renderer.stats,
            store: &mut $renderer.store,
            shaders: &mut $renderer.shaders,
        }
    };
}

/// The custom instruction of a step together with where it is drawn.
fn item<'a>(frame: &'a RenderFrame<'_>, step: &CustomStep) -> Option<CustomItem<'a>> {
    let set = &frame.groups.get(step.group)?.instructions;
    let custom = set.customs().get(step.index as usize)?;
    Some(CustomItem {
        custom,
        node: set.nodes().get(custom.slot.index())?,
        transform: step.transform,
        tint: step.tint,
        alpha: step.alpha,
    })
}

impl WgpuRenderer {
    /// Draws a frame and submits the commands. `finish` can add some at the end.
    ///
    /// Every call submits what it wrote. Uploads take effect right before the commands that are submitted next, so they
    /// never change what an earlier call of the same frame draws.
    pub(super) fn draw(
        &mut self,
        frame: &RenderFrame<'_>,
        target: Attachments,
        clear: Option<wgpu::Color>,
        transform: Option<Matrix>,
        mut finish: impl FnMut(
            &Gpu,
            &mut GpuResources,
            (&mut wgpu::CommandEncoder, &Released),
        ) -> Result<(), RenderError>,
    ) -> Result<(), RenderError> {
        let result = self.record(frame, target, clear, transform, &mut finish);
        if result.is_err() {
            // Their content may never have been drawn.
            self.caches.forget(&mut self.resources);
            // The buffers count as up to date. After a complete call nothing is left here.
            let patches = self
                .patches
                .finish(&self.gpu, &mut self.resources, &mut self.stats);
            self.gpu.queue().submit(patches.ok().flatten());
        }
        result
    }

    fn record(
        &mut self,
        frame: &RenderFrame<'_>,
        target: Attachments,
        clear: Option<wgpu::Color>,
        transform: Option<Matrix>,
        finish: &mut Finish<'_>,
    ) -> Result<(), RenderError> {
        self.batcher.select(&mut self.resources, frame.groups);
        self.caches.select(&mut self.resources, frame.groups);
        let mut plan = std::mem::take(&mut self.plan);
        let mut ctx = PlanContext {
            gpu: &self.gpu,
            resources: &mut self.resources,
            store: &mut self.store,
            extensions: &self.extensions,
            stats: &mut self.stats,
            batcher: &mut self.batcher,
            patches: &mut self.patches,
            caches: &mut self.caches,
            antialias: self.settings.antialias,
            round_pixels: self.settings.round_pixels,
            depth: self.settings.depth,
        };
        let planned = plan.build(&mut ctx, frame, transform, target, clear);
        self.plan = plan;
        planned?;

        let prepared = self.prepare_customs(frame);
        let layout = self.batcher.pipelines.globals_layout(&self.gpu);
        let (gpu, resources, stats) = (&self.gpu, &mut self.resources, &mut self.stats);
        let patches = &mut self.patches;
        self.plan
            .globals
            .upload(gpu, resources, stats, patches, layout)?;
        self.plan.quads.upload(gpu, resources, stats, patches)?;

        let mut encoder = gpu.device().create_command_encoder(&Default::default());
        let mut result = prepared;
        let jobs = std::mem::take(&mut self.plan.jobs);
        for job in &jobs {
            let done = match job {
                Job::Pass(pass) => self.record_pass(frame, &mut encoder, pass),
                Job::Filter(job) => {
                    let mut ctx = pipe_context!(self, frame);
                    let targets = &self.plan.targets;
                    filter::run(
                        &mut ctx,
                        &mut self.extensions,
                        &mut encoder,
                        frame,
                        job,
                        targets,
                    )
                }
            };
            result = result.and(done);
        }
        self.plan.jobs = jobs;
        self.shaders
            .flush(&self.gpu, &self.resources, &mut self.stats);
        let finished = finish(
            &self.gpu,
            &mut self.resources,
            (&mut encoder, &self.released),
        );

        let patches = self
            .patches
            .finish(&self.gpu, &mut self.resources, &mut self.stats)?;
        // On their own, because they count as done even if the GPU rejects what a pipe added to the others.
        let commands = patches.into_iter().chain(self.store.take_commands());
        let mut commands = commands.peekable();
        if commands.peek().is_some() {
            self.gpu.queue().submit(commands);
        }
        self.gpu.queue().submit([encoder.finish()]);
        result.and(finished)
    }

    /// Lets the pipes upload what the custom instructions need. One that fails is left out, and the first error is
    /// returned.
    fn prepare_customs(&mut self, frame: &RenderFrame<'_>) -> Result<(), RenderError> {
        let mut result = Ok(());
        let mut begun = HashSet::new();
        let mut jobs = std::mem::take(&mut self.plan.jobs);
        for job in &mut jobs {
            let Job::Pass(pass) = job else {
                continue;
            };
            let mut info = pass.info;
            for step in &mut pass.steps {
                match step {
                    Step::WriteMask(mask) => info.write_mask = *mask,
                    Step::Custom(custom) => {
                        let done = self.prepare_custom(frame, custom, &info, &mut begun);
                        if done != Ok(true) {
                            *step = Step::Nothing;
                            result = result.and(done.map(|_| ()));
                        }
                    }
                    _ => {}
                }
            }
        }
        self.plan.jobs = jobs;
        result.and(self.flush_pipes(frame, &begun))
    }

    fn flush_pipes(
        &mut self,
        frame: &RenderFrame<'_>,
        begun: &HashSet<rpixi_core::interface::PipeId>,
    ) -> Result<(), RenderError> {
        let mut result = Ok(());
        for id in begun {
            if let Some(pipe) = self.extensions.pipe(*id) {
                result = result.and(pipe.flush(&mut pipe_context!(self, frame)));
            }
        }
        result
    }

    /// Whether the pipe can draw the instruction now.
    fn prepare_custom(
        &mut self,
        frame: &RenderFrame<'_>,
        step: &CustomStep,
        info: &TargetInfo,
        begun: &mut HashSet<rpixi_core::interface::PipeId>,
    ) -> Result<bool, RenderError> {
        let Some(item) = item(frame, step) else {
            return Ok(false);
        };
        let id = item.custom.pipe;
        let Some(pipe) = self.extensions.pipe(id) else {
            if self.unknown_pipes.insert(id) {
                log::warn!(
                    "instructions for the pipe {:?} are left out: it is not registered",
                    id.0
                );
            }
            return Ok(false);
        };
        let mut ctx = pipe_context!(self, frame);
        if begun.insert(id) {
            pipe.begin(&mut ctx)?;
        }
        pipe.prepare(&mut ctx, &item, info)?;
        Ok(true)
    }

    /// Lets the pipes prepare everything in some groups, as if it was drawn into the screen.
    pub(super) fn prepare_unseen(
        &mut self,
        frame: &RenderFrame<'_>,
        groups: &HashSet<RenderGroupId>,
    ) -> Result<(), RenderError> {
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let (width, height) = (self.size.0.max(1), self.size.1.max(1));
        let info = TargetInfo {
            origin: [0; 2],
            width,
            height,
            resolution: frame.resolution,
            projection: TargetInfo::projection_at(
                Point::default(),
                width,
                height,
                frame.resolution,
            ),
            format,
            depth_stencil: self.settings.depth.then_some(DEPTH_STENCIL),
            sample_count: sample_count(&self.gpu, format, self.settings.antialias),
            stencil_reference: 0,
            write_mask: wgpu::ColorWrites::ALL,
        };
        let mut result = Ok(());
        let mut begun = HashSet::new();
        for id in groups {
            let Some(group) = frame.groups.get(*id) else {
                continue;
            };
            for index in 0..group.instructions.customs().len() as u32 {
                let step = CustomStep {
                    group: *id,
                    index,
                    transform: Matrix::IDENTITY,
                    tint: [255; 3],
                    alpha: 1.0,
                    clears: false,
                };
                let done = self.prepare_custom(frame, &step, &info, &mut begun);
                result = result.and(done.map(|_| ()));
            }
        }
        result = result.and(self.flush_pipes(frame, &begun));
        self.shaders
            .flush(&self.gpu, &self.resources, &mut self.stats);
        result
    }

    fn record_pass(
        &mut self,
        frame: &RenderFrame<'_>,
        encoder: &mut wgpu::CommandEncoder,
        job: &crate::render_group::Pass,
    ) -> Result<(), RenderError> {
        let Some(target) = self.plan.targets.get_mut(job.target) else {
            return Ok(());
        };
        let options = PassOptions {
            clear: job.clear,
            clear_depth: job.clear.is_some(),
            clear_stencil: job.clear.is_some(),
            depth_stencil: job.info.depth_stencil.is_some(),
            resolve: job.resolve,
            last: job.last && !job.clears,
        };
        let mut ctx = pipe_context!(self, frame);
        let stencil_reference = job.info.stencil_reference;
        let mut pass = DrawPass::begin(&mut ctx, encoder, target, options, stencil_reference);
        let mut info = job.info;
        let mut format = TargetFormat::new(&info);
        // The dynamic offset that is bound, if no pipe could have changed it.
        let mut bound = None;
        let globals = self.plan.globals.bind_group();
        let mut result = Ok(());
        for step in &job.steps {
            match step {
                Step::Nothing => {}
                Step::WriteMask(mask) => {
                    info.write_mask = *mask;
                    format = TargetFormat::new(&info);
                }
                Step::Batches {
                    group,
                    batches,
                    globals: usual,
                    isolated,
                } => {
                    let mut bind = |pass: &mut wgpu::RenderPass<'_>, is_isolated: bool| {
                        let offset = if is_isolated { *isolated } else { *usual };
                        if bound != Some(offset) {
                            pass.set_bind_group(0, globals, &[offset]);
                            bound = Some(offset);
                        }
                    };
                    self.batcher.draw(
                        &self.gpu,
                        &mut pass,
                        &mut self.stats,
                        *group,
                        batches.clone(),
                        &format,
                        &mut bind,
                    );
                }
                Step::Quad {
                    index,
                    image,
                    blend,
                    globals: offset,
                } => {
                    pass.set_bind_group(0, globals, &[*offset]);
                    bound = Some(*offset);
                    self.batcher.draw_quad(
                        &self.gpu,
                        &mut pass,
                        &mut self.stats,
                        &self.plan.quads,
                        *index,
                        image,
                        *blend,
                        &format,
                    );
                }
                Step::Custom(custom) => {
                    let Some(item) = item(frame, custom) else {
                        continue;
                    };
                    if let Some(pipe) = self.extensions.pipe(item.custom.pipe) {
                        let mut ctx = pipe_context!(self, frame);
                        pass.may_clear = custom.clears;
                        result = result.and(pipe.draw(&mut ctx, &mut pass, &item, &info));
                    }
                    bound = None;
                }
            }
        }
        result
    }
}

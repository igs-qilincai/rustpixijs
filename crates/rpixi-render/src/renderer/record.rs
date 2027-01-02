//! Turns a plan into commands and submits them.

use std::collections::HashSet;

use rpixi_core::interface::{
    RenderError, RenderFrame, RenderGroupId, SamplerStyle, ScaleMode, WrapMode,
};
use rpixi_core::math::{Matrix, Point};

use super::{WgpuRenderer, sample_count};
use crate::batch::{GroupGlobals, TargetFormat};
use crate::extract::Released;
use crate::filter;
use crate::gpu::Gpu;
use crate::mask::StencilUse;
use crate::mask::alpha::{AlphaMask, MaskImage};
use crate::registry::{CustomItem, DrawPass, GpuResources, PipeContext, TargetInfo};
use crate::render_group::{
    CustomStep, FilterJob, FilterSource, Job, Pass, PlanContext, PlanTarget, QuadImage, Step,
};
use crate::shader::PreparedShader;
use crate::stats::RenderStats;
use crate::target::{Attachments, DEPTH_STENCIL, PassOptions};

/// For parts of the picture that are shown pixel by pixel.
const NEAREST: SamplerStyle = SamplerStyle::new(WrapMode::ClampToEdge, ScaleMode::Nearest);

/// Records something after everything was drawn.
type Finish<'f> = dyn FnMut(
        &Gpu,
        &mut GpuResources,
        (&mut wgpu::CommandEncoder, &Released),
    ) -> Result<(), RenderError>
    + 'f;

/// What a filter leaves for the next pass.
struct FilterDraws<'a> {
    draws: &'a [PreparedShader],
    /// The stencil reference and the scissor for them. Those of the pass itself can be different.
    masks: (u32, Option<[u32; 4]>),
}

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
            filters: &mut $renderer.filters,
            parts: &mut $renderer.parts,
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
        clear: Option<[f32; 4]>,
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
            // Building the plan may already have queued texture mipmaps. The next call
            // may release their inputs, even when this call never drew anything.
            let commands = patches
                .ok()
                .flatten()
                .into_iter()
                .chain(self.store.take_commands());
            self.gpu.submit(commands);
        }
        result
    }

    fn record(
        &mut self,
        frame: &RenderFrame<'_>,
        target: Attachments,
        clear: Option<[f32; 4]>,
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
            pads_filters: self.pads_filters,
        };
        let explicit = target.explicit.is_some();
        let integer = crate::texture::integer_format(target.color().texture().format());
        let restricted = !target.additional.is_empty()
            && !self
                .gpu
                .adapter()
                .get_downlevel_capabilities()
                .flags
                .contains(wgpu::DownlevelFlags::INDEPENDENT_BLEND);
        let planned = plan.build(&mut ctx, frame, transform, target, clear);
        self.plan = plan;
        planned?;
        if explicit {
            self.check_depth_target()?;
        }
        if integer {
            self.check_integer_target(frame)?;
        }
        if restricted {
            self.split_color_passes(frame);
        }
        self.make_target_readable(clear.is_some());

        if self.extensions.stock_draws {
            self.plan.continue_passes(frame);
        }
        let prepared = self.prepare_customs(frame);
        let layout = self.batcher.pipelines.globals_layout(&self.gpu);
        let (gpu, resources, stats) = (&self.gpu, &mut self.resources, &mut self.stats);
        let patches = &mut self.patches;
        self.plan
            .globals
            .upload(gpu, resources, stats, patches, layout)?;
        self.plan.quads.upload(gpu, resources, stats, patches)?;

        let mut encoder = self.parts.start(gpu);
        let mut result = prepared;
        let jobs = std::mem::take(&mut self.plan.jobs);
        let mut waiting = jobs.iter();
        while let Some(job) = waiting.next() {
            self.parts.divide(&self.gpu, &mut encoder);
            let done = match job {
                Job::Pass(pass) => self.record_pass(frame, &mut encoder, pass, pass.clear, None),
                Job::Filter(job) => self.record_filters(frame, &mut encoder, job, &mut waiting),
            };
            result = result.and(done);
        }
        self.plan.jobs = jobs;
        let target = self.plan.targets.first_mut();
        if let Some(target) = target.and_then(PlanTarget::attachments) {
            let store = &mut self.store;
            let copied = target.show(
                &self.gpu,
                &mut store.scratch,
                &mut store.blitter,
                &mut encoder,
            );
            self.stats.passes += u32::from(copied);
        }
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
            self.gpu.submit(commands);
        }
        self.parts.submit(&self.gpu, encoder);
        result.and(finished)
    }

    fn check_depth_target(&self) -> Result<(), RenderError> {
        let modifies = |stencil: StencilUse| {
            stencil.operation != wgpu::StencilOperation::Keep && stencil.write_mask != 0
        };
        for job in &self.plan.jobs {
            match job {
                Job::Pass(pass)
                    if pass.info.stencil_read_only
                        && (modifies(pass.info.stencil)
                            || pass.steps.iter().any(
                                |s| matches!(s, Step::State(state) if modifies(state.stencil)),
                            )) =>
                {
                    return Err(RenderError::Attachment(
                        "a stencil mask cannot modify a read-only stencil".into(),
                    ));
                }
                Job::Filter(job) if job.target.color_formats[0].is_none() => {
                    return Err(RenderError::Attachment(
                        "a filter requires a color attachment".into(),
                    ));
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn check_integer_target(&self, frame: &RenderFrame<'_>) -> Result<(), RenderError> {
        // Built-in pipelines only write a floating-point color at location zero.
        for job in &self.plan.jobs {
            let incompatible = match job {
                Job::Pass(pass) => {
                    crate::texture::integer_format(pass.info.format)
                        && pass.steps.iter().any(|step| match step {
                            Step::Batches { .. } | Step::Quad { .. } => true,
                            Step::Custom(custom) => item(frame, custom).is_some_and(|item| {
                                item.custom.pipe == rpixi_core::graphics::GraphicsDrawing::PIPE
                            }),
                            _ => false,
                        })
                }
                Job::Filter(job) => crate::texture::integer_format(job.target.format),
            };
            if incompatible {
                return Err(RenderError::Gpu(
                    "an integer attachment needs an integer fragment shader".into(),
                ));
            }
        }
        Ok(())
    }

    /// WebGL2 can select draw buffers between draws. The wgpu interface instead
    /// selects them at the start of each pass. Keep the original order and masks,
    /// and never replay geometry when the set of outputs changes.
    fn split_color_passes(&mut self, frame: &RenderFrame<'_>) {
        use rpixi_core::objects::mesh::{Material, MeshDraw};
        let jobs = std::mem::take(&mut self.plan.jobs);
        for job in jobs {
            let Job::Pass(mut pass) = job else {
                self.plan.jobs.push(job);
                continue;
            };
            let count = pass.info.color_formats.iter().flatten().count();
            if count <= 1 {
                self.plan.jobs.push(Job::Pass(pass));
                continue;
            }
            let mut info = pass.info;
            let mut scissor = pass.scissor;
            let mut active = None;
            for step in std::mem::take(&mut pass.steps) {
                let needed = match &step {
                    Step::Batches { .. } | Step::Quad { .. } => Some(1),
                    Step::Custom(c) => item(frame, c).map(|item| {
                        if item.custom.pipe == rpixi_core::graphics::GraphicsDrawing::PIPE {
                            return 1;
                        }
                        let Some(mesh) = item.custom.payload.get::<MeshDraw>() else {
                            return count;
                        };
                        match &mesh.material {
                            Material::Texture { .. } => 1,
                            Material::Shader { shader, .. } => {
                                self.shaders.color_count(&self.gpu, shader, count)
                            }
                        }
                    }),
                    Step::State(state) => {
                        state.apply(&mut info);
                        scissor = state.scissor;
                        None
                    }
                    Step::Nothing => None,
                };
                if let Some(needed) = needed {
                    if active.is_some_and(|prior| prior != needed) {
                        let next = Pass {
                            info,
                            scissor,
                            clear: None,
                            steps: Vec::new(),
                            ..pass
                        };
                        pass.resolve = false;
                        pass.last = false;
                        self.plan.jobs.push(Job::Pass(pass));
                        pass = next;
                    }
                    active = Some(needed);
                    pass.info.color_formats[needed..].fill(None);
                }
                pass.steps.push(step);
            }
            self.plan.jobs.push(Job::Pass(pass));
        }
    }

    /// Canvases with WebGL2 cannot be read, so they are replaced by a texture if a filter needs its backdrop.
    fn make_target_readable(&mut self, clear: bool) {
        let reads = self.plan.reads_target();
        let target = self.plan.targets.first_mut();
        let Some(target) = target.and_then(PlanTarget::attachments) else {
            return;
        };
        if target.is_readable() {
            return;
        }
        self.reads_window |= reads && target.is_window();
        // The next call may need what this one draws.
        let wanted = self.reads_window && target.is_window() && target.is_kept();
        if wanted || reads {
            if target.is_window() && (clear || !target.has_content()) {
                target.make_readable(&self.gpu, &mut self.resources, &mut self.store.scratch);
            } else if reads && !std::mem::replace(&mut self.reported_target, true) {
                log::warn!(
                    "blend modes and filters do not see what is in the target, which cannot be read"
                );
            }
        }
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
                    Step::State(state) => state.apply(&mut info),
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
            color_formats: [Some(format), None, None, None],
            depth_stencil: self.settings.depth.then_some(DEPTH_STENCIL),
            depth_read_only: false,
            stencil_read_only: false,
            sample_count: sample_count(&self.gpu, format, self.settings.antialias),
            stencil_reference: 0,
            stencil: StencilUse::TEST,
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

    /// Runs the intermediate passes of adjacent filters in order. The last
    /// draw of each waits until we can composite them in one pass, in order.
    fn record_filters<'j>(
        &mut self,
        frame: &RenderFrame<'_>,
        encoder: &mut wgpu::CommandEncoder,
        mut job: &'j FilterJob,
        waiting: &mut std::slice::Iter<'j, Job>,
    ) -> Result<(), RenderError> {
        let mut recording = std::mem::take(&mut self.plan.recording);
        let mut clear = None;
        let mut result = Ok(());
        loop {
            let following = match waiting.as_slice() {
                [Job::Pass(input), Job::Filter(next), ..]
                    if self.extensions.stock_draws
                        && self.plan.can_delay(frame, job, input, next) =>
                {
                    Some((input, next))
                }
                _ => None,
            };
            recording.delay = following.is_some();
            let (is_empty, applied) = filter::run(
                &mut pipe_context!(self, frame),
                &mut self.extensions,
                encoder,
                frame,
                job,
                &mut self.plan.targets,
                &recording,
            );
            if is_empty {
                clear = Some([0.0; 4]);
            }
            result = result.and(applied);
            let Some((input, next)) = following else {
                break;
            };
            if !recording.held.get() || result.is_err() {
                break;
            }
            // The pool now holds the texture actually sampled, which can be
            // the result of a blur rather than the original input.
            self.release_input(job);
            self.parts.divide(&self.gpu, encoder);
            result = self.record_pass(frame, encoder, input, input.clear, None);
            waiting.next();
            waiting.next();
            job = next;
        }
        let next = waiting.as_slice().first().filter(|next| {
            matches!(next, Job::Pass(pass) if pass.target == job.output
                && pass.info.depth_stencil == job.target.depth_stencil)
        });
        let draws = recording.draws.get_mut();
        let masks = (job.target.stencil_reference, job.scissor);
        let done = if let Some(Job::Pass(pass)) = next {
            waiting.next();
            let filter = FilterDraws { draws, masks };
            self.record_pass(frame, encoder, pass, pass.clear.or(clear), Some(filter))
        } else if !draws.is_empty() || clear.is_some() || job.resolve {
            let pass = Pass {
                target: job.output,
                info: job.target,
                scissor: job.scissor,
                clear: None,
                resolve: job.resolve,
                last: false,
                clears: false,
                steps: Vec::new(),
            };
            let filter = FilterDraws { draws, masks };
            self.record_pass(frame, encoder, &pass, clear, Some(filter))
        } else {
            Ok(())
        };
        draws.clear();
        self.plan.recording = recording;
        self.store.scratch.release_held();
        self.release_input(job);
        result.and(done)
    }

    fn release_input(&mut self, job: &FilterJob) {
        let mask = match job.source {
            FilterSource::Mask(AlphaMask {
                image: MaskImage::Target(mask),
                ..
            }) => Some(mask),
            _ => None,
        };
        for input in [Some(job.input), mask].into_iter().flatten() {
            if let Some(input) = self.plan.targets.get_mut(input) {
                input.release(&mut self.store.scratch);
            }
        }
    }

    /// Records a pass that can begin with the draw calls of a filter.
    fn record_pass(
        &mut self,
        frame: &RenderFrame<'_>,
        encoder: &mut wgpu::CommandEncoder,
        job: &Pass,
        clear: Option<[f32; 4]>,
        filter: Option<FilterDraws<'_>>,
    ) -> Result<(), RenderError> {
        // What the quads show did not have a texture when they were planned.
        let mut images = Vec::new();
        for step in &job.steps {
            if let Step::Quad {
                image: QuadImage::Target(index),
                ..
            } = step
                && let Some(view) = self.plan.targets.get(*index).and_then(PlanTarget::color)
            {
                let (_, sampler) = self.store.sampler(&self.gpu, &NEAREST);
                let pipelines = &mut self.batcher.pipelines;
                images.push((*index, pipelines.bind_image(&self.gpu, view, &sampler)));
            }
        }
        let scratch = &mut self.store.scratch;
        let target = self.plan.targets.get_mut(job.target);
        let target =
            target.and_then(|target| target.attach(&self.gpu, &mut self.resources, scratch));
        let Some(target) = target else {
            return Ok(());
        };
        let options = PassOptions {
            clear,
            clear_depth: clear.is_some(),
            clear_stencil: clear.is_some(),
            depth_stencil: job.info.depth_stencil.is_some(),
            color_count: job.info.color_formats.iter().flatten().count(),
            resolve: job.resolve,
            last: job.last && !job.clears,
        };
        let white = self.store.white(&self.gpu, &mut self.resources).0;
        let mut ctx = pipe_context!(self, frame);
        let first = (job.info.stencil_reference, job.scissor);
        let filter = filter.filter(|filter| !filter.draws.is_empty());
        let (reference, scissor) = filter.as_ref().map_or(first, |filter| filter.masks);
        let mut pass = DrawPass::begin(&mut ctx, encoder, target, options, reference, scissor);
        if let Some(filter) = filter {
            for prepared in filter.draws {
                // They were counted already.
                prepared.draw_in_pass(&mut pass, &mut RenderStats::default());
            }
            pass.set_masks(first.0, first.1);
        }
        let mut info = job.info;
        let mut format = TargetFormat::new(&info);
        let globals = self.plan.globals.bind_group();
        let mut result = Ok(());
        for step in &job.steps {
            match step {
                Step::Nothing => {}
                Step::State(state) => {
                    pass.set_masks(state.stencil_reference, state.scissor);
                    state.apply(&mut info);
                    format = TargetFormat::new(&info);
                }
                Step::Batches {
                    group,
                    batches,
                    globals: usual,
                    isolated,
                } => {
                    let Some(bind_group) = globals else {
                        continue;
                    };
                    self.batcher.draw(
                        &self.gpu,
                        &mut pass,
                        &mut self.stats,
                        *group,
                        batches.clone(),
                        &format,
                        &GroupGlobals {
                            bind_group,
                            usual: *usual,
                            isolated: *isolated,
                        },
                    );
                }
                Step::Quad {
                    vertices,
                    image,
                    blend,
                    globals: offset,
                } => {
                    let bound;
                    let image = match image {
                        QuadImage::White => {
                            let Some(white_binding) = self.store.white_binding() else {
                                continue;
                            };
                            let pipelines = &mut self.batcher.pipelines;
                            bound = pipelines.bind_white(&self.gpu, white, white_binding);
                            &bound
                        }
                        QuadImage::Bound(image) => image,
                        QuadImage::Target(target) => {
                            let image = images.iter().find(|(other, _)| other == target);
                            let Some((_, image)) = image else {
                                continue;
                            };
                            image
                        }
                    };
                    pass.set_bind_group(0, globals, &[*offset]);
                    self.batcher.draw_quad(
                        &self.gpu,
                        &mut pass,
                        &mut self.stats,
                        &self.plan.quads,
                        vertices.clone(),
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
                }
            }
        }
        drop(pass);
        if job.last {
            target.recycle(&mut self.store.scratch);
        }
        for (index, _) in images {
            if let Some(target) = self.plan.targets.get_mut(index) {
                target.release(&mut self.store.scratch);
            }
        }
        result
    }
}

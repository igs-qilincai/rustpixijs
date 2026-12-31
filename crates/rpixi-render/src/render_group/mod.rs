//! Finds out what to draw, and in which passes, before anything is recorded.
//!
//! The instructions of all groups are walked once. Contents that need a texture of their own, such as cached groups and
//! sections that are composited as a whole, get a pass before the one that shows them. This way the pass of the target is
//! only interrupted where something has to read what is already there.

mod cache;

use std::collections::HashSet;
use std::ops::Range;

use rpixi_core::bounds::Bounds;
use rpixi_core::interface::{
    BlendMode, Filter, Instruction, NodeSlot, RenderError, RenderFrame, RenderGroupId,
    SamplerStyle, ScaleMode, Section, SectionIndex, SectionKind, WrapMode,
};
use rpixi_core::math::{Matrix, Point};
use rpixi_core::shapes::Rectangle;

use cache::CachedImage;
pub(crate) use cache::Caches;

use crate::batch::{BatchContext, Batcher, Quad, Quads};
use crate::buffer::{MirroredBuffer, Patches};
use crate::filter;
use crate::gpu::Gpu;
use crate::registry::{Extensions, GpuResources, TargetInfo};
use crate::shader::{Blend, GlobalUniforms};
use crate::stats::RenderStats;
use crate::target::{Attachments, DEPTH_STENCIL};
use crate::texture::TextureStore;

/// All backends allow dynamic offsets that are a multiple of this.
const GLOBALS_STRIDE: usize = 256;

/// The global uniforms of everything that is drawn in one call.
pub(crate) struct Globals {
    buffer: MirroredBuffer,
    count: u32,
    bind_group: Option<wgpu::BindGroup>,
}

impl Default for Globals {
    fn default() -> Self {
        Self {
            buffer: MirroredBuffer::new("globals", wgpu::BufferUsages::UNIFORM),
            count: 0,
            bind_group: None,
        }
    }
}

impl Globals {
    /// Returns the dynamic offset.
    fn push(&mut self, uniforms: &GlobalUniforms) -> u32 {
        let offset = self.count as usize * GLOBALS_STRIDE;
        self.count += 1;
        self.buffer.set(offset, bytemuck::bytes_of(uniforms));
        offset as u32
    }

    pub fn upload(
        &mut self,
        gpu: &Gpu,
        resources: &mut GpuResources,
        stats: &mut RenderStats,
        patches: &mut Patches,
        layout: &wgpu::BindGroupLayout,
    ) -> Result<(), RenderError> {
        let is_new = self.buffer.upload(gpu, resources, stats, patches)?;
        if let Some(buffer) = self.buffer.get().filter(|_| is_new) {
            let binding = wgpu::BufferBinding {
                buffer,
                offset: 0,
                size: wgpu::BufferSize::new(size_of::<GlobalUniforms>() as u64),
            };
            let bind_group = gpu.device().create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("globals"),
                layout,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::Buffer(binding),
                }],
            });
            self.bind_group = Some(bind_group);
        }
        Ok(())
    }

    pub const fn bind_group(&self) -> Option<&wgpu::BindGroup> {
        self.bind_group.as_ref()
    }
}

/// One thing to do within a pass.
#[derive(Clone, Debug)]
pub(crate) enum Step {
    Batches {
        group: RenderGroupId,
        batches: Range<u32>,
        globals: u32,
        /// For batches in sections that are composited on their own.
        isolated: u32,
    },
    Custom(CustomStep),
    Quad {
        index: u32,
        image: wgpu::BindGroup,
        blend: Blend,
        globals: u32,
    },
    WriteMask(wgpu::ColorWrites),
    /// In the place of something that turned out to be impossible.
    Nothing,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct CustomStep {
    pub group: RenderGroupId,
    /// Position in the custom instructions of the group.
    pub index: u32,
    pub transform: Matrix,
    pub tint: [u8; 3],
    pub alpha: f32,
    /// Whether the instruction may clear the target.
    pub clears: bool,
}

#[derive(Debug)]
pub(crate) struct Pass {
    /// Position in [`Plan::targets`].
    pub target: usize,
    pub info: TargetInfo,
    pub clear: Option<wgpu::Color>,
    pub resolve: bool,
    pub last: bool,
    /// Whether one of the steps may clear the target, which begins the pass again.
    pub clears: bool,
    pub steps: Vec<Step>,
}

/// Runs the filters of a section, after the pass that drew their input.
#[derive(Debug)]
pub(crate) struct FilterJob {
    pub group: RenderGroupId,
    pub section: SectionIndex,
    /// Position of the input in [`Plan::targets`].
    pub input: usize,
    /// The used part of the input in pixels, which starts at its top left corner.
    pub size: [u32; 2],
    pub area: Rectangle,
    /// From the coordinates of the group to those of `area`.
    pub transform: Matrix,
    /// What the last filter draws into.
    pub output: usize,
    pub target: TargetInfo,
}

#[derive(Debug)]
pub(crate) enum Job {
    Pass(Pass),
    Filter(FilterJob),
}

/// What is drawn into one target, until it is complete.
struct Layer {
    target: usize,
    info: TargetInfo,
    /// The write mask with which the current pass began. That of `info` changes with every section.
    first_mask: wgpu::ColorWrites,
    clear: Option<wgpu::Color>,
    /// Whether one of the steps may clear the target.
    clears: bool,
    steps: Vec<Step>,
    /// The visible part, in the coordinates in which the projection starts.
    area: Rectangle,
    /// Tells layers apart after their target was used again.
    serial: u32,
}

/// What has to be done at the end of a section.
enum Closing {
    Nothing,
    WriteMask(wgpu::ColorWrites),
    /// Draw the texture of the layer into the one below.
    Composite {
        /// The node whose alpha is used for the texture instead of the content.
        slot: NodeSlot,
        alpha: f32,
        blend: BlendMode,
    },
    Filter,
}

/// A group whose instructions are being walked.
struct Walk {
    group: RenderGroupId,
    /// The next instruction.
    next: usize,
    /// How many of those before it draw elements.
    runs: usize,
    transform: Matrix,
    /// Where the transforms of the groups in it lead to.
    base: Matrix,
    tint: [u8; 3],
    alpha: f32,
    /// How many sections were open before.
    sections: usize,
    /// Leaves out everything up to here.
    skip: Option<Instruction>,
    /// The layer for which the uniforms below were made, and their offsets.
    globals: Option<(u32, u32, u32)>,
    /// Set for the content of a cached group. The walk then has a layer of its own.
    cached: Option<CachedImage>,
}

/// The parts of the renderer that are needed to plan.
pub(crate) struct PlanContext<'a> {
    pub gpu: &'a Gpu,
    pub resources: &'a mut GpuResources,
    pub store: &'a mut TextureStore,
    pub extensions: &'a Extensions,
    pub stats: &'a mut RenderStats,
    pub batcher: &'a mut Batcher,
    pub patches: &'a mut Patches,
    pub caches: &'a mut Caches,
    /// Whether cached groups are antialiased unless they say something else.
    pub antialias: bool,
    pub round_pixels: bool,
    /// Whether every target has depth and stencil.
    pub depth: bool,
}

#[derive(Default)]
pub(crate) struct Plan {
    pub jobs: Vec<Job>,
    /// The target of the call and then those of the layers.
    pub targets: Vec<Attachments>,
    pub globals: Globals,
    pub quads: Quads,
    quad_count: u32,
    layers: Vec<Layer>,
    walks: Vec<Walk>,
    sections: Vec<Closing>,
    layer_count: u32,
    spare_steps: Vec<Vec<Step>>,
    /// Kinds of sections that were logged because they have no effect.
    reported: HashSet<&'static str>,
}

/// The coordinates of a target of the given size in pixels.
fn whole(width: u32, height: u32, resolution: f32) -> Rectangle {
    Rectangle::new(
        0.0,
        0.0,
        width as f32 / resolution,
        height as f32 / resolution,
    )
}

impl Plan {
    /// Forgets the last call but keeps the memory.
    fn begin(&mut self) {
        self.recycle();
        self.targets.clear();
        self.layers.clear();
        self.walks.clear();
        self.sections.clear();
        self.globals.count = 0;
        self.quad_count = 0;
        self.layer_count = 0;
    }

    fn recycle(&mut self) {
        for job in self.jobs.drain(..) {
            if let Job::Pass(mut pass) = job {
                pass.steps.clear();
                self.spare_steps.push(pass.steps);
            }
        }
    }

    /// Plans to draw a frame into `target`. `clear` is premultiplied.
    pub fn build(
        &mut self,
        ctx: &mut PlanContext<'_>,
        frame: &RenderFrame<'_>,
        transform: Option<Matrix>,
        target: Attachments,
        clear: Option<wgpu::Color>,
    ) -> Result<(), RenderError> {
        self.begin();
        let [_, _, width, height] = target.viewport();
        let resolution = frame.resolution;
        let area = whole(width, height, resolution);
        self.open_layer(ctx, target, Point::default(), resolution, area, clear);
        let root = frame
            .groups
            .get(frame.root)
            .ok_or_else(|| missing(frame.root))?;
        let transform = transform.unwrap_or(root.transform);
        self.enter(ctx, frame, frame.root, transform, transform)?;
        while !self.walks.is_empty() {
            self.advance(ctx, frame)?;
        }
        self.close_layer(true, true);
        Ok(())
    }

    fn open_layer(
        &mut self,
        ctx: &PlanContext<'_>,
        target: Attachments,
        origin: Point,
        resolution: f32,
        area: Rectangle,
        clear: Option<wgpu::Color>,
    ) {
        let [left, top, width, height] = target.viewport();
        let info = TargetInfo {
            origin: [left, top],
            width,
            height,
            resolution,
            projection: TargetInfo::projection_at(origin, width, height, resolution),
            format: target.color().texture().format(),
            depth_stencil: ctx.depth.then_some(DEPTH_STENCIL),
            sample_count: target.samples(),
            stencil_reference: 0,
            write_mask: wgpu::ColorWrites::ALL,
        };
        self.layer_count += 1;
        self.targets.push(target);
        self.layers.push(Layer {
            target: self.targets.len() - 1,
            info,
            first_mask: info.write_mask,
            clear,
            clears: false,
            steps: self.spare_steps.pop().unwrap_or_default(),
            area,
            serial: self.layer_count,
        });
    }

    /// Turns the steps of the top layer into a pass. The layer goes on without clearing, unless it is the last pass.
    fn end_pass(&mut self, resolve: bool, last: bool) {
        if let Some(layer) = self.layers.last_mut() {
            let steps =
                std::mem::replace(&mut layer.steps, self.spare_steps.pop().unwrap_or_default());
            self.jobs.push(Job::Pass(Pass {
                target: layer.target,
                info: TargetInfo {
                    write_mask: std::mem::replace(&mut layer.first_mask, layer.info.write_mask),
                    ..layer.info
                },
                clear: layer.clear.take(),
                resolve,
                last,
                clears: std::mem::take(&mut layer.clears),
                steps,
            }));
        }
    }

    fn close_layer(&mut self, resolve: bool, last: bool) -> Option<Layer> {
        self.end_pass(resolve, last);
        self.layers.pop()
    }

    fn push(&mut self, step: Step) {
        if let Some(layer) = self.layers.last_mut() {
            layer.steps.push(step);
        }
    }

    /// Begins to walk a group, or shows its texture. `transform` is that of the group, `base` the one from which it was
    /// computed.
    fn enter(
        &mut self,
        ctx: &mut PlanContext<'_>,
        frame: &RenderFrame<'_>,
        id: RenderGroupId,
        transform: Matrix,
        base: Matrix,
    ) -> Result<(), RenderError> {
        let group = frame.groups.get(id).ok_or_else(|| missing(id))?;
        if self.walks.iter().any(|walk| walk.group == id) {
            return Err(RenderError::Gpu(format!("{id:?} contains itself")));
        }
        let Some(options) = group.cache else {
            ctx.caches.remove(ctx.resources, id);
            return self.walk(ctx, frame, id, transform, base, None);
        };
        let resolution = options.resolution.unwrap_or(frame.resolution);
        if let Some(image) = ctx.caches.get(ctx.resources, id, &options, resolution) {
            self.show_cached(
                ctx,
                &image,
                transform,
                (group.tint, group.alpha),
                group.blend,
            );
            return Ok(());
        }
        let antialias = options.antialias.unwrap_or(ctx.antialias);
        let caches = &mut *ctx.caches;
        let image = caches.replace(
            ctx.gpu,
            ctx.resources,
            ctx.store,
            &mut ctx.batcher.pipelines,
            id,
            (options, resolution, antialias),
            &group.bounds,
        );
        let Some((image, target)) = image else {
            return Ok(());
        };
        let origin = Point::new(image.area.x, image.area.y);
        let clear = Some(wgpu::Color::TRANSPARENT);
        self.open_layer(ctx, target, origin, image.resolution, image.area, clear);
        // Nothing outside may have an effect on the texture.
        self.walk(ctx, frame, id, transform, Matrix::IDENTITY, Some(image))
    }

    fn walk(
        &mut self,
        ctx: &mut PlanContext<'_>,
        frame: &RenderFrame<'_>,
        id: RenderGroupId,
        transform: Matrix,
        base: Matrix,
        cached: Option<CachedImage>,
    ) -> Result<(), RenderError> {
        let group = frame.groups.get(id).ok_or_else(|| missing(id))?;
        let mut batches = BatchContext {
            gpu: ctx.gpu,
            resources: ctx.resources,
            library: frame.textures,
            store: ctx.store,
            extensions: ctx.extensions,
            stats: ctx.stats,
            patches: ctx.patches,
            round_pixels: ctx.round_pixels,
        };
        ctx.batcher
            .synchronize(&mut batches, id, &group.instructions)?;
        self.walks.push(Walk {
            group: id,
            next: 0,
            runs: 0,
            transform,
            base,
            tint: group.tint,
            alpha: group.alpha,
            sections: self.sections.len(),
            skip: None,
            globals: None,
            cached,
        });
        Ok(())
    }

    /// Executes the next instruction of the innermost group.
    fn advance(
        &mut self,
        ctx: &mut PlanContext<'_>,
        frame: &RenderFrame<'_>,
    ) -> Result<(), RenderError> {
        let Some(walk) = self.walks.last_mut() else {
            return Ok(());
        };
        let id = walk.group;
        let group = frame.groups.get(id).ok_or_else(|| missing(id))?;
        let set = &group.instructions;
        let Some(instruction) = set.instructions().get(walk.next) else {
            return self.leave(ctx, frame);
        };
        walk.next += 1;
        let run = walk.runs;
        if matches!(instruction, Instruction::Elements(_)) {
            walk.runs += 1;
        }
        if let Some(end) = &walk.skip {
            if end == instruction {
                walk.skip = None;
            } else {
                return Ok(());
            }
        }
        match instruction {
            Instruction::Elements(_) => {
                let batches = ctx.batcher.batches(id, run);
                if !batches.is_empty() {
                    let (globals, isolated) = self.globals();
                    self.push(Step::Batches {
                        group: id,
                        batches,
                        globals,
                        isolated,
                    });
                }
            }
            Instruction::Custom(index) => {
                let custom = set.customs().get(*index as usize);
                let node = custom.and_then(|custom| set.nodes().get(custom.slot.index()));
                let (Some(custom), Some(node)) = (custom, node) else {
                    return Ok(());
                };
                let mut transform = walk.content_transform();
                transform.append(&node.transform);
                let (tint, alpha) = walk.colors();
                let is_isolated = self.sections.iter().skip(walk.sections).any(
                    |closing| matches!(closing, Closing::Composite { slot, .. } if *slot == custom.slot),
                );
                let multiply = |a: u8, b: u8| (u16::from(a) * u16::from(b) / 255) as u8;
                let pipe = ctx.extensions.pipes.get(&custom.pipe);
                let uses_depth = pipe.is_some_and(|pipe| pipe.uses_depth(custom));
                let clears = pipe.is_some_and(|pipe| pipe.clears(custom));
                self.push(Step::Custom(CustomStep {
                    group: id,
                    index: *index,
                    transform,
                    tint: std::array::from_fn(|channel| {
                        multiply(tint[channel], node.tint[channel])
                    }),
                    alpha: if is_isolated { 1.0 } else { alpha * node.alpha },
                    clears,
                }));
                if let Some(layer) = self.layers.last_mut() {
                    layer.clears |= clears;
                    if uses_depth {
                        layer.info.depth_stencil = Some(DEPTH_STENCIL);
                    }
                }
            }
            Instruction::Group(child) => {
                let child_group = frame.groups.get(*child).ok_or_else(|| missing(*child))?;
                let base = walk.base;
                let mut transform = base;
                transform.append(&child_group.transform);
                self.enter(ctx, frame, *child, transform, base)?;
            }
            Instruction::Begin(index) => {
                let closing = match set.section(*index) {
                    Some(section) => self.begin_section(ctx, frame, *index, section)?,
                    None => Closing::Nothing,
                };
                self.sections.push(closing);
            }
            Instruction::End(index) => {
                let is_own = self.sections.len() > walk.sections;
                if let Some(closing) = self.sections.pop().filter(|_| is_own) {
                    self.end_section(ctx, id, *index, closing);
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// The offsets of the uniforms of the innermost group: the usual ones, and those without its alpha.
    fn globals(&mut self) -> (u32, u32) {
        let (Some(walk), Some(layer)) = (self.walks.last_mut(), self.layers.last()) else {
            return (0, 0);
        };
        if let Some((serial, usual, isolated)) = walk.globals
            && serial == layer.serial
        {
            return (usual, isolated);
        }
        let (transform, (tint, alpha)) = (walk.content_transform(), walk.colors());
        let info = &layer.info;
        let mut uniforms = |alpha| {
            let size = (info.width, info.height);
            let uniforms = GlobalUniforms::new(&info.projection, &transform, tint, alpha, size);
            self.globals.push(&uniforms)
        };
        let usual = uniforms(alpha);
        let isolated = if alpha == 1.0 { usual } else { uniforms(1.0) };
        walk.globals = Some((layer.serial, usual, isolated));
        (usual, isolated)
    }

    /// The group has no more instructions.
    fn leave(
        &mut self,
        ctx: &mut PlanContext<'_>,
        frame: &RenderFrame<'_>,
    ) -> Result<(), RenderError> {
        let Some(walk) = self.walks.pop() else {
            return Ok(());
        };
        let group = frame
            .groups
            .get(walk.group)
            .ok_or_else(|| missing(walk.group))?;
        while self.sections.len() > walk.sections {
            // Sections are always nested, so this only happens if an instruction set was built by hand.
            if let Some(Closing::Composite { .. } | Closing::Filter) = self.sections.pop() {
                self.close_layer(true, true);
            }
        }
        if let Some(image) = walk.cached {
            self.close_layer(true, true);
            let colors = (group.tint, group.alpha);
            self.show_cached(ctx, &image, walk.transform, colors, group.blend);
        }
        Ok(())
    }

    fn show_cached(
        &mut self,
        ctx: &PlanContext<'_>,
        image: &CachedImage,
        transform: Matrix,
        colors: ([u8; 3], f32),
        blend: BlendMode,
    ) {
        let Some(bind_group) = &image.bind_group else {
            return;
        };
        let quad = Quad {
            rect: image.area,
            uv: [1.0; 2],
            round_pixels: ctx.round_pixels,
        };
        let blend = Blend::new(blend, false);
        self.push_quad(&quad, bind_group.clone(), blend, &transform, colors);
    }

    fn push_quad(
        &mut self,
        quad: &Quad,
        image: wgpu::BindGroup,
        blend: Blend,
        transform: &Matrix,
        (tint, alpha): ([u8; 3], f32),
    ) {
        let Some(layer) = self.layers.last_mut() else {
            return;
        };
        let info = &layer.info;
        let size = (info.width, info.height);
        let uniforms = GlobalUniforms::new(&info.projection, transform, tint, alpha, size);
        let index = self.quad_count;
        self.quad_count += 1;
        self.quads.set(index, quad);
        layer.steps.push(Step::Quad {
            index,
            image,
            blend,
            globals: self.globals.push(&uniforms),
        });
    }

    fn begin_section(
        &mut self,
        ctx: &mut PlanContext<'_>,
        frame: &RenderFrame<'_>,
        index: SectionIndex,
        section: &Section,
    ) -> Result<Closing, RenderError> {
        let (Some(walk), Some(layer)) = (self.walks.last_mut(), self.layers.last_mut()) else {
            return Ok(Closing::Nothing);
        };
        let group = frame
            .groups
            .get(walk.group)
            .ok_or_else(|| missing(walk.group))?;
        let node = group.instructions.nodes().get(section.slot.index());
        match &section.kind {
            SectionKind::ColorMask { channels } => {
                let previous = layer.info.write_mask;
                let all = [
                    wgpu::ColorWrites::RED,
                    wgpu::ColorWrites::GREEN,
                    wgpu::ColorWrites::BLUE,
                    wgpu::ColorWrites::ALPHA,
                ];
                let written = all
                    .into_iter()
                    .zip(channels)
                    .filter(|(_, written)| **written);
                let mask = written.fold(wgpu::ColorWrites::empty(), |mask, (channel, _)| {
                    mask | channel
                });
                layer.info.write_mask = previous & mask;
                layer.steps.push(Step::WriteMask(layer.info.write_mask));
                Ok(Closing::WriteMask(previous))
            }
            SectionKind::Isolated { blend } => {
                let end = Instruction::End(index);
                let (_, group_alpha) = walk.colors();
                let alpha = node.map_or(1.0, |node| node.alpha) * group_alpha;
                let transform = walk.content_transform();
                if alpha <= 0.0 || !self.open_part(ctx, &section.bounds, 0.0, &transform)? {
                    if let Some(walk) = self.walks.last_mut() {
                        walk.skip = Some(end);
                    }
                    return Ok(Closing::Nothing);
                }
                Ok(Closing::Composite {
                    slot: section.slot,
                    alpha,
                    blend: *blend,
                })
            }
            SectionKind::Filter { filters } => {
                let mut usable = filter::usable(ctx.extensions, filters).peekable();
                if usable.peek().is_none() {
                    self.report("filters");
                    return Ok(Closing::Nothing);
                }
                let padding: f32 = usable.map(|filter: &Filter| filter.padding).sum();
                let transform = walk.content_transform();
                if !self.open_part(ctx, &section.bounds, padding, &transform)? {
                    if let Some(walk) = self.walks.last_mut() {
                        walk.skip = Some(Instruction::End(index));
                    }
                    return Ok(Closing::Nothing);
                }
                Ok(Closing::Filter)
            }
            SectionKind::Mask { .. } => {
                walk.skip = Some(Instruction::MaskReady(index));
                self.report("masks");
                Ok(Closing::Nothing)
            }
            _ => {
                self.report("masks");
                Ok(Closing::Nothing)
            }
        }
    }

    /// Sections of the third wave have no effect yet: their content is drawn as if they were not there.
    fn report(&mut self, what: &'static str) {
        if self.reported.insert(what) {
            log::warn!("{what} are not drawn yet");
        }
    }

    /// Opens a layer for the visible part of `bounds`, which `transform` leads to the coordinates of the target. Returns
    /// `false` if nothing of it is visible.
    fn open_part(
        &mut self,
        ctx: &mut PlanContext<'_>,
        bounds: &Bounds,
        padding: f32,
        transform: &Matrix,
    ) -> Result<bool, RenderError> {
        let Some(layer) = self.layers.last() else {
            return Ok(false);
        };
        let info = layer.info;
        let mut covered = Bounds::default();
        covered.add_bounds(bounds, Some(transform));
        if !covered.is_positive() {
            return Ok(false);
        }
        covered.pad(padding, padding);
        let visible = &layer.area;
        covered.fit_bounds(
            visible.left(),
            visible.right(),
            visible.top(),
            visible.bottom(),
        );
        // Whole pixels, so that nothing is resampled later.
        let resolution = info.resolution;
        let (left, top) = (
            (covered.min_x * resolution).floor(),
            (covered.min_y * resolution).floor(),
        );
        let width = (covered.max_x * resolution).ceil() - left;
        let height = (covered.max_y * resolution).ceil() - top;
        if !(width >= 1.0 && height >= 1.0) {
            return Ok(false);
        }
        let area = Rectangle::new(
            left / resolution,
            top / resolution,
            width / resolution,
            height / resolution,
        );
        let (gpu, format) = (ctx.gpu, info.format);
        let (width, height) = (width as u32, height as u32);
        let texture = ctx
            .store
            .scratch
            .rounded(gpu, ctx.resources, width, height, format)?;
        let size = (
            texture.view.texture().width(),
            texture.view.texture().height(),
        );
        let target = Attachments::new(texture.view, size, info.sample_count, true);
        let origin = Point::new(area.x, area.y);
        let clear = Some(wgpu::Color::TRANSPARENT);
        self.open_layer(ctx, target, origin, resolution, area, clear);
        Ok(true)
    }

    fn end_section(
        &mut self,
        ctx: &mut PlanContext<'_>,
        group: RenderGroupId,
        section: SectionIndex,
        closing: Closing,
    ) {
        match closing {
            Closing::Nothing => {}
            Closing::WriteMask(mask) => {
                if let Some(layer) = self.layers.last_mut() {
                    layer.info.write_mask = mask;
                    layer.steps.push(Step::WriteMask(mask));
                }
            }
            Closing::Composite { alpha, blend, .. } => {
                let Some(layer) = self.close_layer(true, true) else {
                    return;
                };
                let info = &layer.info;
                let quad = Quad {
                    rect: layer.area,
                    uv: [
                        layer.area.width * info.resolution / info.width as f32,
                        layer.area.height * info.resolution / info.height as f32,
                    ],
                    round_pixels: false,
                };
                let style = SamplerStyle::new(WrapMode::ClampToEdge, ScaleMode::Nearest);
                let (_, sampler) = ctx.store.sampler(ctx.gpu, &style);
                let view = self.targets[layer.target].color();
                let image = ctx.batcher.pipelines.bind_image(ctx.gpu, view, &sampler);
                let blend = Blend::new(blend, false);
                self.push_quad(&quad, image, blend, &Matrix::IDENTITY, ([255; 3], alpha));
            }
            Closing::Filter => {
                let Some(layer) = self.close_layer(true, true) else {
                    return;
                };
                let transform = self
                    .walks
                    .last()
                    .map_or(Matrix::IDENTITY, Walk::content_transform);
                self.end_pass(true, false);
                let Some(below) = self.layers.last() else {
                    return;
                };
                let pixels = |length: f32| (length * layer.info.resolution).round() as u32;
                self.jobs.push(Job::Filter(FilterJob {
                    group,
                    section,
                    input: layer.target,
                    size: [pixels(layer.area.width), pixels(layer.area.height)],
                    area: layer.area,
                    transform,
                    output: below.target,
                    target: below.info,
                }));
            }
        }
    }

    /// Returns the target of the call.
    pub fn take_target(&mut self) -> Option<Attachments> {
        self.targets.drain(..).next()
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }
}

impl Walk {
    /// From the coordinates of the group to those of the target.
    const fn content_transform(&self) -> Matrix {
        match self.cached {
            Some(_) => Matrix::IDENTITY,
            None => self.transform,
        }
    }

    /// The tint and alpha for the content. Those of a cached group apply to its texture.
    const fn colors(&self) -> ([u8; 3], f32) {
        match self.cached {
            Some(_) => ([255; 3], 1.0),
            None => (self.tint, self.alpha),
        }
    }
}

fn missing(id: RenderGroupId) -> RenderError {
    RenderError::Gpu(format!("there is no render group {id:?}"))
}

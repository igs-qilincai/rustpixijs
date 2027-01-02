//! Finds out what to draw, and in which passes, before anything is recorded.
//!
//! The instructions of all groups are walked once. Contents that need a texture of their own, such as cached groups and
//! sections that are composited as a whole, get a pass before the one that shows them. This way the pass of the target is
//! only interrupted where something has to read what is already there.

mod cache;
mod masks;
mod schedule;
mod targets;

use std::collections::HashSet;
use std::ops::Range;

use rpixi_core::bounds::Bounds;
use rpixi_core::interface::{
    BlendMode, Filter, Instruction, InstructionSet, NodeSlot, RenderError, RenderFrame,
    RenderGroup, RenderGroupId, Section, SectionIndex, SectionKind,
};
use rpixi_core::math::{Matrix, Point};
use rpixi_core::shapes::Rectangle;

pub(crate) use cache::{CacheDefaults, Caches};
pub(crate) use masks::PassState;
use masks::{Masks, StencilSection};
use targets::Part;
pub(crate) use targets::PlanTarget;

use crate::batch::{Around, BatchContext, Batcher, Quad, Quads};
use crate::buffer::{MirroredBuffer, Patches};
use crate::filter::{self, Area, Recording, Surroundings};
use crate::gpu::Gpu;
use crate::mask::StencilUse;
use crate::mask::alpha::{AlphaMask, MaskOptions};
use crate::registry::{Extensions, GpuResources, TargetInfo};
use crate::shader::{Blend, GlobalUniforms};
use crate::stats::RenderStats;
use crate::target::{Attachments, DEPTH_STENCIL, sample_count};
use crate::texture::{ScratchPool, TextureStore};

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
        /// In [`Plan::quads`].
        vertices: Range<u32>,
        image: QuadImage,
        blend: Blend,
        globals: u32,
    },
    /// Everything after it has other masks around it.
    State(PassState),
    /// In the place of something that turned out to be impossible.
    Nothing,
}

#[derive(Clone, Debug)]
pub(crate) enum QuadImage {
    White,
    Bound(wgpu::BindGroup),
    /// A position in [`Plan::targets`]. Nobody else needs its content.
    Target(usize),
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
    /// With the state in which the pass begins.
    pub info: TargetInfo,
    /// The one in which it begins.
    pub scissor: Option<[u32; 4]>,
    pub clear: Option<[f32; 4]>,
    pub resolve: bool,
    pub last: bool,
    /// Whether one of the steps may clear the target, which begins the pass again.
    pub clears: bool,
    pub steps: Vec<Step>,
}

/// Which filters to run.
#[derive(Clone, Copy, Debug)]
pub(crate) enum FilterSource {
    Section(RenderGroupId, SectionIndex),
    Blend(BlendMode),
    Mask(AlphaMask),
}

/// Runs filters after the pass that drew their input.
#[derive(Debug)]
pub(crate) struct FilterJob {
    pub source: FilterSource,
    /// Position of the input in [`Plan::targets`]. Nobody else needs its content.
    pub input: usize,
    /// The used part of the input in pixels, which starts at its top left corner.
    pub size: [u32; 2],
    pub area: Area,
    /// From the coordinates of the group to those of `area`.
    pub transform: Matrix,
    /// What the last filter draws into.
    pub output: usize,
    pub target: TargetInfo,
    /// The part of the output that the masks around leave over: left, top, width and height in pixels.
    pub scissor: Option<[u32; 4]>,
    /// The top left corner of the output, in the coordinates of `area`.
    pub origin: Point,
    /// See [`FilterUniforms::global_frame`](crate::filter::FilterUniforms::global_frame).
    pub global_frame: [f32; 4],
    /// The visible part of the target of the call.
    pub frame_size: Point,
    /// Whether somebody reads the output before something else is drawn into it.
    pub resolve: bool,
}

#[derive(Debug)]
pub(crate) enum Job {
    Pass(Pass),
    Filter(FilterJob),
}

/// What is around a layer, for its filters.
#[derive(Clone, Copy)]
struct Space {
    /// The visible part of the frame, or what a cached group covers.
    viewport: Rectangle,
    /// The top left corner and the resolution of the closest filter around it.
    filter: Option<(Point, f32)>,
}

/// What is drawn into one target, until it is complete.
struct Layer {
    target: usize,
    /// Without what the masks change, see [`Layer::target_info`].
    info: TargetInfo,
    masks: Masks,
    /// The state with which the current pass begins, if it has steps.
    first: PassState,
    /// The state after the last step.
    recorded: PassState,
    clear: Option<[f32; 4]>,
    /// Whether one of the steps may clear the target.
    clears: bool,
    steps: Vec<Step>,
    /// The visible part, in the coordinates in which the projection starts.
    area: Rectangle,
    /// Where the projection starts.
    origin: Point,
    space: Space,
    /// Position of the last job in [`Plan::jobs`] that drew into it.
    last_job: Option<usize>,
    /// Tells layers apart after their target was used again.
    serial: u32,
}

/// What has to be done at the end of a section.
enum Closing {
    Nothing,
    /// Go back to these channels.
    Colors(wgpu::ColorWrites),
    /// Go back to this part.
    Scissor(Option<[u32; 4]>),
    Stencil(StencilSection),
    /// An alpha mask is drawn into a layer. The content comes later, with this tint and alpha of the group.
    AlphaShapes(Area, MaskOptions, ([u8; 3], f32)),
    /// The content of an alpha mask is drawn into a layer.
    AlphaMask(Area, AlphaMask),
    /// Draw the texture of the layer into the one below.
    Composite {
        /// The node whose alpha is used for the texture instead of the content.
        slot: NodeSlot,
        alpha: f32,
        blend: BlendMode,
    },
    Filter(Area),
}

/// A group whose instructions are being walked.
struct Walk {
    group: RenderGroupId,
    /// The next instruction.
    next: usize,
    /// The next run of the batcher.
    run: usize,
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
    /// Whether it draws the content of a cached group, which has a layer of its own.
    cached: bool,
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
    /// Whether filters get the padding that they ask for.
    pub pads_filters: bool,
}

impl PlanContext<'_> {
    /// Gives a cached group the right texture.
    fn prepare_cache(&mut self, id: RenderGroupId, group: &RenderGroup, resolution: f32) {
        let defaults = CacheDefaults {
            resolution,
            antialias: self.antialias,
        };
        let (resources, store) = (&mut *self.resources, &mut *self.store);
        self.caches
            .prepare(self.gpu, resources, store, (id, group), &defaults);
    }
}

#[derive(Default)]
pub(crate) struct Plan {
    pub jobs: Vec<Job>,
    /// The target of the call and then those of the layers.
    pub targets: Vec<PlanTarget>,
    pub globals: Globals,
    pub quads: Quads,
    layers: Vec<Layer>,
    walks: Vec<Walk>,
    sections: Vec<Closing>,
    /// The shapes of the open stencil masks that will be drawn a second time.
    mask_steps: Vec<Step>,
    layer_count: u32,
    /// Width, height and resolution of the whole target of the call, which can be larger than the visible part.
    whole: [f32; 3],
    /// The visible part.
    frame_size: Point,
    spare_steps: Vec<Vec<Step>>,
    /// Kinds of sections that were logged because they have no effect.
    reported: HashSet<&'static str>,
    pub recording: Recording,
}

fn uniforms(
    info: &TargetInfo,
    transform: &Matrix,
    (tint, alpha): ([u8; 3], f32),
) -> GlobalUniforms {
    let size = (info.width, info.height);
    GlobalUniforms::new(&info.projection, transform, tint, alpha, size)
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
        self.mask_steps.clear();
        self.globals.count = 0;
        self.quads.clear();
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

    /// Plans to draw a frame into `target`. `clear` has straight alpha.
    pub fn build(
        &mut self,
        ctx: &mut PlanContext<'_>,
        frame: &RenderFrame<'_>,
        transform: Option<Matrix>,
        target: Attachments,
        clear: Option<[f32; 4]>,
    ) -> Result<(), RenderError> {
        self.begin();
        let [_, _, width, height] = target.viewport();
        let resolution = frame.resolution;
        let area = whole(width, height, resolution);
        let image = target.color().texture();
        let length = |pixels: u32| pixels as f32 / resolution;
        self.whole = [length(image.width()), length(image.height()), resolution];
        self.frame_size = Point::new(area.width, area.height);
        let space = Space {
            viewport: area,
            filter: None,
        };
        let target = PlanTarget::new(target);
        self.open_layer(ctx, target, resolution, area, space, clear);
        let root = frame
            .groups
            .get(frame.root)
            .ok_or_else(|| missing(frame.root))?;
        let transform = transform.unwrap_or(root.transform);
        if root.cache.is_some() {
            ctx.prepare_cache(frame.root, root, resolution);
        }
        self.enter(ctx, frame, frame.root, transform, transform)?;
        while !self.walks.is_empty() {
            self.advance(ctx, frame)?;
        }
        if root.cache.is_some() {
            self.show_root(ctx, frame.root, root, transform);
        }
        self.close_layer(true, true);
        Ok(())
    }

    fn open_layer(
        &mut self,
        ctx: &PlanContext<'_>,
        target: PlanTarget,
        resolution: f32,
        area: Rectangle,
        space: Space,
        clear: Option<[f32; 4]>,
    ) {
        let Some(([left, top, width, height], format, samples)) = target.describe() else {
            return;
        };
        let origin = Point::new(area.x, area.y);
        let mut projection = TargetInfo::projection_at(origin, width, height, resolution);
        if target.flip_y() {
            projection.d = -projection.d;
            projection.ty = -projection.ty;
        }
        let depth = target.explicit_depth();
        let info = TargetInfo {
            origin: [left, top],
            width,
            height,
            resolution,
            projection,
            format,
            color_formats: target.color_formats(format),
            depth_stencil: (ctx.depth || depth.is_some()).then_some(DEPTH_STENCIL),
            depth_read_only: depth.is_some_and(|d| d.depth_read_only),
            stencil_read_only: depth.is_some_and(|d| d.stencil_read_only),
            sample_count: samples,
            stencil_reference: 0,
            stencil: StencilUse::TEST,
            write_mask: wgpu::ColorWrites::ALL,
        };
        let masks = Masks::default();
        self.layer_count += 1;
        self.targets.push(target);
        self.layers.push(Layer {
            target: self.targets.len() - 1,
            info,
            masks,
            first: masks.state(),
            recorded: masks.state(),
            clear,
            clears: false,
            steps: self.spare_steps.pop().unwrap_or_default(),
            area,
            origin,
            space,
            last_job: None,
            serial: self.layer_count,
        });
    }

    /// Turns the steps of the top layer into a pass. The layer goes on without clearing, unless it is the last pass.
    /// `resolve` says that somebody reads what is in the target now.
    fn end_pass(&mut self, resolve: bool, last: bool) {
        if let Some(layer) = self.layers.last_mut() {
            let nothing_new = layer.clear.is_none() && layer.steps.is_empty();
            if nothing_new && (layer.last_job.is_some() || !last) {
                if resolve && let Some(job) = layer.last_job {
                    match &mut self.jobs[job] {
                        Job::Pass(pass) => pass.resolve = true,
                        Job::Filter(job) => job.resolve = true,
                    }
                }
                return;
            }
            if let Some(Job::Filter(job)) = self.jobs.last_mut()
                && job.output == layer.target
                && job.target.depth_stencil.is_none()
            {
                // This pass can be the first one with a stencil. Without it, the filter would need a pass of its own.
                job.target.depth_stencil = layer.info.depth_stencil;
            }
            layer.last_job = Some(self.jobs.len());
            let first = if layer.steps.is_empty() {
                layer.masks.state()
            } else {
                layer.first
            };
            let mut info = layer.info;
            first.apply(&mut info);
            let steps =
                std::mem::replace(&mut layer.steps, self.spare_steps.pop().unwrap_or_default());
            self.jobs.push(Job::Pass(Pass {
                target: layer.target,
                info,
                scissor: first.scissor,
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
        let mut layer = self.layers.pop()?;
        self.spare_steps.push(std::mem::take(&mut layer.steps));
        Some(layer)
    }

    fn push(&mut self, step: Step) {
        if let Some(layer) = self.layers.last_mut() {
            layer.draw(step);
        }
    }

    /// Begins to walk a group. The content of a cached one is only needed if its texture is outdated, which is a part of the
    /// batches around it. `transform` is that of the group, `base` the one from which it was computed.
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
        if group.cache.is_none() {
            ctx.caches.remove(ctx.resources, id);
            return self.walk(ctx, frame, id, transform, base, false);
        }
        let Some((image, target)) = ctx.caches.begin(ctx.gpu, id) else {
            return Ok(());
        };
        let (area, resolution) = (image.area, image.resolution);
        let space = Space {
            viewport: area,
            filter: None,
        };
        let target = PlanTarget::new(target);
        self.open_layer(ctx, target, resolution, area, space, Some([0.0; 4]));
        // Nothing outside may have an effect on the texture.
        self.walk(ctx, frame, id, transform, Matrix::IDENTITY, true)
    }

    fn walk(
        &mut self,
        ctx: &mut PlanContext<'_>,
        frame: &RenderFrame<'_>,
        id: RenderGroupId,
        transform: Matrix,
        base: Matrix,
        cached: bool,
    ) -> Result<(), RenderError> {
        let group = frame.groups.get(id).ok_or_else(|| missing(id))?;
        let around = if cached {
            Around::CACHED
        } else {
            // Where the whole frame is does not matter, so moving it changes no vertices.
            Around::new(group, transform != base)
        };
        let mut batches = BatchContext {
            gpu: ctx.gpu,
            resources: ctx.resources,
            library: frame.textures,
            store: ctx.store,
            extensions: ctx.extensions,
            stats: ctx.stats,
            patches: ctx.patches,
            round_pixels: ctx.round_pixels,
            groups: frame.groups,
            caches: ctx.caches,
            cache_defaults: CacheDefaults {
                resolution: frame.resolution,
                antialias: ctx.antialias,
            },
            around,
        };
        ctx.batcher
            .synchronize(&mut batches, id, &group.instructions)?;
        self.walks.push(Walk {
            group: id,
            next: 0,
            run: 0,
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
        if let Some(end) = &walk.skip {
            if end == instruction {
                walk.skip = None;
            } else {
                return Ok(());
            }
        }
        match instruction {
            Instruction::Elements(_) => self.end_run(ctx, set),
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
                if clears && self.draws_mask() {
                    // The shapes of a mask are drawn twice.
                    return Ok(());
                }
                let step = CustomStep {
                    group: id,
                    index: *index,
                    transform,
                    tint: std::array::from_fn(|channel| {
                        multiply(tint[channel], node.tint[channel])
                    }),
                    alpha: if is_isolated { 1.0 } else { alpha * node.alpha },
                    clears,
                };
                let push = |plan: &mut Self| {
                    plan.push(Step::Custom(step));
                    if let Some(layer) = plan.layers.last_mut() {
                        layer.clears |= clears;
                        if uses_depth {
                            layer.info.depth_stencil = Some(DEPTH_STENCIL);
                        }
                    }
                };
                // Something that clears is not a picture to blend with.
                if custom.blend.needs_backdrop() && !clears {
                    let local = pipe.and_then(|pipe| pipe.bounds(custom));
                    let mut covered = Bounds::default();
                    match local {
                        Some(local) => covered.add_bounds(&local, Some(&transform)),
                        None => covered.add_rect(&self.viewport(), None),
                    }
                    self.blend(ctx, custom.blend, &covered, push);
                } else {
                    push(self);
                }
            }
            Instruction::Group(child) => {
                let child_group = frame.groups.get(*child).ok_or_else(|| missing(*child))?;
                let base = walk.base;
                let mut transform = base;
                transform.append(&child_group.transform);
                let depth = self.walks.len();
                self.enter(ctx, frame, *child, transform, base)?;
                // Otherwise this waits until the texture is complete.
                if child_group.cache.is_some() && self.walks.len() == depth {
                    self.end_run(ctx, set);
                }
            }
            Instruction::Begin(index) => {
                let closing = match set.section(*index) {
                    Some(section) => self.begin_section(ctx, frame, *index, section)?,
                    None => Closing::Nothing,
                };
                self.sections.push(closing);
            }
            Instruction::MaskReady(_) => {
                let first = walk.sections;
                self.mask_ready(ctx, first);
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

    /// Draws the run of elements and cached groups that ends with the last instruction of the innermost group, if one does.
    fn end_run(&mut self, ctx: &mut PlanContext<'_>, set: &InstructionSet) {
        let Some(walk) = self.walks.last_mut() else {
            return;
        };
        let id = walk.group;
        let (run, mut batches, parts) = loop {
            let Some((last, batches, parts)) = ctx.batcher.run(id, walk.run) else {
                return;
            };
            if last >= walk.next {
                return;
            }
            walk.run += 1;
            // Those before it were left out.
            if last + 1 == walk.next {
                break (walk.run - 1, batches, parts);
            }
        };
        let transform = walk.content_transform();
        let parts = if self.draws_mask() { 0 } else { parts };
        for index in 0..parts {
            let blended = ctx.batcher.blended(id, set, run, index);
            let Some((blend, part, bounds)) = blended else {
                break;
            };
            self.push_batches(id, batches.start..part.start);
            batches.start = part.end;
            if part.is_empty() {
                continue;
            }
            let mut covered = Bounds::default();
            covered.add_bounds(&bounds, Some(&transform));
            self.blend(ctx, blend, &covered, |plan| plan.push_batches(id, part));
        }
        self.push_batches(id, batches);
    }

    fn push_batches(&mut self, group: RenderGroupId, batches: Range<u32>) {
        if !batches.is_empty() {
            let (globals, isolated) = self.globals();
            self.push(Step::Batches {
                group,
                batches,
                globals,
                isolated,
            });
        }
    }

    /// The visible part of the frame, or what the cached group around covers.
    fn viewport(&self) -> Rectangle {
        let layer = self.layers.last();
        layer.map_or_else(Rectangle::default, |layer| layer.space.viewport)
    }

    /// The area for the input of filters. `bounds` are those of the content in the coordinates of the target.
    fn measure<'f>(
        &self,
        gpu: &Gpu,
        filters: impl Iterator<Item = (&'f Filter, f32)>,
        bounds: &Bounds,
    ) -> Option<Area> {
        let layer = self.layers.last()?;
        let around = Surroundings {
            viewport: layer.space.viewport,
            resolution: layer.info.resolution,
            antialias: layer.info.sample_count > 1,
            max_size: gpu.max_texture_size(),
        };
        filter::measure(filters, bounds, &around)
    }

    /// Draws something with a blend mode that reads the backdrop. `bounds` are in the coordinates of the target.
    fn blend(
        &mut self,
        ctx: &PlanContext<'_>,
        mode: BlendMode,
        bounds: &Bounds,
        draw: impl FnOnce(&mut Self),
    ) {
        if self.draws_mask() {
            return draw(self);
        }
        let filters = filter::blend_filters(mode).unwrap_or_default();
        let filters = filters.iter().map(|filter| (filter, filter.padding));
        if let Some(area) = self.measure(ctx.gpu, filters, bounds) {
            self.open_filter(ctx, &area);
            draw(self);
            self.close_filter(FilterSource::Blend(mode), area);
        } else if self
            .layers
            .last()
            .is_some_and(|layer| layer.space.filter.is_some())
        {
            // It is not visible, but the filter around it can move it into view. As in PixiJS, it is not blended.
            draw(self);
        }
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
        let mut push = |alpha| {
            let uniforms = uniforms(&layer.info, &transform, (tint, alpha));
            self.globals.push(&uniforms)
        };
        let usual = push(alpha);
        let isolated = if alpha == 1.0 { usual } else { push(1.0) };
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
        while self.sections.len() > walk.sections {
            // Sections are always nested, so this only happens if an instruction set was built by hand.
            match self.sections.pop() {
                Some(
                    Closing::Composite { .. }
                    | Closing::Filter(_)
                    | Closing::AlphaShapes(..)
                    | Closing::AlphaMask(..),
                ) => {
                    self.close_layer(true, true);
                }
                Some(closing) => self.restore(ctx, &closing),
                None => {}
            }
        }
        if walk.cached {
            self.close_layer(true, true);
            if let Some(around) = self.walks.last() {
                let group = frame.groups.get(around.group);
                let group = group.ok_or_else(|| missing(around.group))?;
                self.end_run(ctx, &group.instructions);
            }
        }
        Ok(())
    }

    /// Shows the texture of the root, if that is cached. There are no batches around it.
    fn show_root(
        &mut self,
        ctx: &mut PlanContext<'_>,
        id: RenderGroupId,
        group: &RenderGroup,
        transform: Matrix,
    ) {
        let Some(image) = ctx.caches.image(id) else {
            return;
        };
        let quad = Quad {
            rect: image.area,
            uv: image.uv,
        };
        let (view, sampler) = (&image.binding.view, &image.binding.sampler);
        let bound = ctx.batcher.pipelines.bind_image(ctx.gpu, view, sampler);
        let mut covered = Bounds::default();
        covered.add_bounds(&group.bounds, Some(&transform));
        let (blend, colors) = ((group.blend, &covered), (group.tint, group.alpha));
        let image = QuadImage::Bound(bound);
        self.push_blended_quad(ctx, &quad, image, blend, &transform, colors);
    }

    /// Draws a quad with any blend mode. The bounds are in the coordinates of the target.
    fn push_blended_quad(
        &mut self,
        ctx: &PlanContext<'_>,
        quad: &Quad,
        image: QuadImage,
        (mode, bounds): (BlendMode, &Bounds),
        transform: &Matrix,
        colors: ([u8; 3], f32),
    ) {
        let blend = Blend::new(mode, false);
        let push = |plan: &mut Self| plan.push_quad(quad, image, blend, transform, colors);
        if mode.needs_backdrop() {
            self.blend(ctx, mode, bounds, push);
        } else {
            push(self);
        }
    }

    fn push_quad(
        &mut self,
        quad: &Quad,
        image: QuadImage,
        blend: Blend,
        transform: &Matrix,
        colors: ([u8; 3], f32),
    ) {
        let Some(layer) = self.layers.last_mut() else {
            return;
        };
        let uniforms = uniforms(&layer.info, transform, colors);
        layer.draw(Step::Quad {
            vertices: self.quads.push(quad),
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
        let draws_mask = layer.masks.stencil.draws_mask();
        match &section.kind {
            SectionKind::ColorMask { channels } => {
                let previous = layer.masks.colors;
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
                layer.masks.colors = previous & mask;
                Ok(Closing::Colors(previous))
            }
            SectionKind::Isolated { .. } | SectionKind::Filter { .. } if draws_mask => {
                Ok(Closing::Nothing)
            }
            SectionKind::Isolated { blend } => {
                let end = Instruction::End(index);
                let (_, group_alpha) = walk.colors();
                let alpha = node.map_or(1.0, |node| node.alpha) * group_alpha;
                let transform = walk.content_transform();
                if alpha <= 0.0 || !self.open_part(ctx, &section.bounds, &transform) {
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
                let mut bounds = Bounds::default();
                bounds.add_bounds(&section.bounds, Some(&walk.content_transform()));
                let usable = filter::usable(ctx.extensions, filters);
                let usable = usable.map(|(_, filter, padding)| {
                    (filter, if ctx.pads_filters { padding } else { 0.0 })
                });
                // PixiJS leaves out filters without an area, but not their content.
                let Some(area) = self.measure(ctx.gpu, usable, &bounds) else {
                    return Ok(Closing::Nothing);
                };
                self.open_filter(ctx, &area);
                Ok(Closing::Filter(area))
            }
            SectionKind::Mask { .. } => {
                Ok(self.begin_mask(ctx, frame, &group.instructions, index, section))
            }
            SectionKind::PolygonMask { .. } => {
                Ok(self.begin_polygon(ctx, &group.instructions, index, section))
            }
            _ => {
                self.report("unknown sections");
                Ok(Closing::Nothing)
            }
        }
    }

    /// Logs once that something is drawn as if some sections were not there.
    fn report(&mut self, what: &'static str) {
        if self.reported.insert(what) {
            log::warn!("{what} have no effect");
        }
    }

    /// Opens a layer for the input of filters.
    fn open_filter(&mut self, ctx: &PlanContext<'_>, area: &Area) {
        let Some(layer) = self.layers.last() else {
            return;
        };
        let (gpu, rect, resolution) = (ctx.gpu, area.rect, area.resolution);
        let max = gpu.max_texture_size();
        let covering = |length: f32| (length * resolution - 1e-3).ceil().clamp(1.0, max as f32);
        let covering = (covering(rect.width) as u32, covering(rect.height) as u32);
        let mut size = ctx.store.scratch.optimal_size(gpu, covering, resolution);
        if area.backdrop {
            // The backdrop has the resolution of the target, but needs the same texture coordinates.
            let factor = f64::from(layer.info.resolution / resolution);
            let is_possible = |pixels: u32| f64::from(pixels) * factor <= f64::from(max);
            if !is_possible(size.0) {
                size.0 = covering.0;
            }
            if !is_possible(size.1) {
                size.1 = covering.1;
            }
        }
        let nearest = |length: f32, max: u32| ((length * resolution).round() as u32).clamp(1, max);
        let format = filter::input_format(layer.info.format);
        let part = Part {
            size,
            format,
            samples: sample_count(gpu, format, area.antialias),
            content: [nearest(rect.width, size.0), nearest(rect.height, size.1)],
        };
        let space = Space {
            filter: Some((Point::new(rect.x, rect.y), resolution)),
            ..layer.space
        };
        self.open_layer(ctx, PlanTarget::part(part), resolution, rect, space, None);
    }

    /// Opens a layer for the visible part of `bounds`, which `transform` leads to the coordinates of the target. Returns
    /// `false` if nothing of it is visible.
    fn open_part(&mut self, ctx: &PlanContext<'_>, bounds: &Bounds, transform: &Matrix) -> bool {
        let Some(layer) = self.layers.last() else {
            return false;
        };
        let (info, space) = (layer.info, layer.space);
        let mut covered = Bounds::default();
        covered.add_bounds(bounds, Some(transform));
        if !covered.is_positive() {
            return false;
        }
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
        let max = ctx.gpu.max_texture_size();
        let fits = |length: f32| (1.0..=max as f32).contains(&length);
        if !(fits(width) && fits(height)) {
            return false;
        }
        let area = Rectangle::new(
            left / resolution,
            top / resolution,
            width / resolution,
            height / resolution,
        );
        let content = [width as u32, height as u32];
        let scratch: &ScratchPool = &ctx.store.scratch;
        let format = filter::input_format(info.format);
        let part = Part {
            size: scratch.optimal_size(ctx.gpu, content.into(), resolution),
            format,
            samples: sample_count(ctx.gpu, format, info.sample_count > 1),
            content,
        };
        self.open_layer(ctx, PlanTarget::part(part), resolution, area, space, None);
        true
    }

    /// Runs filters on what was drawn since [`Plan::open_filter`].
    fn close_filter(&mut self, source: FilterSource, area: Area) {
        let Some(layer) = self.close_layer(true, true) else {
            return;
        };
        let transform = self
            .walks
            .last()
            .map_or(Matrix::IDENTITY, Walk::content_transform);
        self.end_pass(area.backdrop, false);
        let ([width, height, resolution], frame_size) = (self.whole, self.frame_size);
        let Some(below) = self.layers.last_mut() else {
            return;
        };
        let (offset, resolution) = match below.space.filter {
            Some((Point { x, y }, resolution)) => {
                let Rectangle {
                    x: left, y: top, ..
                } = below.space.viewport;
                ([x - left, y - top], resolution)
            }
            None => ([0.0; 2], resolution),
        };
        let [x, y] = offset;
        below.last_job = Some(self.jobs.len());
        self.jobs.push(Job::Filter(FilterJob {
            source,
            input: layer.target,
            size: [layer.info.width, layer.info.height],
            area,
            transform,
            output: below.target,
            target: below.target_info(),
            scissor: below.masks.scissor,
            origin: below.origin,
            global_frame: [x, y, width, height].map(|length| length * resolution),
            frame_size,
            resolve: false,
        }));
    }

    fn end_section(
        &mut self,
        ctx: &PlanContext<'_>,
        group: RenderGroupId,
        section: SectionIndex,
        closing: Closing,
    ) {
        match closing {
            Closing::Composite { alpha, blend, .. } => self.show_part(ctx, alpha, blend),
            Closing::Filter(area) => {
                self.close_filter(FilterSource::Section(group, section), area);
            }
            Closing::AlphaMask(area, mask) => self.end_alpha_mask(area, mask),
            Closing::AlphaShapes(.., colors) => {
                // Without content.
                if let Some(walk) = self.walks.last_mut() {
                    walk.replace_colors(colors);
                }
                self.close_layer(true, true);
            }
            closing => self.restore(ctx, &closing),
        }
    }

    /// Ends a section that has no layer of its own, apart from a mask for which the stencil had no more room.
    fn restore(&mut self, ctx: &PlanContext<'_>, closing: &Closing) {
        if let Closing::Stencil(section) = closing {
            self.end_stencil(ctx, section);
        } else if let Some(layer) = self.layers.last_mut() {
            match closing {
                Closing::Colors(colors) => layer.masks.colors = *colors,
                Closing::Scissor(scissor) => layer.masks.scissor = *scissor,
                _ => {}
            }
        }
    }

    /// Ends a layer from [`Plan::open_part`] and draws it into the one below.
    fn show_part(&mut self, ctx: &PlanContext<'_>, alpha: f32, blend: BlendMode) {
        let Some(layer) = self.close_layer(true, true) else {
            return;
        };
        let uv = |pixels: u32, size: u32| pixels as f32 / size as f32;
        let (width, height) = self.targets[layer.target].size();
        let quad = Quad {
            rect: layer.area,
            uv: [uv(layer.info.width, width), uv(layer.info.height, height)],
        };
        let image = QuadImage::Target(layer.target);
        let mut bounds = Bounds::default();
        bounds.add_rect(&layer.area, None);
        let (place, colors) = (Matrix::IDENTITY, ([255; 3], alpha));
        self.push_blended_quad(ctx, &quad, image, (blend, &bounds), &place, colors);
    }

    /// Whether a filter needs to know what is in the target of the call.
    pub fn reads_target(&self) -> bool {
        let reads =
            |job: &Job| matches!(job, Job::Filter(job) if job.area.backdrop && job.output == 0);
        self.jobs.iter().any(reads)
    }

    /// Returns the target of the call.
    pub fn take_target(&mut self) -> Option<Attachments> {
        self.targets
            .drain(..)
            .next()
            .and_then(PlanTarget::into_attachments)
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }
}

impl Walk {
    /// From the coordinates of the group to those of the target.
    const fn content_transform(&self) -> Matrix {
        if self.cached {
            Matrix::IDENTITY
        } else {
            self.transform
        }
    }

    /// The tint and alpha for the content. Those of a cached group apply to its texture.
    const fn colors(&self) -> ([u8; 3], f32) {
        if self.cached {
            ([255; 3], 1.0)
        } else {
            (self.tint, self.alpha)
        }
    }

    /// Changes the tint and alpha for what follows, and returns those until now.
    const fn replace_colors(&mut self, (tint, alpha): ([u8; 3], f32)) -> ([u8; 3], f32) {
        self.globals = None;
        (
            std::mem::replace(&mut self.tint, tint),
            std::mem::replace(&mut self.alpha, alpha),
        )
    }
}

fn missing(id: RenderGroupId) -> RenderError {
    RenderError::Gpu(format!("there is no render group {id:?}"))
}

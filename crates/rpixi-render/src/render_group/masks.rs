//! Plans how masks are applied.
//!
//! Ported from PixiJS v8.24.0 src/rendering/mask/stencil/StencilMaskPipe.ts and src/rendering/mask/alpha/AlphaMaskPipe.ts
//! (MIT, see THIRD_PARTY_NOTICES.md).

use rpixi_core::bounds::Bounds;
use rpixi_core::interface::{
    BlendMode, Instruction, InstructionSet, MaskChannel, MaskMethod, RenderFrame, Section,
    SectionIndex, SectionKind,
};
use rpixi_core::math::{Matrix, Point};
use wgpu::StencilOperation;

use super::{Closing, FilterSource, Layer, Plan, PlanContext, QuadImage, Step, uniforms};
use crate::mask::StencilUse;
use crate::mask::alpha::{self, AlphaMask, MaskImage, MaskOptions};
use crate::mask::scissor::{Grid, corners, intersect, is_empty};
use crate::mask::stencil::{Stencil, StencilMask};
use crate::registry::TargetInfo;
use crate::shader::Blend;
use crate::target::DEPTH_STENCIL;

/// What the masks around something demand of the pass that it is drawn in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct PassState {
    pub write_mask: wgpu::ColorWrites,
    pub stencil_reference: u32,
    pub stencil: StencilUse,
    /// Left, top, width and height in the attachments.
    pub scissor: Option<[u32; 4]>,
}

impl PassState {
    /// Lets pipelines and pipes know about it. The scissor is none of their business.
    pub const fn apply(&self, info: &mut TargetInfo) {
        info.write_mask = self.write_mask;
        info.stencil_reference = self.stencil_reference;
        info.stencil = self.stencil;
    }
}

/// The masks around what is drawn next into a layer.
#[derive(Clone, Copy, Debug)]
pub(super) struct Masks {
    /// The color channels that may change.
    pub colors: wgpu::ColorWrites,
    pub stencil: Stencil,
    pub scissor: Option<[u32; 4]>,
}

impl Default for Masks {
    fn default() -> Self {
        Self {
            colors: wgpu::ColorWrites::ALL,
            stencil: Stencil::default(),
            scissor: None,
        }
    }
}

impl Masks {
    pub fn state(&self) -> PassState {
        let (stencil_reference, stencil) = self.stencil.current();
        PassState {
            write_mask: if self.stencil.draws_mask() {
                wgpu::ColorWrites::empty()
            } else {
                self.colors
            },
            stencil_reference,
            stencil,
            scissor: self.scissor,
        }
    }
}

/// A mask in the stencil.
#[derive(Clone, Copy, Debug)]
pub(super) struct StencilSection {
    mask: StencilMask,
    /// What to go back to.
    around: Stencil,
    /// Whether it is taken back by drawing its shapes again. They are in [`Plan::mask_steps`].
    is_simple: bool,
    /// Whether the content has a layer of its own, because the stencil of the one below has no more room.
    is_apart: bool,
    /// Whether the content has begun.
    is_ready: bool,
    /// What the layer was like when it began: its last job, its steps and their last state.
    last_job: Option<usize>,
    first_step: usize,
    recorded: PassState,
    /// The first step of the content.
    content_step: usize,
    /// The first of its own in [`Plan::mask_steps`].
    first_shape: usize,
}

const fn draws(step: &Step) -> bool {
    !matches!(step, Step::State(_) | Step::Nothing)
}

/// Groups cannot be nested deeper than that in a scene.
const MAX_DEPTH: u32 = 256;

/// Whether something has a mask that is not just about colors, up to `end`.
fn has_masks(
    frame: &RenderFrame<'_>,
    set: &InstructionSet,
    instructions: &[Instruction],
    end: Option<&Instruction>,
    depth: u32,
) -> bool {
    for instruction in instructions {
        if Some(instruction) == end {
            break;
        }
        match instruction {
            Instruction::Begin(index) => {
                let kind = set.section(*index).map(|section| &section.kind);
                if let Some(SectionKind::Mask { .. } | SectionKind::PolygonMask { .. }) = kind {
                    return true;
                }
            }
            Instruction::Group(id) if depth > 0 => {
                let group = frame.groups.get(*id).filter(|group| group.cache.is_none());
                if let Some(group) = group {
                    let set = &group.instructions;
                    if has_masks(frame, set, set.instructions(), None, depth - 1) {
                        return true;
                    }
                }
            }
            _ => {}
        }
    }
    false
}

impl Layer {
    /// What pipelines have to match now.
    pub(super) fn target_info(&self) -> TargetInfo {
        let mut info = self.info;
        self.masks.state().apply(&mut info);
        info
    }

    /// Adds something that is drawn within the present masks.
    pub(super) fn draw(&mut self, step: Step) {
        self.draw_with(self.masks.state(), step);
    }

    fn draw_with(&mut self, state: PassState, step: Step) {
        if self.steps.is_empty() {
            self.first = state;
        } else if state != self.recorded {
            self.steps.push(Step::State(state));
        }
        self.recorded = state;
        self.steps.push(step);
    }

    fn grid(&self, antialias: bool) -> Grid {
        let [left, top] = self.info.origin;
        Grid {
            origin: self.origin,
            resolution: self.info.resolution,
            viewport: [left, top, self.info.width, self.info.height],
            antialias,
        }
    }

    /// The pixels inside of a rectangle, if it can be drawn without the stencil.
    fn rectangle(&self, corners: [Point; 4]) -> Option<[u32; 4]> {
        self.grid(self.info.sample_count > 1).rectangle(corners)
    }

    /// Lets only these pixels change. `None` if nothing is left.
    fn cut(&mut self, pixels: [u32; 4]) -> Option<Closing> {
        let previous = self.masks.scissor;
        let pixels = previous.map_or(pixels, |previous| intersect(previous, pixels));
        if is_empty(pixels) {
            return None;
        }
        if pixels != self.grid(false).viewport {
            self.masks.scissor = Some(pixels);
        }
        Some(Closing::Scissor(previous))
    }
}

fn corners_of(bounds: &Bounds) -> [Point; 4] {
    let (left, top) = (bounds.min_x, bounds.min_y);
    let (right, bottom) = (bounds.max_x, bounds.max_y);
    [(left, top), (right, top), (right, bottom), (left, bottom)].map(|(x, y)| Point::new(x, y))
}

impl Plan {
    /// Whether the shapes of a mask are drawn into the stencil now. Then neither colors nor the alpha of a pixel matter,
    /// so everything that changes them is left out.
    pub(super) fn draws_mask(&self) -> bool {
        let layer = self.layers.last();
        layer.is_some_and(|layer| layer.masks.stencil.draws_mask())
    }

    /// Leaves out the rest of a section.
    fn hide(&mut self, section: SectionIndex) -> Closing {
        if let Some(walk) = self.walks.last_mut() {
            walk.skip = Some(Instruction::End(section));
        }
        Closing::Nothing
    }

    pub(super) fn begin_mask(
        &mut self,
        ctx: &PlanContext<'_>,
        frame: &RenderFrame<'_>,
        set: &InstructionSet,
        index: SectionIndex,
        section: &Section,
    ) -> Closing {
        let SectionKind::Mask {
            method,
            inverse,
            channel,
        } = section.kind
        else {
            return Closing::Nothing;
        };
        let (Some(walk), Some(layer)) = (self.walks.last_mut(), self.layers.last_mut()) else {
            return Closing::Nothing;
        };
        let ready = Instruction::MaskReady(index);
        let shapes = set.instructions().get(walk.next..).unwrap_or_default();
        let transform = walk.content_transform();
        if method == MaskMethod::Alpha && !layer.masks.stencil.draws_mask() {
            let options = MaskOptions {
                inverse,
                alpha: channel == MaskChannel::Alpha,
            };
            return self.begin_alpha_mask(ctx, set, shapes, (index, section), options);
        }
        if shapes.first() == Some(&ready) {
            return if inverse {
                Closing::Nothing
            } else {
                self.hide(index)
            };
        }
        if !inverse {
            let pixels = if method == MaskMethod::Scissor {
                if !section.mask_bounds.is_valid() {
                    return self.hide(index);
                }
                let mut covered = Bounds::default();
                covered.add_bounds(&section.mask_bounds, Some(&transform));
                layer.grid(false).rectangle(corners_of(&covered))
            } else {
                corners_of_mask(ctx, set, shapes, &ready, transform)
                    .and_then(|corners| layer.rectangle(corners))
            };
            if let Some(pixels) = pixels {
                let Some(closing) = layer.cut(pixels) else {
                    return self.hide(index);
                };
                walk.skip = Some(ready);
                return closing;
            }
        }
        let is_simple = !has_masks(frame, set, shapes, Some(&ready), MAX_DEPTH);
        let begin = |stencil: Stencil| {
            if is_simple && !inverse {
                stencil.count()
            } else {
                stencil.bit(inverse, StencilOperation::Replace)
            }
        };
        if let Some(closing) = self.begin_stencil(ctx, is_simple, begin) {
            return closing;
        }
        if !self.draws_mask() {
            // Nothing of it is visible.
            return self.hide(index);
        }
        if let Some(walk) = self.walks.last_mut() {
            walk.skip = Some(ready);
        }
        self.report("masks of masks that are nested too deeply");
        Closing::Nothing
    }

    /// Begins to draw a mask into the stencil. `None` if that is impossible.
    fn begin_stencil(
        &mut self,
        ctx: &PlanContext<'_>,
        is_simple: bool,
        begin: impl Fn(Stencil) -> Option<StencilMask>,
    ) -> Option<Closing> {
        let layer = self.layers.last()?;
        let mut mask = begin(layer.masks.stencil);
        let is_apart = mask.is_none();
        if is_apart {
            if layer.masks.stencil.draws_mask() {
                return None;
            }
            let mut all = Bounds::default();
            all.add_rect(&layer.area, None);
            if !self.open_part(ctx, &all, &Matrix::IDENTITY) {
                return None;
            }
            mask = begin(Stencil::default());
        }
        let layer = self.layers.last_mut()?;
        let section = StencilSection {
            mask: mask?,
            around: layer.masks.stencil,
            is_simple,
            is_apart,
            is_ready: false,
            last_job: layer.last_job,
            first_step: layer.steps.len(),
            recorded: layer.recorded,
            content_step: layer.steps.len(),
            first_shape: self.mask_steps.len(),
        };
        layer.info.depth_stencil = Some(DEPTH_STENCIL);
        layer.masks.stencil = section.mask.shapes;
        Some(Closing::Stencil(section))
    }

    /// The shapes of a mask are in the stencil, and its content follows.
    fn begin_content(&mut self, section: &mut StencilSection) {
        let Some(layer) = self.layers.last_mut().filter(|_| !section.is_ready) else {
            return;
        };
        section.is_ready = true;
        section.content_step = layer.steps.len();
        if section.is_simple {
            let steps = layer.steps.get(section.first_step..).unwrap_or_default();
            let shapes = steps.iter().filter(|step| draws(step));
            self.mask_steps.extend(shapes.cloned());
        }
        layer.masks.stencil = section.mask.content;
    }

    /// The mask of the innermost section is drawn. `first` is the first section of the group.
    pub(super) fn mask_ready(&mut self, ctx: &PlanContext<'_>, first: usize) {
        if self.sections.len() <= first {
            return;
        }
        let Some(closing) = self.sections.pop() else {
            return;
        };
        let closing = match closing {
            Closing::Stencil(mut section) => {
                self.begin_content(&mut section);
                Closing::Stencil(section)
            }
            Closing::AlphaShapes(area, options, colors) => {
                if let Some(walk) = self.walks.last_mut() {
                    walk.replace_colors(colors);
                }
                let Some(layer) = self.close_layer(true, true) else {
                    return;
                };
                let (width, height) = self.targets[layer.target].size();
                let end = [
                    layer.info.width as f32 / width as f32,
                    layer.info.height as f32 / height as f32,
                ];
                let image = MaskImage::Target(layer.target);
                let mask = AlphaMask::covering(image, &area.rect, end, options);
                self.open_filter(ctx, &area);
                Closing::AlphaMask(area, mask)
            }
            other => other,
        };
        self.sections.push(closing);
    }

    /// Takes a mask back from the stencil.
    pub(super) fn end_stencil(&mut self, ctx: &PlanContext<'_>, section: &StencilSection) {
        let first_shape = section.first_shape.min(self.mask_steps.len());
        if section.is_apart {
            self.mask_steps.truncate(first_shape);
            self.show_part(ctx, 1.0, BlendMode::Normal);
            return;
        }
        let Some(layer) = self.layers.last_mut() else {
            return;
        };
        layer.masks.stencil = section.around;
        let content = layer.steps.get(section.content_step..).unwrap_or_default();
        if section.is_ready && layer.last_job == section.last_job && !content.iter().any(draws) {
            // Nothing was drawn within the mask.
            layer.steps.truncate(section.first_step);
            layer.recorded = section.recorded;
            self.mask_steps.truncate(first_shape);
            return;
        }
        let (stencil_reference, stencil) = section.mask.undo;
        let state = PassState {
            write_mask: wgpu::ColorWrites::empty(),
            stencil_reference,
            stencil,
            ..layer.masks.state()
        };
        if section.is_simple && section.is_ready {
            for step in self.mask_steps.drain(first_shape..) {
                layer.draw_with(state, step);
            }
            return;
        }
        let mut all = Bounds::default();
        all.add_rect(&layer.area, None);
        self.mask_steps.truncate(first_shape);
        let everywhere = self.shape(&corners_of(&all), &Matrix::IDENTITY);
        if let Some((step, layer)) = everywhere.zip(self.layers.last_mut()) {
            layer.draw_with(state, step);
        }
    }

    /// Plans to draw a polygon as a fan of triangles. If it is not convex, they also cover places outside of it, but each
    /// of them an even number of times.
    fn shape(&mut self, points: &[Point], transform: &Matrix) -> Option<Step> {
        let info = &self.layers.last()?.info;
        let uniforms = uniforms(info, transform, ([255; 3], 1.0));
        Some(Step::Quad {
            vertices: self.quads.push_fan(points),
            image: QuadImage::White,
            blend: Blend::new(BlendMode::Normal, false),
            globals: self.globals.push(&uniforms),
        })
    }

    /// Shows only what is inside of a polygon, whose points are in the coordinates of the node that emitted the section.
    pub(super) fn begin_polygon(
        &mut self,
        ctx: &PlanContext<'_>,
        set: &InstructionSet,
        index: SectionIndex,
        section: &Section,
    ) -> Closing {
        let SectionKind::PolygonMask { points, .. } = &section.kind else {
            return Closing::Nothing;
        };
        let (Some(walk), Some(layer)) = (self.walks.last(), self.layers.last_mut()) else {
            return Closing::Nothing;
        };
        if points.len() < 3 {
            return self.hide(index);
        }
        let mut transform = walk.content_transform();
        if let Some(node) = set.nodes().get(section.slot.index()) {
            transform.append(&node.transform);
        }
        if let &[a, b, c, d] = points.as_slice()
            && let Some(pixels) = layer.rectangle([a, b, c, d].map(|point| transform.apply(point)))
        {
            return match layer.cut(pixels) {
                Some(closing) => closing,
                None => self.hide(index),
            };
        }
        let begin = |stencil: Stencil| stencil.bit(false, StencilOperation::Invert);
        let Some(Closing::Stencil(mut section)) = self.begin_stencil(ctx, true, begin) else {
            if !self.draws_mask() {
                return self.hide(index);
            }
            self.report("masks of masks that are nested too deeply");
            return Closing::Nothing;
        };
        if let Some(step) = self.shape(points, &transform) {
            self.push(step);
        }
        self.begin_content(&mut section);
        Closing::Stencil(section)
    }

    fn begin_alpha_mask(
        &mut self,
        ctx: &PlanContext<'_>,
        set: &InstructionSet,
        shapes: &[Instruction],
        (index, section): (SectionIndex, &Section),
        options: MaskOptions,
    ) -> Closing {
        let (Some(walk), Some(layer)) = (self.walks.last(), self.layers.last()) else {
            return Closing::Nothing;
        };
        let transform = walk.content_transform();
        let mut covered = Bounds::default();
        covered.add_bounds(&section.bounds, Some(&transform));
        let mut limits = Bounds::default();
        limits.add_rect(&layer.area, None);
        covered.fit_bounds(limits.min_x, limits.max_x, limits.min_y, limits.max_y);
        if !options.inverse {
            let mut mask = Bounds::default();
            mask.add_bounds(&section.mask_bounds, Some(&transform));
            covered.fit_bounds(mask.min_x, mask.max_x, mask.min_y, mask.max_y);
        }
        let filters = alpha::filters();
        let filters = filters.iter().map(|filter| (filter, 0.0));
        let area = self.measure(ctx.gpu, filters, &covered);
        let Some(area) = area.filter(|_| covered.is_positive()) else {
            return self.hide(index);
        };
        self.open_filter(ctx, &area);

        let ready = Instruction::MaskReady(index);
        let mask = match shapes {
            [first, ..] if *first == ready => {
                let image = MaskImage::Nothing;
                Some(AlphaMask::covering(image, &area.rect, [1.0; 2], options))
            }
            [Instruction::Elements(elements), end, ..] if *end == ready && elements.len() == 1 => {
                let element = set.element(elements.start);
                element.and_then(|element| {
                    AlphaMask::of_sprite(&element, &transform, &area.rect, options)
                })
            }
            _ => None,
        };
        let Some(walk) = self.walks.last_mut() else {
            return Closing::Nothing;
        };
        let Some(mask) = mask else {
            // As in PixiJS, the tint and alpha of the group only apply to the content.
            let colors = walk.replace_colors(([255; 3], 1.0));
            return Closing::AlphaShapes(area, options, colors);
        };
        walk.skip = Some(ready);
        Closing::AlphaMask(area, mask)
    }

    /// Draws the content of an alpha mask.
    pub(super) fn end_alpha_mask(&mut self, area: crate::filter::Area, mask: AlphaMask) {
        self.close_filter(FilterSource::Mask(mask), area);
    }
}

/// The corners of a mask that is a single quadrilateral. `transform` is that of its group.
fn corners_of_mask(
    ctx: &PlanContext<'_>,
    set: &InstructionSet,
    shapes: &[Instruction],
    ready: &Instruction,
    mut transform: Matrix,
) -> Option<[Point; 4]> {
    let [Instruction::Elements(elements), end, ..] = shapes else {
        return None;
    };
    if end != ready || elements.len() != 1 || ctx.round_pixels {
        return None;
    }
    let element = set.element(elements.start)?;
    let corners = corners(&element)?;
    transform.append(&element.node.transform);
    Some(corners.map(|[x, y]| transform.apply(Point::new(x, y))))
}

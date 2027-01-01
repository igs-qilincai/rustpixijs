// Ported from PixiJS v8.24.0 src/scene/graphics/shared/AbstractGraphicsPipe.ts and AbstractGraphicsContextSystem.ts
// (MIT, see THIRD_PARTY_NOTICES.md).

//! Draws graphics that are not batched.
//!
//! Their vertices stay on the GPU as long as the context does, and nodes that show the same one share them. When such a
//! node moves, only its uniforms change.

mod pipeline;
mod smooth;
mod upload;

use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;

use rpixi_core::graphics::GraphicsDrawing;
use rpixi_core::interface::RenderError;

use crate::batch::TargetFormat;
use crate::hash::IdMap;
use crate::registry::{
    CustomItem, CustomPipe, DrawPass, Extensions, GpuResources, PipeContext, TargetInfo,
};
use crate::shader::{Blend, GlobalUniforms};
use crate::texture::BindingKey;
use pipeline::{Format, PipelineKey, Pipelines, Program, Uniforms, texture_class};
use smooth::SmoothMaterial;
use upload::{Drawing, Scratch};

/// Cuts off the fraction, like PixiJS.
fn color_bytes(color: [f32; 4], tint: [u8; 3], alpha: f32) -> [u8; 4] {
    let [red, green, blue, own_alpha] = color;
    [
        (red * f32::from(tint[0])) as u8,
        (green * f32::from(tint[1])) as u8,
        (blue * f32::from(tint[2])) as u8,
        (own_alpha * alpha * 255.0) as u8,
    ]
}

/// One draw call.
struct Draw {
    pipeline: wgpu::RenderPipeline,
    textures: wgpu::BindGroup,
    indices: Range<u32>,
    elements: u32,
}

/// Everything about an instruction that will be drawn.
struct Prepared {
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    /// Offsets of its uniforms, and of the lengths of dashes.
    uniforms: u32,
    dashes: Option<u32>,
    draws: Range<usize>,
}

/// The pipe for [`GraphicsDrawing`]. The renderer keeps a clone, because drawings also have to be freed when none is
/// drawn.
#[derive(Clone, Default)]
pub(crate) struct GraphicsPipe(Rc<RefCell<State>>);

#[derive(Default)]
struct State {
    /// Of the renderer.
    round_pixels: bool,
    pipelines: Pipelines,
    uniforms: Uniforms,
    /// By context, and whether they are smooth.
    drawings: IdMap<(usize, bool), Drawing>,
    /// Counts the calls of the renderer.
    call: u64,
    /// How many of the drawings were needed in this call.
    used: usize,
    /// In the order in which the instructions will be drawn.
    prepared: Vec<Option<Prepared>>,
    draws: Vec<Draw>,
    /// The next one of `prepared`.
    next: usize,
    scratch: Scratch,
    keys: Vec<BindingKey>,
}

impl GraphicsPipe {
    /// Adds the pipe and the materials of graphics to a new renderer.
    pub fn register(extensions: &mut Extensions, round_pixels: bool) -> Self {
        let pipe = Self::default();
        pipe.0.borrow_mut().round_pixels = round_pixels;
        extensions.add_pipe(GraphicsDrawing::PIPE, pipe.clone());
        for is_textured in [false, true] {
            extensions.add_material(SmoothMaterial { is_textured });
        }
        pipe
    }

    /// Ends a call of the renderer after its commands were submitted. Frees the drawings whose context is gone.
    pub fn end(&self, resources: &mut GpuResources) {
        let state = &mut *self.0.borrow_mut();
        if state.used < state.drawings.len() {
            state.release_if(resources, |drawing| !drawing.context.is_alive());
        }
        state.used = 0;
        state.call += 1;
    }

    /// Frees what was not drawn for longer than `max_idle_ms`.
    pub fn release_idle(&self, resources: &mut GpuResources, max_idle_ms: Option<f64>) {
        let state = &mut *self.0.borrow_mut();
        state.pipelines.release_bind_groups();
        if let Some(max) = max_idle_ms {
            let limit = resources.time().now_ms() - max;
            state.release_if(resources, |drawing| drawing.last_used_ms < limit);
        }
    }
}

impl State {
    fn release_if(&mut self, resources: &mut GpuResources, is_over: impl Fn(&Drawing) -> bool) {
        let over = self.drawings.extract_if(|_, drawing| is_over(drawing));
        for (_, mut drawing) in over {
            drawing.release(resources);
        }
    }

    fn prepare(
        &mut self,
        ctx: &mut PipeContext<'_>,
        item: &CustomItem<'_>,
        target: &TargetInfo,
    ) -> Result<Option<Prepared>, RenderError> {
        let Some(shown) = item.custom.payload.get::<GraphicsDrawing>() else {
            let reason = "an instruction for graphics has another payload";
            return Err(RenderError::Gpu(reason.to_owned()));
        };
        let key = (shown.context().id(), shown.is_smooth());
        let drawing = self.drawings.entry(key);
        let drawing = drawing.or_insert_with(|| Drawing::new(shown.context().clone()));
        let is_first = drawing.last_call != Some(self.call);
        if is_first {
            self.used += 1;
            drawing.last_call = Some(self.call);
            drawing.last_used_ms = ctx.resources.time().now_ms();
        }
        // Everything in one call has to draw the same, because all uploads happen before it.
        if is_first && !drawing.is_current(shown) {
            drawing.upload(ctx, item, shown, &mut self.scratch)?;
        }

        let first = self.draws.len();
        let dash_line = shown.dash_line();
        let program = Program {
            format: drawing.format,
            is_rounded: drawing.format == Format::Plain
                && (self.round_pixels || item.node.round_pixels),
            is_dashed: dash_line.is_some(),
        };
        let blend = Blend::new(item.custom.blend, false);
        let target_format = TargetFormat::new(target);
        let (pipelines, draws, keys) = (&mut self.pipelines, &mut self.draws, &mut self.keys);
        let white_key = ctx.store.white(ctx.gpu, ctx.resources).0;
        for call in &drawing.calls {
            let users = &drawing.users[call.users.clone()];
            keys.clear();
            let mut missing = 0_u32;
            for (slot, element) in users.iter().enumerate() {
                let key = match shown.textures().get(*element as usize).copied().flatten() {
                    None => Some(white_key),
                    Some(id) => ctx
                        .store
                        .prepare(ctx.gpu, ctx.resources, ctx.textures, ctx.stats, id)
                        .filter(|state| state.batchable)
                        .map(|state| state.key),
                };
                missing |= u32::from(key.is_none()) << slot;
                keys.push(key.unwrap_or(white_key));
            }
            let Some(white) = ctx.store.white_binding() else {
                continue;
            };
            let binding = |slot: usize| {
                let element = *users.get(slot)? as usize;
                let id = shown.textures().get(element).copied().flatten()?;
                ctx.store.prepared(id).filter(|_| missing >> slot & 1 == 0)
            };
            let textures = pipelines.bind_textures(ctx.gpu, keys, binding, white);
            let key = PipelineKey {
                program,
                class: texture_class(keys.len()),
                blend,
                topology: call.topology,
                target: target_format,
            };
            let pipeline = pipelines.pipeline(ctx.gpu, &key);
            // Elements without their texture are left out.
            let parts = drawing.parts[call.parts.clone()]
                .chunk_by(|a, b| missing >> a.slot & 1 == missing >> b.slot & 1)
                .filter(|parts| missing >> parts[0].slot & 1 == 0);
            draws.extend(parts.map(|parts| Draw {
                pipeline: pipeline.clone(),
                textures: textures.clone(),
                indices: parts[0].indices.start..parts[parts.len() - 1].indices.end,
                elements: parts.len() as u32,
            }));
        }
        let buffers = drawing.vertices.get().zip(drawing.indices.get());
        let Some((vertices, indices)) = buffers.filter(|_| draws.len() > first) else {
            return Ok(None);
        };
        let size = (target.width, target.height);
        let (transform, projection) = (&item.transform, &target.projection);
        let uniforms = GlobalUniforms::new(projection, transform, item.tint, item.alpha, size);
        Ok(Some(Prepared {
            vertices: vertices.clone(),
            indices: indices.clone(),
            uniforms: self.uniforms.push(&uniforms),
            dashes: dash_line.map(|line| self.uniforms.push(&[line.dash(), line.gap()])),
            draws: first..draws.len(),
        }))
    }

    /// Draws the next instruction that was prepared.
    fn draw(&mut self, ctx: &mut PipeContext<'_>, pass: &mut DrawPass<'_>) {
        let prepared = self.prepared.get(self.next);
        self.next += 1;
        let uniforms = self.uniforms.bind_group();
        let (Some(Some(prepared)), Some(uniforms)) = (prepared, uniforms) else {
            return;
        };
        pass.set_bind_group(0, uniforms, &[prepared.uniforms]);
        if let Some(dashes) = prepared.dashes {
            pass.set_bind_group(2, uniforms, &[dashes]);
        }
        pass.set_vertex_buffer(0, prepared.vertices.slice(..));
        pass.set_index_buffer(prepared.indices.slice(..), wgpu::IndexFormat::Uint32);
        for draw in self.draws.get(prepared.draws.clone()).unwrap_or_default() {
            pass.set_pipeline(&draw.pipeline);
            pass.set_bind_group(1, &draw.textures, &[]);
            pass.draw_indexed(draw.indices.clone(), 0, 0..1);
            ctx.stats.draw_calls += 1;
            ctx.stats.elements += draw.elements;
        }
    }
}

impl CustomPipe for GraphicsPipe {
    fn begin(&mut self, _: &mut PipeContext<'_>) -> Result<(), RenderError> {
        let state = &mut *self.0.borrow_mut();
        state.prepared.clear();
        state.draws.clear();
        state.uniforms.rewind();
        state.next = 0;
        Ok(())
    }

    fn prepare(
        &mut self,
        ctx: &mut PipeContext<'_>,
        item: &CustomItem<'_>,
        target: &TargetInfo,
    ) -> Result<(), RenderError> {
        let state = &mut *self.0.borrow_mut();
        // The renderer skips an instruction that failed, so there is no place for it in the list.
        let prepared = state.prepare(ctx, item, target)?;
        state.prepared.push(prepared);
        Ok(())
    }

    fn flush(&mut self, ctx: &mut PipeContext<'_>) -> Result<(), RenderError> {
        let State {
            pipelines,
            uniforms,
            ..
        } = &mut *self.0.borrow_mut();
        uniforms.upload(ctx.gpu, ctx.resources, ctx.stats, pipelines)
    }

    fn draw(
        &mut self,
        ctx: &mut PipeContext<'_>,
        pass: &mut DrawPass<'_>,
        _: &CustomItem<'_>,
        _: &TargetInfo,
    ) -> Result<(), RenderError> {
        self.0.borrow_mut().draw(ctx, pass);
        Ok(())
    }

    fn reset(&mut self) {
        let state = &mut *self.0.borrow_mut();
        *state = State {
            round_pixels: state.round_pixels,
            ..State::default()
        };
    }
}

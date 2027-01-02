//! Elements become draw calls here.
//!
//! Every render group has its own vertices and indices. They stay on the GPU as long as nothing changes, and moving the
//! group as a whole changes none of them. The indices refer to all vertices of a material, so what a draw call covers can
//! be changed without touching either buffer: a new texture at most changes the texture slot of some vertices.
//!
//! The rules for what shares a batch are ported from PixiJS v8.24.0 src/rendering/batcher/shared/Batcher.ts (MIT, see
//! THIRD_PARTY_NOTICES.md).

mod bundle;
mod cached;
#[cfg(debug_assertions)]
mod command_list;
mod group;
mod material;
mod pipeline;

use std::ops::Range;

use rpixi_core::bounds::Bounds;
use rpixi_core::color::Color;
use rpixi_core::interface::{
    BlendMode, InstructionSet, RenderError, RenderGroupId, RenderGroups, TextureId, TextureLibrary,
    Topology,
};
use rpixi_core::math::{Matrix, Point};
use rpixi_core::shapes::Rectangle;

pub(crate) use bundle::GroupGlobals;
pub(crate) use cached::Around;
use group::GroupGeometry;
pub(crate) use material::vertex_format;
use material::{BUILT_IN, Materials, Vertex};
use pipeline::BatchFormat;
pub(crate) use pipeline::{Pipelines, TargetFormat, primitive_topology};

use crate::buffer::{MirroredBuffer, Patches};
use crate::gpu::Gpu;
use crate::hash::IdMap;
use crate::owner::PerOwner;
use crate::registry::{Extensions, GpuResources};
use crate::render_group::{CacheDefaults, Caches};
use crate::shader::Blend;
use crate::stats::RenderStats;
use crate::texture::{BindingKey, TextureStore};

/// WebGL2 guarantees 16 texture units per fragment shader, and wgpu supports no more there.
pub const MAX_TEXTURES: usize = 16;

/// A textured quad of the scenes that existed before nodes did. The test scenes of the first milestone still use it.
#[doc(hidden)]
#[derive(Clone, Debug)]
pub struct Sprite {
    pub texture: usize,
    pub frame: Rectangle,
    pub size: Point,
    pub transform: Matrix,
    pub tint: Color,
    pub alpha: f32,
}

/// The parts of the renderer that the batcher needs.
pub(crate) struct BatchContext<'a> {
    pub gpu: &'a Gpu,
    pub resources: &'a mut GpuResources,
    pub library: &'a TextureLibrary,
    pub store: &'a mut TextureStore,
    pub extensions: &'a Extensions,
    pub stats: &'a mut RenderStats,
    pub patches: &'a mut Patches,
    /// Whether all vertices snap to whole pixels.
    pub round_pixels: bool,
    pub groups: &'a RenderGroups,
    pub caches: &'a mut Caches,
    pub cache_defaults: CacheDefaults,
    pub around: Around,
}

/// What it takes to draw a group.
struct DrawContext<'a> {
    gpu: &'a Gpu,
    stats: &'a mut RenderStats,
    materials: &'a mut Materials,
    pipelines: &'a mut Pipelines,
    /// Counts the calls of the renderer.
    round: u32,
}

/// A part of an image that the renderer draws by itself, such as what was composited on its own.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Quad {
    pub rect: Rectangle,
    /// Right and bottom of the image in texture coordinates. It starts at 0.
    pub uv: [f32; 2],
}

/// The vertices of everything that the renderer draws by itself in a call. There are no indices, so that it shares a
/// pipeline with sprites.
#[derive(Debug)]
pub(crate) struct Quads {
    buffer: MirroredBuffer,
    count: u32,
}

impl Default for Quads {
    fn default() -> Self {
        Self {
            buffer: MirroredBuffer::new("quads", wgpu::BufferUsages::VERTEX),
            count: 0,
        }
    }
}

impl Quads {
    /// Starts over, but keeps the memory.
    pub const fn clear(&mut self) {
        self.count = 0;
    }

    fn append(&mut self, vertices: &[Vertex]) -> Range<u32> {
        let start = self.count;
        self.buffer.set(
            start as usize * size_of::<Vertex>(),
            bytemuck::cast_slice(vertices),
        );
        self.count += vertices.len() as u32;
        start..self.count
    }

    /// Returns the vertices of the quad.
    pub fn push(&mut self, quad: &Quad) -> Range<u32> {
        let Rectangle {
            x,
            y,
            width,
            height,
        } = quad.rect;
        let [u, v] = quad.uv;
        let vertex = |right: bool, bottom: bool| Vertex {
            position: [
                if right { x + width } else { x },
                if bottom { y + height } else { y },
            ],
            uv: [if right { u } else { 0.0 }, if bottom { v } else { 0.0 }],
            color: [255; 4],
            round_pixels: 0,
            slot: 0,
        };
        let corners = [(false, false), (true, false), (true, true), (false, true)];
        let vertices = [0, 1, 2, 0, 2, 3].map(|corner: usize| {
            let (right, bottom) = corners[corner];
            vertex(right, bottom)
        });
        self.append(&vertices)
    }

    /// Returns the vertices of triangles that go from the first point to all sides of a polygon.
    pub fn push_fan(&mut self, points: &[Point]) -> Range<u32> {
        let start = self.count;
        if let Some((first, others)) = points.split_first() {
            for side in others.windows(2) {
                let vertices = [*first, side[0], side[1]].map(|Point { x, y }| Vertex {
                    position: [x, y],
                    uv: [0.0; 2],
                    color: [255; 4],
                    round_pixels: 0,
                    slot: 0,
                });
                self.append(&vertices);
            }
        }
        start..self.count
    }

    pub fn upload(
        &mut self,
        gpu: &Gpu,
        resources: &mut GpuResources,
        stats: &mut RenderStats,
        patches: &mut Patches,
    ) -> Result<(), RenderError> {
        self.buffer
            .upload(gpu, resources, stats, patches)
            .map(|_| ())
    }
}

/// Turns the elements of render groups into draw calls.
#[derive(Default)]
pub(crate) struct Batcher {
    groups: PerOwner<IdMap<RenderGroupId, GroupGeometry>>,
    materials: Materials,
    pub pipelines: Pipelines,
    /// Counts the calls of [`Batcher::select`].
    round: u32,
}

impl Batcher {
    /// Turns to the groups of a scene. Forgets those that no longer exist.
    pub fn select(&mut self, resources: &mut GpuResources, groups: &RenderGroups) {
        self.round = self.round.wrapping_add(1);
        let round = self.round;
        self.groups.select(groups.id(), || groups.watch());
        for mut geometry in self.groups.orphans().flat_map(IdMap::into_values) {
            geometry.release(resources);
        }
        self.groups.retain(|id, geometry| {
            let keep = groups.contains(*id);
            geometry.release_idle(round);
            if !keep {
                geometry.release(resources);
            }
            keep
        });
    }

    /// Makes what is on the GPU equal to `set`.
    pub fn synchronize(
        &mut self,
        ctx: &mut BatchContext<'_>,
        id: RenderGroupId,
        set: &InstructionSet,
    ) -> Result<(), RenderError> {
        if self.materials.refresh(ctx.extensions) {
            self.pipelines.forget_materials();
            for geometry in self.groups.all().flat_map(IdMap::values_mut) {
                geometry.forget();
            }
        }
        let geometry = self.groups.entry(id).or_default();
        geometry.last_used_ms = ctx.resources.time().now_ms();
        geometry.synchronize(ctx, &mut self.materials, set)?;
        geometry.bind(ctx, &mut self.pipelines)
    }

    /// The scene still owns its instruction sets. A group can rebuild its
    /// streams and bind groups when the renderer sees it again.
    pub fn release_idle(&mut self, resources: &mut GpuResources, max_idle_ms: f64) {
        let now = resources.time().now_ms();
        for mut geometry in self.groups.abandoned().flat_map(IdMap::into_values) {
            geometry.release(resources);
        }
        for groups in self.groups.all() {
            groups.retain(|_, geometry| {
                if crate::registry::expired(now, geometry.last_used_ms, max_idle_ms) {
                    geometry.release(resources);
                    false
                } else {
                    true
                }
            });
        }
    }

    /// Instructions that draw elements or cached groups form a run if nothing else comes between them. This is the position
    /// of the last instruction of the `run`-th one, its batches, and how many parts of it [`Batcher::blended`] has.
    pub fn run(&self, id: RenderGroupId, run: usize) -> Option<(usize, Range<u32>, usize)> {
        self.groups.get(&id)?.run(run)
    }

    /// The `index`-th part of the `run`-th run that has to be blended with the backdrop: how, its batches, and its bounds
    /// in the coordinates of the group.
    pub fn blended(
        &mut self,
        id: RenderGroupId,
        set: &InstructionSet,
        run: usize,
        index: usize,
    ) -> Option<(BlendMode, Range<u32>, Bounds)> {
        self.groups.get_mut(&id)?.blended(set, run, index)
    }

    /// Draws some batches of a group. Everything that was bound to the pass can be something else afterwards.
    #[expect(
        clippy::too_many_arguments,
        reason = "parts of the renderer that are borrowed separately"
    )]
    pub fn draw(
        &mut self,
        gpu: &Gpu,
        pass: &mut crate::target::DrawPass<'_>,
        stats: &mut RenderStats,
        id: RenderGroupId,
        batches: Range<u32>,
        target: &TargetFormat,
        globals: &GroupGlobals<'_>,
    ) {
        if let Some(geometry) = self.groups.get_mut(&id) {
            let mut ctx = DrawContext {
                gpu,
                stats,
                materials: &mut self.materials,
                pipelines: &mut self.pipelines,
                round: self.round,
            };
            geometry.draw(&mut ctx, pass, batches, target, globals);
        }
    }

    /// Draws some vertices of `quads` with a bind group from [`Pipelines::bind_image`].
    #[expect(
        clippy::too_many_arguments,
        reason = "parts of the renderer that are borrowed separately"
    )]
    pub fn draw_quad(
        &mut self,
        gpu: &Gpu,
        pass: &mut crate::target::DrawPass<'_>,
        stats: &mut RenderStats,
        quads: &Quads,
        vertices: Range<u32>,
        image: &wgpu::BindGroup,
        blend: Blend,
        target: &TargetFormat,
    ) {
        let format = BatchFormat {
            material: BUILT_IN,
            class: 0,
            blend,
            topology: Topology::TriangleList,
        };
        let pipeline = self
            .pipelines
            .pipeline(gpu, &mut self.materials, &format, target);
        if let (Some(pipeline), Some(buffer)) = (pipeline, quads.buffer.get()) {
            pass.set_pipeline(pipeline);
            pass.set_vertex_buffer(0, buffer.slice(..));
            pass.set_bind_group(1, image, &[]);
            pass.draw(vertices, 0..1);
            stats.draw_calls += 1;
        }
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }
}

/// The key and binding of `id`, or of the white pixel.
pub(crate) fn key_of(
    ctx: &mut BatchContext<'_>,
    id: Option<TextureId>,
) -> Option<(BindingKey, bool)> {
    let Some(id) = id else {
        return Some((ctx.store.white(ctx.gpu, ctx.resources).0, false));
    };
    let state = ctx
        .store
        .prepare(ctx.gpu, ctx.resources, ctx.library, ctx.stats, id)?;
    state.batchable.then_some((state.key, state.straight))
}

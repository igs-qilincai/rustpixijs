//! The vertices, indices and batches of one render group.

use std::ops::Range;

use rpixi_core::bounds::Bounds;
use rpixi_core::interface::{
    BatchPlacement, BlendMode, ElementKey, ElementRef, GeometryRef, Instruction, InstructionSet,
    NodeSlot, PendingChanges, RenderError, RenderGroupId, Revision, SectionKind, TextureId,
    Topology,
};

use super::bundle::{self, Bundle, Bundles, GroupGlobals};
use super::cached::CachedQuad;
use super::material::{BUILT_IN, Materials, pack_default};
use super::pipeline::{BatchFormat, Pipelines, TargetFormat, texture_class};
use super::{BatchContext, DrawContext, MAX_TEXTURES, key_of};
use crate::buffer::MirroredBuffer;
use crate::hash::IdMap;
use crate::shader::Blend;
use crate::texture::BindingKey;
use wgpu::util::RenderEncoder;

/// All vertices with the same material, in the order of the elements.
struct Stream {
    material: u16,
    vertices: MirroredBuffer,
}

/// Where an element is, and what decides about its batch.
#[derive(Clone, Copy, Debug)]
pub(super) struct Placed {
    pub first_vertex: u32,
    vertex_count: u32,
    first_index: u32,
    index_count: u32,
    /// Position in [`GroupGeometry::textures`].
    texture: u32,
    /// The batch it was put into, or [`NO_BATCH`].
    batch: u32,
    /// Position in [`GroupGeometry::streams`], or [`NO_STREAM`] for elements that are left out.
    stream: u16,
    pub slot: u8,
    blend: BlendMode,
    topology: Topology,
    /// Whether the section around it is composited with the alpha of the node.
    isolated: bool,
    /// The [`GroupGeometry::round`] of its last vertices.
    round: u32,
}

const NO_BATCH: u32 = u32::MAX;
const NO_STREAM: u16 = u16::MAX;

impl Placed {
    /// For what is left out.
    pub const NOWHERE: Self = Self {
        first_vertex: 0,
        vertex_count: 0,
        first_index: 0,
        index_count: 0,
        texture: 0,
        batch: NO_BATCH,
        stream: NO_STREAM,
        slot: 0,
        blend: BlendMode::Normal,
        topology: Topology::TriangleList,
        isolated: false,
        round: 0,
    };
}

/// A texture of the group, or the white pixel.
struct GroupTexture {
    id: Option<TextureId>,
    /// Set if it is the texture of a cached group instead.
    cached: Option<RenderGroupId>,
    /// How many elements show it.
    uses: u32,
    /// `None` if elements with it cannot be drawn.
    state: Option<(BindingKey, bool)>,
    /// The last batch it was put into, and its slot there.
    batch: u32,
    slot: u8,
}

struct Batch {
    stream: u16,
    blend: Blend,
    topology: Topology,
    isolated: bool,
    elements: u32,
    indices: Range<u32>,
    /// Positions in [`GroupGeometry::textures`].
    textures: Vec<u32>,
    bind_group: Option<wgpu::BindGroup>,
}

/// Elements and cached groups that follow each other.
#[derive(Default)]
struct Run {
    elements: Range<u32>,
    /// Positions in [`GroupGeometry::cached`].
    cached: Range<u32>,
    /// Position of the last instruction that belongs to it.
    last: usize,
    batches: Range<u32>,
    /// Positions in [`GroupGeometry::blended`].
    blended: Range<u32>,
}

/// Who draws something that is blended with the backdrop.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Owner {
    Node(NodeSlot),
    /// Position in [`GroupGeometry::cached`].
    Cached(u32),
}

/// What a node draws with a blend mode that reads the backdrop.
///
/// PixiJS pushes and pops the blend mode of every view on its own, so each one is blended with what the one before left.
struct Blended {
    owner: Owner,
    blend: BlendMode,
    elements: Range<u32>,
    batches: Range<u32>,
    /// In the coordinates of the node, as soon as somebody asked for them.
    bounds: Option<Bounds>,
}

pub(super) struct GroupGeometry {
    pub last_used_ms: f64,
    /// `None` if everything has to be read again.
    seen: Option<Revision>,
    streams: Vec<Stream>,
    indices: MirroredBuffer,
    placed: Vec<Placed>,
    textures: Vec<GroupTexture>,
    positions: IdMap<Option<TextureId>, u32>,
    /// The position that was looked up last.
    last_texture: u32,
    /// The cached groups in it, in the order in which they are drawn.
    cached: Vec<CachedQuad>,
    /// All groups in it, and whether they were cached when everything was read.
    children: Vec<(RenderGroupId, bool)>,
    batches: Vec<Batch>,
    runs: Vec<Run>,
    /// In the order in which they are drawn. Nearly always empty.
    blended: Vec<Blended>,
    /// Whether a blend mode of an element reads the backdrop.
    reads_backdrop: bool,
    /// Whether all batches have a bind group.
    bound: bool,
    bundles: Bundles,
    /// Counts how often changes were read.
    round: u32,
    /// Kept to avoid allocations.
    moved: Vec<u32>,
    spare: Vec<Vec<u32>>,
}

impl Default for GroupGeometry {
    fn default() -> Self {
        Self {
            seen: None,
            last_used_ms: 0.0,
            streams: Vec::new(),
            indices: MirroredBuffer::new("indices", wgpu::BufferUsages::INDEX),
            placed: Vec::new(),
            textures: Vec::new(),
            positions: IdMap::default(),
            last_texture: 0,
            cached: Vec::new(),
            children: Vec::new(),
            batches: Vec::new(),
            runs: Vec::new(),
            blended: Vec::new(),
            reads_backdrop: false,
            bound: false,
            bundles: Bundles::default(),
            round: 0,
            moved: Vec::new(),
            spare: Vec::new(),
        }
    }
}

impl GroupGeometry {
    pub fn release(&mut self, resources: &mut crate::registry::GpuResources) {
        self.indices.release(resources);
        for stream in &mut self.streams {
            stream.vertices.release(resources);
        }
    }

    /// Reads everything again next time.
    pub const fn forget(&mut self) {
        self.seen = None;
    }

    /// Frees what was not used for a while. `now` counts the calls of the renderer.
    pub fn release_idle(&mut self, now: u32) {
        self.bundles.release_idle(now);
    }

    pub fn run(&self, run: usize) -> Option<(usize, Range<u32>, usize)> {
        let run = self.runs.get(run)?;
        Some((run.last, run.batches.clone(), run.blended.len()))
    }

    /// The batches of the `index`-th part of a run that has to be blended with the backdrop, and its bounds in the
    /// coordinates of the group.
    pub fn blended(
        &mut self,
        set: &InstructionSet,
        run: usize,
        index: usize,
    ) -> Option<(BlendMode, Range<u32>, Bounds)> {
        let mut range = self.runs.get(run)?.blended.clone();
        let part = range.nth(index)?;
        let part = self.blended.get_mut(part as usize)?;
        let bounds = match part.owner {
            Owner::Node(slot) => {
                let local = part
                    .bounds
                    .get_or_insert_with(|| bounds_of(set, part.elements.clone()));
                let node = set.nodes().get(slot.index())?;
                let mut bounds = Bounds::default();
                bounds.add_bounds(local, Some(&node.transform));
                bounds
            }
            Owner::Cached(position) => self.cached.get(position as usize)?.bounds.clone(),
        };
        Some((part.blend, part.batches.clone(), bounds))
    }

    /// An element may have another shape now.
    fn forget_bounds(&mut self, element: u32) {
        let after = self
            .blended
            .partition_point(|part| part.elements.end <= element);
        if let Some(part) = self.blended.get_mut(after) {
            part.bounds = None;
        }
    }

    pub fn synchronize(
        &mut self,
        ctx: &mut BatchContext<'_>,
        materials: &mut Materials,
        set: &InstructionSet,
    ) -> Result<(), RenderError> {
        let mut divide = false;
        self.round = self.round.wrapping_add(1);
        // The instructions do not change with this, but what belongs together does.
        let is_cached = |id| {
            ctx.groups
                .get(id)
                .is_some_and(|group| group.cache.is_some())
        };
        if !self
            .children
            .iter()
            .all(|(id, cached)| is_cached(*id) == *cached)
        {
            self.forget();
        }
        match set.pending(self.seen) {
            PendingChanges::Nothing => {
                divide |= self.refresh_cached(ctx);
                divide |= self.refresh_textures(ctx);
            }
            PendingChanges::Changes(changes) => {
                for &index in &changes.elements {
                    if let Some(element) = set.element(index) {
                        divide |= self.change_texture(ctx, element.texture, index);
                        self.forget_bounds(index);
                        self.pack(ctx, materials, &element, index);
                    }
                }
                // Each changed element is listed once. If the whole set was packed
                // above, its vertices already include every change of node state.
                if changes.elements.len() != set.element_count() {
                    for &slot in &changes.nodes {
                        for index in set.elements_of(slot) {
                            let placed = self.placed.get(index as usize);
                            if placed.is_some_and(|placed| placed.round != self.round) {
                                self.pack_again(ctx, materials, set, index);
                            }
                        }
                    }
                }
                divide |= self.refresh_cached(ctx);
                divide |= self.refresh_textures(ctx);
            }
            PendingChanges::Everything => {
                self.read(ctx, materials, set);
                self.divide(set);
                self.moved.clear();
                for index in 0..self.placed.len() as u32 {
                    self.pack_again(ctx, materials, set, index);
                }
            }
        }
        if divide {
            self.divide(set);
            for index in std::mem::take(&mut self.moved) {
                self.pack_again(ctx, materials, set, index);
            }
        }
        self.seen = Some(set.revision());
        for quad in &self.cached {
            let stream = self.streams.get_mut(usize::from(quad.placed.stream));
            if let Some(stream) = stream.filter(|_| quad.placed.batch != NO_BATCH) {
                quad.pack(&mut stream.vertices);
            }
        }

        let vertices = self.streams.iter_mut().map(|stream| &mut stream.vertices);
        for buffer in vertices.chain([&mut self.indices]) {
            let is_new = buffer.upload(ctx.gpu, ctx.resources, ctx.stats, ctx.patches)?;
            debug_assert!(!is_new || !self.bound, "bundles keep the old buffer");
        }
        Ok(())
    }

    /// Lays out the vertices and writes the indices, but not the vertices.
    fn read(
        &mut self,
        ctx: &mut BatchContext<'_>,
        materials: &mut Materials,
        set: &InstructionSet,
    ) {
        self.placed.clear();
        self.textures.clear();
        self.positions.clear();
        self.last_texture = 0;
        self.runs.clear();
        self.reads_backdrop = false;
        self.indices.clear();
        for stream in &mut self.streams {
            stream.vertices.clear();
        }

        let count = set.element_count();
        self.find_groups(ctx, set, count as u32);
        self.refresh_cached(ctx);
        self.placed.reserve(count);
        self.indices
            .reserve((count + self.cached.len()) * 6 * size_of::<u32>());
        let mut next = 0;
        for index in 0..count as u32 {
            // The indices are in the order in which everything is drawn.
            while self
                .cached
                .get(next)
                .is_some_and(|quad| quad.before == index)
            {
                self.place_cached(ctx, materials, next);
                next += 1;
            }
            let placed = self.place(ctx, materials, set, index);
            self.placed.push(placed);
        }
        for position in next..self.cached.len() {
            self.place_cached(ctx, materials, position);
        }

        let mut open = Vec::new();
        // Whether the last run goes on, and how many groups came before.
        let (mut goes_on, mut cached, mut groups) = (false, 0, 0);
        for (position, instruction) in set.instructions().iter().enumerate() {
            let went_on = std::mem::take(&mut goes_on);
            match instruction {
                Instruction::Group(_) => {
                    let is_cached = self.children.get(groups).is_some_and(|(_, cached)| *cached);
                    groups += 1;
                    if !is_cached {
                        continue;
                    }
                    goes_on = true;
                    let before = self
                        .cached
                        .get(cached as usize)
                        .map_or(0, |quad| quad.before);
                    cached += 1;
                    if let Some(run) = self.runs.last_mut().filter(|_| went_on) {
                        run.cached.end = cached;
                        run.last = position;
                    } else {
                        self.runs.push(Run {
                            elements: before..before,
                            cached: cached - 1..cached,
                            last: position,
                            ..Run::default()
                        });
                    }
                }
                Instruction::Elements(range) => {
                    let end = range.end.min(self.placed.len() as u32);
                    let range = range.start.min(end)..end;
                    if !open.is_empty() {
                        for index in range.clone() {
                            let slot = set.element(index).map(|element| element.slot);
                            self.placed[index as usize].isolated = open
                                .iter()
                                .any(|(_, isolated)| slot.is_some() && *isolated == slot);
                        }
                    }
                    goes_on = true;
                    let run = self.runs.last_mut();
                    if let Some(run) = run.filter(|run| went_on && run.elements.end == range.start)
                    {
                        run.elements.end = range.end;
                        run.last = position;
                    } else {
                        self.runs.push(Run {
                            elements: range,
                            cached: cached..cached,
                            last: position,
                            ..Run::default()
                        });
                    }
                }
                Instruction::Begin(section) => {
                    let isolated = set.section(*section).and_then(|section| {
                        let is_isolated = matches!(section.kind, SectionKind::Isolated { .. });
                        is_isolated.then_some(section.slot)
                    });
                    open.push((*section, isolated));
                }
                Instruction::End(section) => {
                    open.retain(|(other, _)| other != section);
                }
                _ => {}
            }
        }
        // Materials that are no longer used keep their empty stream, because a scene that is rebuilt often tends to
        // need it again.
    }

    /// Lists the groups in this one.
    fn find_groups(&mut self, ctx: &BatchContext<'_>, set: &InstructionSet, count: u32) {
        self.cached.clear();
        self.children.clear();
        let mut before = 0;
        for instruction in set.instructions() {
            match instruction {
                Instruction::Elements(range) => before = range.end.min(count),
                Instruction::Group(id) => {
                    let group = ctx.groups.get(*id);
                    let is_cached = group.is_some_and(|group| group.cache.is_some());
                    self.children.push((*id, is_cached));
                    if is_cached {
                        self.cached.push(CachedQuad::new(*id, before));
                    }
                }
                _ => {}
            }
        }
    }

    /// Gives cached groups their textures, and looks where they are. Returns whether the batches have to be divided
    /// again.
    fn refresh_cached(&mut self, ctx: &mut BatchContext<'_>) -> bool {
        let mut divide = false;
        for quad in &mut self.cached {
            let blend = quad.refresh(ctx);
            divide |= std::mem::replace(&mut quad.placed.blend, blend) != blend;
            self.reads_backdrop |= blend.needs_backdrop();
        }
        divide
    }

    /// Finds room for the texture of a cached group and writes its indices.
    fn place_cached(&mut self, ctx: &BatchContext<'_>, materials: &Materials, position: usize) {
        let Some(loaded) = materials.get(BUILT_IN) else {
            return;
        };
        const INDICES: [u32; 6] = [0, 1, 2, 0, 2, 3];
        let stream = self.stream_of(BUILT_IN);
        let vertices = &mut self.streams[stream].vertices;
        let first_vertex = vertices.len() / loaded.stride;
        let first_index = self.indices.len() / size_of::<u32>();
        if u32::try_from((first_vertex + 4).max(first_index + INDICES.len())).is_err() {
            log::error!("a cached group does not fit into 32-bit indices");
            return;
        }
        vertices.append(4 * loaded.stride);
        let first_vertex = first_vertex as u32;
        let indices = INDICES.map(|index| first_vertex + index);
        let out = self.indices.append(size_of_val(&indices));
        out.copy_from_slice(bytemuck::cast_slice(&indices));
        let Some(quad) = self.cached.get_mut(position) else {
            return;
        };
        self.textures.push(GroupTexture {
            id: None,
            cached: Some(quad.group),
            uses: 1,
            state: ctx.caches.image(quad.group).map(|image| (image.key, false)),
            batch: NO_BATCH,
            slot: 0,
        });
        quad.placed = Placed {
            first_vertex,
            vertex_count: 4,
            first_index: first_index as u32,
            index_count: INDICES.len() as u32,
            texture: self.textures.len() as u32 - 1,
            stream: stream as u16,
            blend: quad.placed.blend,
            ..Placed::NOWHERE
        };
    }

    /// The position of the stream for a material.
    fn stream_of(&mut self, material: u16) -> usize {
        let known = self
            .streams
            .iter()
            .position(|stream| stream.material == material);
        known.unwrap_or_else(|| {
            self.streams.push(Stream {
                material,
                vertices: MirroredBuffer::new("vertices", wgpu::BufferUsages::VERTEX),
            });
            self.streams.len() - 1
        })
    }

    /// Finds room for an element and writes its indices.
    fn place(
        &mut self,
        ctx: &mut BatchContext<'_>,
        materials: &mut Materials,
        set: &InstructionSet,
        index: u32,
    ) -> Placed {
        let mut placed = Placed {
            first_index: (self.indices.len() / size_of::<u32>()) as u32,
            round: self.round,
            ..Placed::NOWHERE
        };
        let Some(element) = set.element(index) else {
            return placed;
        };
        let Some(material) = materials.position(ctx.extensions, element.material) else {
            return placed;
        };
        let Some(loaded) = materials.get(material) else {
            return placed;
        };
        let vertex_count = element.geometry.vertex_count();
        let expected = vertex_count * loaded.extra_stride;
        if element.extras.len() != expected {
            log_extras(element.key, element.extras.len(), expected);
            return placed;
        }
        let stream = self.stream_of(material);
        let vertices = &mut self.streams[stream].vertices;
        let first_vertex = vertices.len() / loaded.stride;
        let indices = element.geometry.indices();
        let end = (first_vertex + vertex_count).max(placed.first_index as usize + indices.len());
        if u32::try_from(end).is_err() {
            log::error!("{:?} does not fit into 32-bit indices", element.key);
            return placed;
        }
        vertices.append(vertex_count * loaded.stride);
        let out = self.indices.append(size_of_val(indices));
        for (out, index) in out.as_chunks_mut::<4>().0.iter_mut().zip(indices) {
            *out = (first_vertex as u32 + index).to_ne_bytes();
        }

        placed.first_vertex = first_vertex as u32;
        placed.vertex_count = vertex_count as u32;
        placed.index_count = indices.len() as u32;
        placed.texture = self.use_texture(ctx, element.texture);
        placed.stream = stream as u16;
        placed.blend = element.blend;
        self.reads_backdrop |= element.blend.needs_backdrop();
        placed.topology = element.topology;
        placed
    }

    /// Counts one more use of a texture and returns its position.
    fn use_texture(&mut self, ctx: &mut BatchContext<'_>, id: Option<TextureId>) -> u32 {
        // Neighbors often share their texture.
        if let Some(texture) = self.textures.get_mut(self.last_texture as usize)
            && texture.id == id
            && texture.cached.is_none()
            && texture.uses > 0
        {
            texture.uses += 1;
            return self.last_texture;
        }
        let position = *self.positions.entry(id).or_insert_with(|| {
            self.textures.push(GroupTexture {
                id,
                cached: None,
                uses: 0,
                state: None,
                batch: NO_BATCH,
                slot: 0,
            });
            self.textures.len() as u32 - 1
        });
        self.last_texture = position;
        let texture = &mut self.textures[position as usize];
        texture.uses += 1;
        if texture.uses == 1 {
            let state = key_of(ctx, id);
            if texture.state != state {
                texture.state = state;
                self.unbind(position);
            }
        }
        position
    }

    /// Lets all batches with a texture bind their textures again.
    fn unbind(&mut self, texture: u32) {
        for batch in &mut self.batches {
            if batch.textures.contains(&texture) {
                batch.bind_group = None;
                self.bound = false;
            }
        }
    }

    /// Looks for new content, views and samplers of all textures. Returns whether the batches have to be divided
    /// again, because elements can no longer be drawn, can be drawn again, or need another blend equation.
    fn refresh_textures(&mut self, ctx: &mut BatchContext<'_>) -> bool {
        let mut divide = false;
        for position in 0..self.textures.len() {
            let texture = &mut self.textures[position];
            if texture.uses == 0 {
                // The texture may be freed, so nothing can refer to it any more.
                if texture.state.take().is_some() {
                    self.unbind(position as u32);
                }
                continue;
            }
            let state = match texture.cached {
                Some(group) => ctx.caches.image(group).map(|image| (image.key, false)),
                None => key_of(ctx, texture.id),
            };
            if texture.state != state {
                let straight = |state: Option<(_, bool)>| state.map(|(_, straight)| straight);
                divide |= straight(texture.state) != straight(state);
                texture.state = state;
                self.unbind(position as u32);
            }
        }
        divide
    }

    /// Finds a slot for the texture of an element if it is a new one. Returns whether there is none in its batch.
    fn change_texture(
        &mut self,
        ctx: &mut BatchContext<'_>,
        id: Option<TextureId>,
        index: u32,
    ) -> bool {
        let Some(placed) = self.placed.get(index as usize).copied() else {
            return false;
        };
        let old = placed.texture as usize;
        if placed.stream == NO_STREAM || self.textures[old].id == id {
            return false;
        }
        self.textures[old].uses -= 1;
        let new = self.use_texture(ctx, id);
        self.placed[index as usize].texture = new;

        let texture = &self.textures[new as usize];
        let (Some(batch), Some((_, straight))) =
            (self.batches.get_mut(placed.batch as usize), texture.state)
        else {
            return true;
        };
        if Blend::new(placed.blend, straight) != batch.blend {
            return true;
        }
        // The texture often stays in its last batch. Its slot may have been
        // reused after its last element changed textures, so check both.
        if texture.batch == placed.batch
            && batch.textures.get(usize::from(texture.slot)) == Some(&new)
        {
            self.placed[index as usize].slot = texture.slot;
            return false;
        }
        let known = batch.textures.iter().position(|texture| *texture == new);
        // Without the second search, an animation would fill a slot with every image and need larger and larger shaders.
        let unused = |texture: &u32| self.textures[*texture as usize].uses == 0;
        let slot = match known.or_else(|| batch.textures.iter().position(unused)) {
            Some(slot) => {
                if batch.textures[slot] != new {
                    batch.textures[slot] = new;
                    batch.bind_group = None;
                    self.bound = false;
                }
                slot
            }
            None if batch.textures.len() < MAX_TEXTURES => {
                batch.textures.push(new);
                batch.bind_group = None;
                self.bound = false;
                batch.textures.len() - 1
            }
            None => return true,
        };
        let texture = &mut self.textures[new as usize];
        texture.batch = placed.batch;
        texture.slot = slot as u8;
        self.placed[index as usize].slot = texture.slot;
        false
    }

    /// Divides the elements into batches. Lists those that got another slot in `moved`.
    fn divide(&mut self, set: &InstructionSet) {
        for batch in self.batches.drain(..) {
            self.spare.push(batch.textures);
        }
        self.bound = false;
        self.moved.clear();
        self.blended.clear();
        for texture in &mut self.textures {
            texture.batch = NO_BATCH;
        }
        for run in &mut self.runs {
            let first_batch = self.batches.len() as u32;
            let first_blended = self.blended.len();
            // Whether the last batch can take more elements.
            let mut open = false;
            // Whether the last element was blended with the backdrop.
            let mut in_blended = false;
            let mut next = run.elements.start;
            for position in run.cached.clone().map(Some).chain([None]) {
                let quad = position.and_then(|position| self.cached.get_mut(position as usize));
                let end = quad.as_ref().map_or(run.elements.end, |quad| quad.before);
                for index in next..end.min(run.elements.end) {
                    let placed = &mut self.placed[index as usize];
                    if self.reads_backdrop {
                        let element = set.element(index);
                        let element = element.filter(|_| placed.blend.needs_backdrop());
                        let owner = element.map(|element| Owner::Node(element.slot));
                        let last = self.blended.last_mut().filter(|last| {
                            in_blended && Some(last.owner) == owner && last.blend == placed.blend
                        });
                        if let Some(last) = last {
                            last.elements.end = index + 1;
                        } else {
                            // What is blended with the backdrop has batches of its own.
                            open &= !in_blended && owner.is_none();
                            let current = self.batches.len() as u32;
                            self.blended.extend(owner.map(|owner| Blended {
                                owner,
                                blend: placed.blend,
                                elements: index..index + 1,
                                batches: current..current,
                                bounds: None,
                            }));
                        }
                        in_blended = owner.is_some();
                    }
                    let slot = placed.slot;
                    let (batches, spare) = (&mut self.batches, &mut self.spare);
                    open = join(batches, &mut self.textures, spare, placed, open);
                    if placed.batch == NO_BATCH {
                        continue;
                    }
                    if let Some(batch) = batches.last_mut() {
                        batch.elements += 1;
                    }
                    if in_blended && let Some(part) = self.blended.last_mut() {
                        part.batches.end = placed.batch + 1;
                    }
                    if placed.slot != slot {
                        self.moved.push(index);
                    }
                }
                next = next.max(end);
                let Some((position, quad)) = position.zip(quad) else {
                    continue;
                };
                let blend = quad.placed.blend;
                let is_blended = blend.needs_backdrop();
                open &= !in_blended && !is_blended;
                in_blended = is_blended;
                let (batches, spare) = (&mut self.batches, &mut self.spare);
                let current = batches.len() as u32;
                open = join(batches, &mut self.textures, spare, &mut quad.placed, open);
                if is_blended {
                    self.blended.push(Blended {
                        owner: Owner::Cached(position),
                        blend,
                        elements: quad.before..quad.before,
                        batches: current..batches.len() as u32,
                        bounds: None,
                    });
                }
            }
            run.batches = first_batch..self.batches.len() as u32;
            run.blended = first_blended as u32..self.blended.len() as u32;
        }
    }

    fn pack_again(
        &mut self,
        ctx: &BatchContext<'_>,
        materials: &Materials,
        set: &InstructionSet,
        index: u32,
    ) {
        if let Some(element) = set.element(index) {
            self.pack(ctx, materials, &element, index);
        }
    }

    /// Writes the vertices of an element.
    // See `InstructionSet::element`.
    #[inline(always)]
    fn pack(
        &mut self,
        ctx: &BatchContext<'_>,
        materials: &Materials,
        element: &ElementRef<'_>,
        index: u32,
    ) {
        let Some(placed) = self.placed.get_mut(index as usize) else {
            return;
        };
        placed.round = self.round;
        let Some(stream) = self.streams.get_mut(usize::from(placed.stream)) else {
            return;
        };
        let Some(material) = materials.get(stream.material) else {
            return;
        };
        let start = placed.first_vertex as usize * material.stride;
        let end = start + placed.vertex_count as usize * material.stride;
        let out = stream.vertices.change(start..end);
        let placement = BatchPlacement {
            texture_slot: placed.slot.into(),
            alpha: if placed.isolated {
                1.0
            } else {
                element.node.alpha
            },
            round_pixels: ctx.round_pixels || element.node.round_pixels,
        };
        if material.is_default {
            pack_default(element, &placement, out);
        } else {
            material.material.pack(element, &placement, out);
        }
    }

    /// Creates the bind groups that are missing.
    pub fn bind(
        &mut self,
        ctx: &mut BatchContext<'_>,
        pipelines: &mut Pipelines,
    ) -> Result<(), RenderError> {
        if std::mem::replace(&mut self.bound, true) {
            return Ok(());
        }
        self.bundles.clear();
        let white_key = ctx.store.white(ctx.gpu, ctx.resources).0;
        let Some(white) = ctx.store.white_binding() else {
            return Ok(());
        };
        let mut keys = Vec::with_capacity(MAX_TEXTURES);
        let mut bindings = Vec::with_capacity(MAX_TEXTURES);
        for batch in &mut self.batches {
            if batch.bind_group.is_some() {
                continue;
            }
            keys.clear();
            bindings.clear();
            for &position in &batch.textures {
                let texture = &self.textures[position as usize];
                let binding = match texture.cached {
                    Some(group) => ctx.caches.image(group).map(|image| &image.binding),
                    None => texture.id.and_then(|id| ctx.store.prepared(id)),
                };
                let known = texture.state.and_then(|(key, _)| Some((key, binding?)));
                let (key, binding) = known.unwrap_or((white_key, white));
                keys.push(key);
                bindings.push(binding);
            }
            batch.bind_group = Some(pipelines.bind_textures(ctx.gpu, &keys, &bindings, white));
        }
        Ok(())
    }

    /// Draws some batches.
    pub fn draw(
        &mut self,
        ctx: &mut DrawContext<'_>,
        pass: &mut crate::target::DrawPass<'_>,
        batches: Range<u32>,
        target: &TargetFormat,
        globals: &GroupGlobals<'_>,
    ) {
        let mut bundles = std::mem::take(&mut self.bundles);
        let bundle = bundles.get(&batches, target, globals, ctx.round, || {
            let mut encoder = bundle::encoder(ctx.gpu, target);
            let (draw_calls, elements) =
                self.record(ctx, &mut encoder, batches.clone(), target, globals);
            let commands = encoder.finish(&wgpu::RenderBundleDescriptor {
                label: Some("batches"),
            });
            Bundle {
                commands,
                draw_calls,
                elements,
                #[cfg(debug_assertions)]
                list: self.list(ctx, batches.clone(), target, globals),
            }
        });
        let (draw_calls, elements) = match bundle {
            Some(bundle) => {
                #[cfg(debug_assertions)]
                assert!(
                    bundle.list == self.list(ctx, batches, target, globals),
                    "a render bundle is outdated"
                );
                pass.execute_bundles([&bundle.commands]);
                (bundle.draw_calls, bundle.elements)
            }
            None => self.record(ctx, pass, batches, target, globals),
        };
        self.bundles = bundles;
        ctx.stats.draw_calls += draw_calls;
        ctx.stats.elements += elements;
    }

    /// What [`GroupGeometry::record`] does.
    #[cfg(debug_assertions)]
    fn list(
        &self,
        ctx: &mut DrawContext<'_>,
        batches: Range<u32>,
        target: &TargetFormat,
        globals: &GroupGlobals<'_>,
    ) -> super::command_list::CommandList {
        let mut list = super::command_list::CommandList::default();
        self.record(ctx, &mut list, batches, target, globals);
        list
    }

    /// Returns how many draw calls and elements there are.
    fn record<'a>(
        &self,
        ctx: &mut DrawContext<'_>,
        out: &mut impl RenderEncoder<'a>,
        batches: Range<u32>,
        target: &TargetFormat,
        globals: &GroupGlobals<'_>,
    ) -> (u32, u32) {
        let range = batches.start as usize..batches.end as usize;
        let batches = self.batches.get(range).unwrap_or_default();
        let (mut format, mut stream, mut isolated) = (None, None, None);
        let mut bound: Option<&wgpu::BindGroup> = None;
        let (mut draw_calls, mut elements) = (0, 0);
        if let Some(indices) = self.indices.get().filter(|_| !batches.is_empty()) {
            out.set_index_buffer(indices.slice(..), wgpu::IndexFormat::Uint32);
        }
        for batch in batches {
            let Some(current) = self.streams.get(usize::from(batch.stream)) else {
                continue;
            };
            let wanted = BatchFormat {
                material: current.material,
                class: texture_class(batch.textures.len()),
                blend: batch.blend,
                topology: batch.topology,
            };
            if batch.indices.is_empty() {
                continue;
            }
            let (Some(vertices), Some(textures)) = (current.vertices.get(), &batch.bind_group)
            else {
                continue;
            };
            if format != Some(wanted) {
                let pipeline = ctx
                    .pipelines
                    .pipeline(ctx.gpu, ctx.materials, &wanted, target);
                let Some(pipeline) = pipeline else {
                    continue;
                };
                out.set_pipeline(pipeline);
                format = Some(wanted);
            }
            if isolated != Some(batch.isolated) {
                let offset = if batch.isolated {
                    globals.isolated
                } else {
                    globals.usual
                };
                out.set_bind_group(0, Some(globals.bind_group), &[offset]);
                isolated = Some(batch.isolated);
            }
            if stream != Some(batch.stream) {
                out.set_vertex_buffer(0, Some(vertices.slice(..)));
                stream = Some(batch.stream);
            }
            if bound != Some(textures) {
                out.set_bind_group(1, Some(textures), &[]);
                bound = Some(textures);
            }
            out.draw_indexed(batch.indices.clone(), 0, 0..1);
            draw_calls += 1;
            elements += batch.elements;
        }
        (draw_calls, elements)
    }
}

/// Puts something into the last batch if that is `open` and it fits, or else into a new one. Returns whether the batch can
/// take more. What cannot be drawn gets no batch.
#[inline]
fn join(
    batches: &mut Vec<Batch>,
    textures: &mut [GroupTexture],
    spare: &mut Vec<Vec<u32>>,
    placed: &mut Placed,
    open: bool,
) -> bool {
    let texture = textures.get_mut(placed.texture as usize);
    let texture = texture.filter(|_| placed.stream != NO_STREAM);
    let Some((texture, straight)) =
        texture.and_then(|texture| texture.state.map(|(_, straight)| (texture, straight)))
    else {
        placed.batch = NO_BATCH;
        return false;
    };
    let blend = Blend::new(placed.blend, straight);
    let current = batches.len() as u32;
    let fits = open
        && batches.last().is_some_and(|batch| {
            batch.stream == placed.stream
                && batch.blend == blend
                && batch.topology == placed.topology
                && batch.isolated == placed.isolated
                && batch.indices.end == placed.first_index
                && (texture.batch == current - 1 || batch.textures.len() < MAX_TEXTURES)
        });
    if !fits {
        let mut textures = spare.pop().unwrap_or_default();
        textures.clear();
        batches.push(Batch {
            stream: placed.stream,
            blend,
            topology: placed.topology,
            isolated: placed.isolated,
            elements: 0,
            indices: placed.first_index..placed.first_index,
            textures,
            bind_group: None,
        });
    }
    let last = batches.len() - 1;
    let batch = &mut batches[last];
    if texture.batch != last as u32 {
        texture.batch = last as u32;
        texture.slot = batch.textures.len() as u8;
        batch.textures.push(placed.texture);
    }
    placed.batch = last as u32;
    placed.slot = texture.slot;
    batch.indices.end = placed.first_index + placed.index_count;
    // Strips would be connected with each other.
    !matches!(
        placed.topology,
        Topology::LineStrip | Topology::TriangleStrip
    )
}

/// What elements cover, in the coordinates of their node.
fn bounds_of(set: &InstructionSet, elements: Range<u32>) -> Bounds {
    let mut bounds = Bounds::default();
    for element in elements.filter_map(|index| set.element(index)) {
        match element.geometry {
            GeometryRef::Quad { rect, .. } => bounds.add_rect(&rect, None),
            GeometryRef::Mesh { positions, .. } => {
                for [x, y] in positions {
                    bounds.min_x = bounds.min_x.min(*x);
                    bounds.min_y = bounds.min_y.min(*y);
                    bounds.max_x = bounds.max_x.max(*x);
                    bounds.max_y = bounds.max_y.max(*y);
                }
            }
        }
    }
    bounds
}

fn log_extras(key: ElementKey, actual: usize, expected: usize) {
    log::warn!(
        "{key:?} is left out: its material needs {expected} bytes of extra data, got {actual}"
    );
}

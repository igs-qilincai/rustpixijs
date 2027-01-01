use std::cell::RefCell;
use std::collections::HashMap;
use std::fmt::Debug;
use std::hash::Hash;
use std::rc::{Rc, Weak};
use std::time::Duration;

use crate::bounds::Bounds;
use crate::interface::{
    Backend, BlendMode, CacheOptions, CaptureOptions, CapturedImage, Changes, ContentId,
    ElementKey, ElementRef, Instruction, InstructionSet, LocalFuture, MaterialId, NodeId, NodeSlot,
    NodeState, Payload, Pending, PendingChanges, PipeId, RenderError, RenderFrame, RenderGroup,
    RenderGroupId, RenderGroups, RenderOptions, RenderTarget, Renderer, RendererInfo, Revision,
    Section, SectionIndex, SectionKind, TextureContent, TextureId, TextureLibrary, TextureRegion,
    TextureSource,
};
use crate::math::{Matrix, Point};

/// An element as it would appear on the target.
#[derive(Clone, Debug, PartialEq)]
pub struct DrawnElement {
    pub node: NodeId,
    pub key: ElementKey,
    /// In coordinates of the target, or of its frame.
    pub positions: Vec<[f32; 2]>,
    pub uvs: Vec<[f32; 2]>,
    pub indices: Vec<u32>,
    /// Straight colors for each vertex, with tint and alpha. Inside of an isolated section, the alpha of the node
    /// is left out.
    pub colors: Vec<[f32; 4]>,
    pub texture: Option<TextureId>,
    pub blend: BlendMode,
    pub material: MaterialId,
    pub extras: Vec<u8>,
}

/// What a renderer does, in order.
#[derive(Clone, Debug)]
pub enum Step {
    BeginGroup(RenderGroupId),
    EndGroup,
    Element(DrawnElement),
    Custom {
        node: NodeId,
        key: ElementKey,
        pipe: PipeId,
        blend: BlendMode,
        payload: Payload,
    },
    BeginSection {
        node: NodeId,
        kind: SectionKind,
        bounds: Bounds,
        mask_bounds: Bounds,
        followed: Vec<Option<Matrix>>,
    },
    MaskReady,
    /// `alpha` is that of the node, including the render group. Isolated sections are drawn with it.
    EndSection {
        alpha: f32,
    },
    /// The texture of a cached group. The steps of its content only come before it if the texture was drawn
    /// again.
    Cache {
        group: RenderGroupId,
        /// From the coordinates of the group to those of the target.
        transform: Matrix,
        /// Those with which the texture was drawn.
        bounds: Bounds,
    },
}

/// Pixels that a renderer sends to the GPU.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Upload {
    Texture(TextureId),
    Region(TextureId, TextureRegion),
}

/// What happened during the last [`Renderer::render`] or [`Renderer::upload`].
#[derive(Clone, Debug, Default)]
pub struct Recording {
    pub steps: Vec<Step>,
    pub uploads: Vec<Upload>,
    /// Groups whose data was read from scratch.
    pub full_reads: Vec<RenderGroupId>,
    /// Elements that were read again because they were listed as changed.
    pub changed_elements: usize,
    /// Nodes that were read again because they were listed as changed.
    pub changed_nodes: usize,
    /// Textures that were freed.
    pub released: Vec<TextureId>,
    /// Elements that were left out because their texture does not exist.
    pub skipped_elements: usize,
}

impl Recording {
    pub fn elements(&self) -> impl Iterator<Item = &DrawnElement> {
        self.steps.iter().filter_map(|step| match step {
            Step::Element(element) => Some(element),
            _ => None,
        })
    }

    /// The nodes and keys of all elements, in the order in which they are drawn.
    pub fn order(&self) -> Vec<(NodeId, u64)> {
        self.elements()
            .map(|element| (element.node, element.key.0))
            .collect()
    }
}

/// A copy of the data of an element.
#[derive(Clone, Debug, PartialEq)]
struct StoredElement {
    slot: NodeSlot,
    key: ElementKey,
    positions: Vec<[f32; 2]>,
    uvs: Vec<[f32; 2]>,
    indices: Vec<u32>,
    colors: Vec<[f32; 4]>,
    texture: Option<TextureId>,
    blend: BlendMode,
    material: MaterialId,
    extras: Vec<u8>,
}

impl StoredElement {
    fn new(element: &ElementRef<'_>) -> Self {
        let count = element.geometry.vertex_count();
        let vertices = (0..count).filter_map(|index| element.geometry.vertex(index));
        let (positions, uvs) = vertices.unzip();
        Self {
            slot: element.slot,
            key: element.key,
            positions,
            uvs,
            indices: element.geometry.indices().to_vec(),
            colors: (0..count).map(|index| element.color.at(index)).collect(),
            texture: element.texture,
            blend: element.blend,
            material: element.material,
            extras: element.extras.to_vec(),
        }
    }
}

/// What a real renderer would have on the GPU for a render group.
#[derive(Default)]
struct Mirror {
    seen: Option<Revision>,
    elements: Vec<StoredElement>,
    nodes: Vec<NodeState>,
    sections: Vec<Section>,
    payloads: Vec<Payload>,
}

impl Mirror {
    fn read(set: &InstructionSet) -> Self {
        Self {
            seen: Some(set.revision()),
            elements: read_elements(set),
            nodes: set.nodes().to_vec(),
            sections: set.sections().to_vec(),
            payloads: read_payloads(set),
        }
    }

    fn apply(&mut self, set: &InstructionSet, changes: &Changes) {
        for &index in &changes.elements {
            let stored = self.elements.get_mut(index as usize);
            if let (Some(stored), Some(element)) = (stored, set.element(index)) {
                *stored = StoredElement::new(&element);
            }
        }
        for slot in &changes.nodes {
            let stored = self.nodes.get_mut(slot.index());
            if let (Some(stored), Some(state)) = (stored, set.nodes().get(slot.index())) {
                *stored = *state;
            }
        }
        for index in &changes.sections {
            let stored = self.sections.get_mut(index.index());
            if let (Some(stored), Some(section)) = (stored, set.section(*index)) {
                *stored = section.clone();
            }
        }
        for &index in &changes.customs {
            let stored = self.payloads.get_mut(index as usize);
            if let (Some(stored), Some(custom)) = (stored, set.customs().get(index as usize)) {
                *stored = custom.payload.clone();
            }
        }
        self.seen = Some(set.revision());
    }

    fn is_complete(&self, set: &InstructionSet) -> bool {
        let payloads = read_payloads(set);
        same(&self.elements[..], &read_elements(set))
            && same(&self.nodes[..], set.nodes())
            && self.sections.len() == set.sections().len()
            && self.sections.iter().zip(set.sections()).all(same_section)
            && self.payloads.len() == payloads.len()
            && self
                .payloads
                .iter()
                .zip(&payloads)
                .all(|(a, b)| a.same_as(b))
    }
}

fn read_payloads(set: &InstructionSet) -> Vec<Payload> {
    let customs = set.customs().iter();
    customs.map(|custom| custom.payload.clone()).collect()
}

/// Whether two values are equal, or would be if NaN was equal to itself.
fn same<T: Debug + PartialEq + ?Sized>(a: &T, b: &T) -> bool {
    a == b || format!("{a:?}") == format!("{b:?}")
}

/// Only compares what can change without a new structure.
fn same_section((a, b): (&Section, &Section)) -> bool {
    let same_kind = match (&a.kind, &b.kind) {
        (
            SectionKind::PolygonMask { points: a, .. },
            SectionKind::PolygonMask { points: b, .. },
        ) => same(a, b),
        (SectionKind::Filter { filters: a }, SectionKind::Filter { filters: b }) => {
            Rc::ptr_eq(a, b)
        }
        _ => true,
    };
    same_kind
        && same(&a.bounds, &b.bounds)
        && same(&a.mask_bounds, &b.mask_bounds)
        && same(&a.followed, &b.followed)
}

/// What the texture of a cached group was drawn with.
struct CacheTexture {
    options: CacheOptions,
    resolution: f32,
    bounds: Bounds,
}

struct MirroredTexture {
    seen: Revision,
    levels: Vec<Vec<u8>>,
}

/// Copies of what belongs to a scene, by the numbers of the scene and of the thing. The scene can disappear at any time.
struct Copies<K, V>(HashMap<(ContentId, K), (Weak<ContentId>, V)>);

impl<K, V> Default for Copies<K, V> {
    fn default() -> Self {
        Self(HashMap::new())
    }
}

impl<K: Copy + Eq + Hash, V> Copies<K, V> {
    fn get(&self, owner: ContentId, key: K) -> Option<&V> {
        self.0.get(&(owner, key)).map(|(_, copy)| copy)
    }

    fn get_mut(&mut self, owner: ContentId, key: K) -> Option<&mut V> {
        self.0.get_mut(&(owner, key)).map(|(_, copy)| copy)
    }

    fn insert(&mut self, owner: Weak<ContentId>, key: K, copy: V) {
        if let Some(id) = owner.upgrade() {
            self.0.insert((*id, key), (owner, copy));
        }
    }

    fn remove(&mut self, owner: ContentId, key: K) {
        self.0.remove(&(owner, key));
    }

    /// Asks `keep` about everything of an owner.
    fn retain(&mut self, owner: ContentId, mut keep: impl FnMut(K, &V) -> bool) {
        self.0
            .retain(|(id, key), (_, copy)| *id != owner || keep(*key, copy));
    }

    fn forget_orphans(&mut self) {
        self.0.retain(|_, (owner, _)| owner.strong_count() > 0);
    }
}

/// Whether a renderer can still be used. Captures that are not ready yet look at it too.
#[derive(Debug, Default)]
struct Condition {
    lost: Option<String>,
    destroyed: bool,
}

impl Condition {
    fn check(&self) -> Result<(), RenderError> {
        if self.destroyed {
            return Err(RenderError::Destroyed);
        }
        match &self.lost {
            Some(reason) => Err(RenderError::Lost(reason.clone())),
            None => Ok(()),
        }
    }
}

/// A renderer that draws nothing and writes down what it is told.
///
/// Like a real renderer, it keeps copies of instructions and textures and only reads again what is listed as
/// changed. If its copy then differs from the original, a change was not listed and rendering fails.
pub struct RecordingRenderer {
    info: RendererInfo,
    condition: Rc<RefCell<Condition>>,
    groups: Copies<RenderGroupId, Mirror>,
    caches: Copies<RenderGroupId, CacheTexture>,
    textures: Copies<TextureId, MirroredTexture>,
    /// When it last looked for textures to free.
    released: Option<Revision>,
    recording: Recording,
}

impl Default for RecordingRenderer {
    fn default() -> Self {
        Self {
            info: RendererInfo::new(Backend::None, "recording".to_owned(), 2048),
            condition: Rc::default(),
            groups: Copies::default(),
            caches: Copies::default(),
            textures: Copies::default(),
            released: None,
            recording: Recording::default(),
        }
    }
}

impl RecordingRenderer {
    pub fn new() -> Self {
        Self::default()
    }

    pub const fn recording(&self) -> &Recording {
        &self.recording
    }

    /// Textures that would be on the GPU.
    pub fn live_textures(&self) -> usize {
        self.textures.0.len()
    }

    /// Behaves from now on as if the device was lost.
    pub fn lose(&mut self, reason: &str) {
        self.condition.borrow_mut().lost = Some(reason.to_owned());
    }

    fn check_usable(&self) -> Result<(), RenderError> {
        self.condition.borrow().check()
    }

    fn release_textures(&mut self, library: &TextureLibrary) {
        let revision = library.release_revision();
        if self.released.replace(revision) == Some(revision) {
            return;
        }
        let released = &mut self.recording.released;
        self.textures.retain(library.id(), |id, texture| {
            let keep = library
                .get(id)
                .is_some_and(|source| !source.is_unloaded(texture.seen));
            if !keep {
                released.push(id);
            }
            keep
        });
    }

    fn upload_texture(
        &mut self,
        id: TextureId,
        library: &TextureLibrary,
    ) -> Result<(), RenderError> {
        let Some(source) = library.get(id) else {
            return Ok(());
        };
        let TextureContent::Pixels(pixels) = source.content() else {
            return Ok(());
        };
        let owner = library.id();
        let seen = self.textures.get(owner, id).map(|texture| texture.seen);
        let uploads = &mut self.recording.uploads;
        match (source.pending(seen), self.textures.get_mut(owner, id)) {
            (Pending::Nothing, _) => {}
            (Pending::Parts(parts), Some(texture)) => {
                for (_, region) in parts {
                    uploads.push(Upload::Region(id, *region));
                    copy_region(source, region, &mut texture.levels);
                }
                texture.seen = source.revision();
            }
            _ => {
                uploads.push(Upload::Texture(id));
                let texture = MirroredTexture {
                    seen: source.revision(),
                    levels: pixels.clone(),
                };
                self.textures.insert(library.watch(), id, texture);
            }
        }
        if self
            .textures
            .get(owner, id)
            .is_none_or(|texture| texture.levels != *pixels)
        {
            return Err(incomplete(format!("texture {id:?}")));
        }
        Ok(())
    }

    fn read_group(
        &mut self,
        groups: &RenderGroups,
        id: RenderGroupId,
        set: &InstructionSet,
    ) -> Result<(), RenderError> {
        let owner = groups.id();
        if self.groups.get(owner, id).is_none() {
            self.groups.insert(groups.watch(), id, Mirror::default());
        }
        let Some(mirror) = self.groups.get_mut(owner, id) else {
            return Ok(());
        };
        match set.pending(mirror.seen) {
            PendingChanges::Nothing => {}
            PendingChanges::Changes(changes) => {
                mirror.apply(set, changes);
                self.recording.changed_elements += changes.elements.len();
                self.recording.changed_nodes += changes.nodes.len();
            }
            PendingChanges::Everything => {
                *mirror = Mirror::read(set);
                self.recording.full_reads.push(id);
            }
        }
        if !mirror.is_complete(set) {
            return Err(incomplete(format!("render group {id:?}")));
        }
        Ok(())
    }

    /// `base` is where the transforms of groups lead to.
    fn draw_group(
        &mut self,
        id: RenderGroupId,
        base: Matrix,
        frame: &RenderFrame<'_>,
        parents: &mut Vec<RenderGroupId>,
    ) -> Result<(), RenderError> {
        let Some(group) = frame.groups.get(id) else {
            return Err(RenderError::Gpu(format!("there is no render group {id:?}")));
        };
        if parents.contains(&id) {
            return Err(RenderError::Gpu(format!("{id:?} contains itself")));
        }
        let mut transform = base;
        if !parents.is_empty() {
            transform.append(&group.transform);
        }
        let owner = frame.groups.id();
        let Some(options) = group.cache else {
            self.caches.remove(owner, id);
            return self.draw_content(id, group, transform, base, frame, parents);
        };
        let resolution = options.resolution.unwrap_or(frame.resolution);
        let known = self
            .caches
            .get(owner, id)
            .filter(|cache| cache.options == options && cache.resolution == resolution);
        let bounds = match known {
            Some(cache) => cache.bounds.clone(),
            None => {
                let own = Matrix::IDENTITY;
                self.draw_content(id, group, own, own, frame, parents)?;
                let cache = CacheTexture {
                    options,
                    resolution,
                    bounds: group.bounds.clone(),
                };
                self.caches.insert(frame.groups.watch(), id, cache);
                group.bounds.clone()
            }
        };
        self.recording.steps.push(Step::Cache {
            group: id,
            transform,
            bounds,
        });
        Ok(())
    }

    fn draw_content(
        &mut self,
        id: RenderGroupId,
        group: &RenderGroup,
        transform: Matrix,
        base: Matrix,
        frame: &RenderFrame<'_>,
        parents: &mut Vec<RenderGroupId>,
    ) -> Result<(), RenderError> {
        parents.push(id);
        let set = &group.instructions;
        self.read_group(frame.groups, id, set)?;
        self.recording.steps.push(Step::BeginGroup(id));
        let mut open = Vec::new();
        for instruction in set.instructions() {
            match instruction {
                Instruction::Elements(range) => {
                    for index in range.clone() {
                        if let Some(element) = set.element(index) {
                            self.draw_element(&element, group, transform, &open, frame.textures)?;
                        }
                    }
                }
                Instruction::Custom(index) => {
                    if let Some(custom) = set.customs().get(*index as usize)
                        && let Some(state) = set.nodes().get(custom.slot.index())
                    {
                        self.recording.steps.push(Step::Custom {
                            node: state.node,
                            key: custom.key,
                            pipe: custom.pipe,
                            blend: custom.blend,
                            payload: custom.payload.clone(),
                        });
                    }
                }
                Instruction::Group(inner) => self.draw_group(*inner, base, frame, parents)?,
                Instruction::Begin(index) => {
                    open.push(*index);
                    if let Some(section) = set.section(*index)
                        && let Some(state) = set.nodes().get(section.slot.index())
                    {
                        self.recording.steps.push(Step::BeginSection {
                            node: state.node,
                            kind: section.kind.clone(),
                            bounds: section.bounds.clone(),
                            mask_bounds: section.mask_bounds.clone(),
                            followed: section.followed.clone(),
                        });
                    }
                }
                Instruction::MaskReady(index) => {
                    if open.last() != Some(index) {
                        return Err(RenderError::Gpu("a mask is not nested properly".into()));
                    }
                    self.recording.steps.push(Step::MaskReady);
                }
                Instruction::End(index) => {
                    if open.pop() != Some(*index) {
                        return Err(RenderError::Gpu("a section is not nested properly".into()));
                    }
                    let alpha = set
                        .section(*index)
                        .and_then(|section| set.nodes().get(section.slot.index()))
                        .map_or(1.0, |state| state.alpha);
                    self.recording.steps.push(Step::EndSection {
                        alpha: alpha * group_alpha(group),
                    });
                }
            }
        }
        if !open.is_empty() {
            return Err(RenderError::Gpu("a section was not ended".into()));
        }
        self.recording.steps.push(Step::EndGroup);
        parents.pop();
        Ok(())
    }

    fn draw_element(
        &mut self,
        element: &ElementRef<'_>,
        group: &RenderGroup,
        mut transform: Matrix,
        open: &[SectionIndex],
        textures: &TextureLibrary,
    ) -> Result<(), RenderError> {
        if let Some(texture) = element.texture {
            if !textures.contains(texture) {
                self.recording.skipped_elements += 1;
                return Ok(());
            }
            self.upload_texture(texture, textures)?;
        }
        let isolated = open
            .iter()
            .filter_map(|index| group.instructions.section(*index))
            .any(|section| {
                section.slot == element.slot && matches!(section.kind, SectionKind::Isolated { .. })
            });
        let alpha = if isolated {
            1.0
        } else {
            element.node.alpha * group_alpha(group)
        };
        transform.append(&element.node.transform);
        let mut stored = StoredElement::new(element);
        for [x, y] in &mut stored.positions {
            let point = transform.apply(Point::new(*x, *y));
            (*x, *y) = (point.x, point.y);
        }
        for color in &mut stored.colors {
            for (channel, tint) in element.node.tint.iter().enumerate() {
                let group_tint = if group.cache.is_some() {
                    255
                } else {
                    group.tint[channel]
                };
                color[channel] *= f32::from(*tint) / 255.0 * f32::from(group_tint) / 255.0;
            }
            color[3] *= alpha;
        }
        self.recording.steps.push(Step::Element(DrawnElement {
            node: element.node.node,
            key: stored.key,
            positions: stored.positions,
            uvs: stored.uvs,
            indices: stored.indices,
            colors: stored.colors,
            texture: stored.texture,
            blend: stored.blend,
            material: stored.material,
            extras: stored.extras,
        }));
        Ok(())
    }
}

const fn group_alpha(group: &RenderGroup) -> f32 {
    if group.cache.is_some() {
        1.0
    } else {
        group.alpha
    }
}

fn read_elements(set: &InstructionSet) -> Vec<StoredElement> {
    (0..set.element_count() as u32)
        .filter_map(|index| set.element(index))
        .map(|element| StoredElement::new(&element))
        .collect()
}

fn copy_region(source: &TextureSource, region: &TextureRegion, levels: &mut [Vec<u8>]) {
    let descriptor = source.descriptor();
    let block = descriptor.format.block_size();
    let (width, height) = descriptor.level_size(region.mip_level);
    let stride = width.div_ceil(block.width) as usize * block.bytes;
    let layer = stride * height.div_ceil(block.height) as usize * region.layer as usize;
    let start = layer
        + (region.y / block.height) as usize * stride
        + (region.x / block.width) as usize * block.bytes;
    let Some(level) = levels.get_mut(region.mip_level as usize) else {
        return;
    };
    for (index, row) in source.rows(region).enumerate() {
        let first = start + index * stride;
        if let Some(target) = level.get_mut(first..first + row.len()) {
            target.copy_from_slice(row);
        }
    }
}

fn incomplete(what: String) -> RenderError {
    RenderError::Gpu(format!("not all changes of {what} were listed"))
}

impl Renderer for RecordingRenderer {
    fn info(&self) -> &RendererInfo {
        &self.info
    }

    fn lost(&self) -> Option<String> {
        self.condition.borrow().lost.clone()
    }

    fn render(
        &mut self,
        frame: &mut RenderFrame<'_>,
        options: &RenderOptions,
    ) -> Result<(), RenderError> {
        self.check_usable()?;
        if let RenderTarget::Attachments {
            id,
            mip_level,
            layer,
            ..
        } = options.target
        {
            frame.textures.render_attachments(id, mip_level, layer)?;
        }
        if let RenderTarget::Texture { id, .. } = options.target {
            let source = frame.textures.get(id);
            if !source.is_some_and(|source| *source.content() == TextureContent::Gpu) {
                return Err(RenderError::Target(id));
            }
        }
        self.recording = Recording::default();
        self.groups.forget_orphans();
        self.caches.forget_orphans();
        self.textures.forget_orphans();
        self.release_textures(frame.textures);
        let (owner, groups) = (frame.groups.id(), frame.groups);
        self.groups.retain(owner, |id, _| groups.contains(id));
        self.caches.retain(owner, |id, _| groups.contains(id));
        let root = frame.groups.get(frame.root).map(|root| root.transform);
        let base = options.transform.or(root).unwrap_or(Matrix::IDENTITY);
        self.draw_group(frame.root, base, frame, &mut Vec::new())
    }

    fn upload(&mut self, frame: &mut RenderFrame<'_>) -> Result<(), RenderError> {
        self.check_usable()?;
        self.recording = Recording::default();
        for (_, group) in frame.groups.iter() {
            let set = &group.instructions;
            let elements = (0..set.element_count() as u32).filter_map(|index| set.element(index));
            for texture in elements.filter_map(|element| element.texture) {
                self.upload_texture(texture, frame.textures)?;
            }
        }
        Ok(())
    }

    /// Returns an image filled with the clear color.
    fn capture(
        &mut self,
        frame: &mut RenderFrame<'_>,
        options: &CaptureOptions,
    ) -> LocalFuture<'static, Result<CapturedImage, RenderError>> {
        let result = self.capture_now(frame, options);
        let condition = Rc::downgrade(&self.condition);
        Box::pin(async move {
            let image = result?;
            let condition = condition.upgrade().ok_or(RenderError::Destroyed)?;
            condition.borrow().check()?;
            Ok(image)
        })
    }

    fn destroy(&mut self) {
        self.condition.borrow_mut().destroyed = true;
        self.groups = Copies::default();
        self.caches = Copies::default();
        self.textures = Copies::default();
        self.recording = Recording::default();
    }
}

impl RecordingRenderer {
    fn capture_now(
        &mut self,
        frame: &mut RenderFrame<'_>,
        options: &CaptureOptions,
    ) -> Result<CapturedImage, RenderError> {
        self.check_usable()?;
        let CaptureOptions {
            width,
            height,
            clear,
            transform,
            timeout,
            ..
        } = *options;
        let limit = self.info.max_texture_size;
        if !(1..=limit).contains(&width) || !(1..=limit).contains(&height) {
            return Err(RenderError::Size { width, height });
        }
        if timeout == Duration::ZERO {
            return Err(RenderError::Timeout(timeout));
        }
        let options = RenderOptions {
            transform,
            ..RenderOptions::default()
        };
        self.render(frame, &options)?;
        let pixel = match clear.map(|value| (value * 255.0).round() as u8) {
            [_, _, _, 0] => [0; 4],
            pixel => pixel,
        };
        Ok(CapturedImage {
            width,
            height,
            pixels: pixel.repeat(width as usize * height as usize),
        })
    }
}

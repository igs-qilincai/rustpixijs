use std::any::Any;
use std::cell::Cell;
use std::error::Error;
use std::ops::{Deref, DerefMut};

use super::instruction::{
    ElementDesc, ElementKey, InstructionSet, InstructionWriter, NodeSlot, Payload, PipeId,
    SectionKind,
};
use super::{
    BlendMode, ChangeNotifier, ChangeQueue, ContractError, Counters, FrameError, FrameErrorKind,
    NodeId, ResourceKey, Resources, TextureId, TextureLibrary, TrackedResources,
};
use crate::bounds::Bounds;
use crate::math::{Matrix, Point};

/// Whether what a view emits is still made up in the same way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Structure {
    /// `update` is enough: only positions, texture coordinates, colors, extra data, textures, payloads or the
    /// points of polygon masks changed.
    Unchanged,
    /// The number, order or keys of the elements changed, their vertex count, indices, blend mode or material,
    /// or anything about sections and children. The whole render group is emitted again.
    Changed,
}

/// What a node draws.
///
/// In every frame, the core calls the views that changed in this order:
///
/// 1. `prepare`, parents before their children
/// 2. `validate`, once transforms, alpha and blend modes of all nodes are known
/// 3. `emit` for every view of a render group if the structure of one of them changed, otherwise `update` for
///    those that ran `validate`
///
/// A view counts as changed when someone accessed it mutably, when a [`ChangeNotifier`] was triggered, when the
/// node got or lost a child, or when something changed that it has read from a context in `prepare` or `validate`. Reading is subscribing: a
/// view that reads the resolution runs again when that changes. The subscription lasts until the node leaves
/// the scene. A change of something that was read only in `validate` does not cause a `prepare`.
///
/// Moving, tinting or fading a node does not involve its view, unless it has read the value concerned.
pub trait View: Any {
    /// Computes whatever the bounds depend on, and places children.
    ///
    /// It may run several times in a frame, or outside of one when someone asks for the bounds. It must not
    /// advance time.
    fn prepare(&mut self, _ctx: &mut PrepareContext<'_>) {}

    /// Bounds in local coordinates, without children, as of the last `prepare`.
    fn bounds(&self) -> Bounds;

    /// Whether a point in local coordinates hits the view, as of the last `prepare`.
    fn contains_point(&self, point: Point) -> bool {
        self.bounds().contains_point(point.x, point.y)
    }

    /// Computes what will be drawn, so that `emit` and `update` only have to hand it over.
    ///
    /// It may run several times before the next `emit` or `update`. The core remembers a reported change
    /// until it has called `emit`, so every call only compares with the one before.
    fn validate(&mut self, ctx: &mut ValidateContext<'_>) -> Structure;

    /// Describes everything the view draws. Also called without a change of this view.
    fn emit(&self, ctx: &mut EmitContext<'_>);

    /// Describes again what changed since the last `emit` or `update`, under the same keys.
    fn update(&self, ctx: &mut UpdateContext<'_>);

    /// The node left the scene or is about to be deleted. Time to release data in shared resources and to
    /// unsubscribe from shared content.
    ///
    /// Only called if `prepare` ran since the last time. If the node returns, everything starts over with
    /// `prepare`.
    fn removed(&mut self, _ctx: &mut RemoveContext<'_>) {}

    /// What the node is called until it gets a label of its own, which is the name of the class in PixiJS. `None` leaves it
    /// without one, like a container.
    fn default_label(&self) -> Option<&'static str> {
        None
    }

    /// Whether the node is meant to have children. As in PixiJS, any other can have them, too: they are drawn after the
    /// view, and the scene logs a warning once.
    fn accepts_children(&self) -> bool {
        false
    }

    /// Whether children are an error, such as for particle containers, which only draw particles. The answer must not
    /// change.
    fn refuses_children(&self) -> bool {
        false
    }
}

/// What the core lends to the views during a frame.
pub(crate) struct ViewServices<'a> {
    pub textures: &'a mut TextureLibrary,
    pub resources: &'a Resources,
    pub queue: &'a ChangeQueue,
    pub counters: &'a mut Counters,
    pub errors: &'a mut Vec<FrameError>,
    pub resolution: f32,
}

/// What a view has read from its contexts.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct ViewInputs {
    pub resources: Vec<ResourceKey>,
    /// Textures whose size it depends on.
    pub textures: Vec<TextureId>,
    pub resolution: bool,
    pub world_transform: bool,
    pub alpha: bool,
    pub blend: bool,
}

/// What `prepare` and `validate` have in common.
pub struct ViewContext<'a> {
    node: NodeId,
    services: ViewServices<'a>,
    tracked: TrackedResources<'a>,
    world_transform: &'a dyn Fn() -> Matrix,
    resolution_read: Cell<bool>,
    world_transform_read: Cell<bool>,
}

impl<'a> ViewContext<'a> {
    fn new(
        node: NodeId,
        services: ViewServices<'a>,
        world_transform: &'a dyn Fn() -> Matrix,
    ) -> Self {
        services.textures.track();
        Self {
            node,
            tracked: TrackedResources::new(services.resources),
            services,
            world_transform,
            resolution_read: Cell::new(false),
            world_transform_read: Cell::new(false),
        }
    }

    /// Adds what was read.
    fn finish(self, inputs: &mut ViewInputs) {
        for key in self.tracked.into_used() {
            if !inputs.resources.contains(&key) {
                inputs.resources.push(key);
            }
        }
        self.services.textures.finish_tracking(&mut inputs.textures);
        inputs.resolution |= self.resolution_read.get();
        inputs.world_transform |= self.world_transform_read.get();
    }

    pub const fn node(&self) -> NodeId {
        self.node
    }

    /// Looking at a texture makes the view run whenever its size changes, or when it is destroyed. New pixels
    /// are no reason to run, the renderer uploads them by itself.
    pub fn textures(&mut self) -> &mut TextureLibrary {
        self.services.textures
    }

    /// The shared resources. What they lend is independent of the context, so several of them and the texture
    /// library can be used mutably at the same time.
    pub const fn resources(&self) -> &TrackedResources<'a> {
        &self.tracked
    }

    /// Pixels per logical unit of the target. Bounds should not depend on it.
    pub fn resolution(&self) -> f32 {
        self.resolution_read.set(true);
        self.services.resolution
    }

    /// The current transform from local coordinates to those of the target. Reading it makes the view run
    /// whenever the node or one of its parents moves.
    pub fn world_transform(&self) -> Matrix {
        self.world_transform_read.set(true);
        (self.world_transform)()
    }

    /// For subscribing to shared content that is not a resource. Keep it to unsubscribe in `removed`.
    pub fn notifier(&self) -> ChangeNotifier {
        self.services.queue.notifier(self.node)
    }

    /// Count expensive work here. It ends up in the statistics of the renderer.
    pub const fn counters(&mut self) -> &mut Counters {
        self.services.counters
    }

    /// Reports a problem to the application. The frame goes on.
    pub fn report(&mut self, error: impl Into<Box<dyn Error>>) {
        self.services.errors.push(FrameError {
            node: Some(self.node),
            kind: FrameErrorKind::View(error.into()),
        });
    }
}

/// Where a view puts one of its children. The own transform, tint and alpha of the child apply on top of it, and the
/// child is only visible if both agree.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    /// From the coordinates around the child to those of the view.
    pub transform: Matrix,
    /// Multiplies the tint of the child, white by default.
    pub tint: [u8; 3],
    pub alpha: f32,
    pub visible: bool,
}

impl Default for Placement {
    fn default() -> Self {
        Self {
            transform: Matrix::IDENTITY,
            tint: [255; 3],
            alpha: 1.0,
            visible: true,
        }
    }
}

/// The context of [`View::prepare`].
pub struct PrepareContext<'a> {
    view: ViewContext<'a>,
    children: &'a [NodeId],
    is_child: &'a dyn Fn(NodeId) -> bool,
    placements: Vec<(NodeId, Placement)>,
}

impl<'a> PrepareContext<'a> {
    pub(crate) fn new(
        node: NodeId,
        services: ViewServices<'a>,
        world_transform: &'a dyn Fn() -> Matrix,
        children: &'a [NodeId],
        is_child: &'a dyn Fn(NodeId) -> bool,
    ) -> Self {
        Self {
            view: ViewContext::new(node, services, world_transform),
            children,
            is_child,
            placements: Vec::new(),
        }
    }

    pub(crate) fn finish(self, inputs: &mut ViewInputs) -> Vec<(NodeId, Placement)> {
        self.view.finish(inputs);
        self.placements
    }

    /// The view runs again whenever a child is added or removed.
    pub const fn children(&self) -> &'a [NodeId] {
        self.children
    }

    /// Places a direct child until this is called again or the child gets another parent. It does not count
    /// in a frame that has the child as its root.
    pub fn place_child(
        &mut self,
        child: NodeId,
        placement: Placement,
    ) -> Result<(), ContractError> {
        if !(self.is_child)(child) {
            return Err(ContractError::NotAChild(child));
        }
        self.placements.push((child, placement));
        Ok(())
    }
}

impl<'a> Deref for PrepareContext<'a> {
    type Target = ViewContext<'a>;

    fn deref(&self) -> &Self::Target {
        &self.view
    }
}

impl DerefMut for PrepareContext<'_> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.view
    }
}

/// The context of [`View::validate`].
pub struct ValidateContext<'a> {
    view: ViewContext<'a>,
    alpha: f32,
    blend: BlendMode,
    alpha_read: Cell<bool>,
    blend_read: Cell<bool>,
}

impl<'a> ValidateContext<'a> {
    pub(crate) fn new(
        node: NodeId,
        services: ViewServices<'a>,
        world_transform: &'a dyn Fn() -> Matrix,
        alpha: f32,
        blend: BlendMode,
    ) -> Self {
        Self {
            view: ViewContext::new(node, services, world_transform),
            alpha,
            blend,
            alpha_read: Cell::new(false),
            blend_read: Cell::new(false),
        }
    }

    pub(crate) fn finish(self, inputs: &mut ViewInputs) {
        inputs.alpha |= self.alpha_read.get();
        inputs.blend |= self.blend_read.get();
        self.view.finish(inputs);
    }

    /// The alpha with which the elements will be drawn, including all parents. Below 1, overlapping elements
    /// show through each other unless they are in an isolated section.
    pub fn alpha(&self) -> f32 {
        self.alpha_read.set(true);
        self.alpha
    }

    /// The blend mode with which elements will be drawn that inherit it. Never [`BlendMode::Inherit`].
    pub fn blend(&self) -> BlendMode {
        self.blend_read.set(true);
        self.blend
    }
}

impl<'a> Deref for ValidateContext<'a> {
    type Target = ViewContext<'a>;

    fn deref(&self) -> &Self::Target {
        &self.view
    }
}

impl DerefMut for ValidateContext<'_> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.view
    }
}

/// Emits children for a view.
pub(crate) trait ChildEmitter {
    fn emit_child(
        &mut self,
        writer: &mut InstructionWriter,
        parent: NodeId,
        child: NodeId,
    ) -> Result<(), ContractError>;
}

/// The context of [`View::emit`].
///
/// Whatever breaks a rule is left out and reported in the frame report.
pub struct EmitContext<'a> {
    node: NodeId,
    slot: NodeSlot,
    writer: &'a mut InstructionWriter,
    children: &'a mut dyn ChildEmitter,
}

impl<'a> EmitContext<'a> {
    pub(crate) fn new(
        node: NodeId,
        slot: NodeSlot,
        writer: &'a mut InstructionWriter,
        children: &'a mut dyn ChildEmitter,
    ) -> Self {
        Self {
            node,
            slot,
            writer,
            children,
        }
    }

    pub const fn node(&self) -> NodeId {
        self.node
    }

    pub fn element(&mut self, desc: &ElementDesc<'_>) {
        let result = self.writer.element(desc);
        self.check(result);
    }

    /// Lets a pipe draw that was registered with the renderer.
    pub fn custom(&mut self, key: ElementKey, pipe: PipeId, blend: BlendMode, payload: Payload) {
        let result = self.writer.custom(key, pipe, blend, payload);
        self.check(result);
    }

    /// Inserts a direct child with everything below it. Hidden children are skipped. Children that are not
    /// inserted follow after the view.
    pub fn child(&mut self, child: NodeId) {
        let result = if self.writer.is_isolated() {
            Err(ContractError::ChildInIsolation(child))
        } else {
            self.children.emit_child(self.writer, self.node, child)
        };
        self.check(result);
    }

    /// Shows what follows only inside of a simple polygon, until [`EmitContext::end_section`].
    pub fn begin_polygon_mask(&mut self, key: ElementKey, points: &[Point]) {
        self.begin(SectionKind::PolygonMask {
            key,
            points: points.to_vec(),
        });
    }

    /// Composites what follows on its own, until [`EmitContext::end_section`]. The elements are drawn as if
    /// the alpha of the node was 1 and its blend mode normal. The result is drawn with the alpha of the node
    /// and `blend`.
    pub fn begin_isolated(&mut self, blend: BlendMode) {
        self.begin(SectionKind::Isolated { blend });
    }

    pub fn end_section(&mut self) {
        let result = self.writer.end_section();
        self.check(result);
    }

    fn begin(&mut self, kind: SectionKind) {
        let result = self.writer.begin_section(kind).map(drop);
        self.check(result);
    }

    fn check(&mut self, result: Result<(), ContractError>) {
        if let Err(error) = result {
            self.writer.report(self.slot, error);
        }
    }
}

/// The context of [`View::update`].
///
/// If something does not fit what was emitted, it is reported and the render group is emitted again in the
/// same frame.
pub struct UpdateContext<'a> {
    node: NodeId,
    slot: NodeSlot,
    set: &'a mut InstructionSet,
    failed: Vec<ContractError>,
}

impl<'a> UpdateContext<'a> {
    pub(crate) const fn new(node: NodeId, slot: NodeSlot, set: &'a mut InstructionSet) -> Self {
        Self {
            node,
            slot,
            set,
            failed: Vec::new(),
        }
    }

    pub(crate) fn finish(self) -> Vec<ContractError> {
        self.failed
    }

    pub const fn node(&self) -> NodeId {
        self.node
    }

    /// Replaces an element. Elements that did not change can be left out. The order does not matter, but the one
    /// of `emit` is the fastest.
    pub fn element(&mut self, desc: &ElementDesc<'_>) {
        let result = self.set.update_element(self.slot, desc);
        self.failed.extend(result.err());
    }

    pub fn custom(&mut self, key: ElementKey, payload: Payload) {
        let result = self.set.update_custom(self.slot, key, payload);
        self.failed.extend(result.err());
    }

    pub fn polygon_mask(&mut self, key: ElementKey, points: &[Point]) {
        let result = self.set.update_polygon(self.slot, key, points);
        self.failed.extend(result.err());
    }
}

/// The context of [`View::removed`].
pub struct RemoveContext<'a> {
    node: NodeId,
    pub textures: &'a mut TextureLibrary,
    pub resources: &'a Resources,
    queue: &'a ChangeQueue,
}

impl<'a> RemoveContext<'a> {
    pub(crate) const fn new(
        node: NodeId,
        textures: &'a mut TextureLibrary,
        resources: &'a Resources,
        queue: &'a ChangeQueue,
    ) -> Self {
        Self {
            node,
            textures,
            resources,
            queue,
        }
    }

    pub const fn node(&self) -> NodeId {
        self.node
    }

    /// Equal to the one from `prepare`, for unsubscribing.
    pub fn notifier(&self) -> ChangeNotifier {
        self.queue.notifier(self.node)
    }
}

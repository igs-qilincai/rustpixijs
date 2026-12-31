//! Scene graph with retained rendering.
//!
//! This is the smallest implementation that fulfills the contracts in [`crate::interface`]: it walks the whole
//! tree in every frame. Render layers and hit testing are still missing.

mod emit;
mod frame;
mod layer;
mod sprite;

use std::any::Any;
use std::collections::HashSet;

use slotmap::SlotMap;

pub use layer::RenderLayer;
pub use sprite::Sprite;

use crate::bounds::Bounds;
use crate::interface::{
    BlendMode, CacheOptions, ChangeQueue, Effects, FrameReport, Mask, NodeId, NodeKind, NodeSlot,
    OnRender, Placement, RemoveContext, RenderGroup, RenderGroupId, RenderGroups, ResourceKey,
    ResourceVersion, Resources, Revision, SceneError, TextureLibrary, View, ViewInputs,
};
use crate::math::{Matrix, Point};
use frame::CurrentFrame;

/// The callback of a node. It is taken out while it runs.
#[derive(Default)]
enum Callback {
    #[default]
    None,
    Set(OnRender),
    Running,
}

/// What the core knows about the view of a node.
#[derive(Default)]
struct ViewState {
    prepared: bool,
    validated: bool,
    /// Whether the instructions show what `validate` computed. Only `emit` and `update` set it.
    written: bool,
    /// Whether `removed` has something to release.
    in_use: bool,
    prepare_inputs: ViewInputs,
    validate_inputs: ViewInputs,
    prepared_with: Values,
    validated_with: Values,
    slots: Vec<(RenderGroupId, NodeSlot)>,
}

/// What a view may have read.
#[derive(Clone, Copy, PartialEq)]
struct Values {
    resolution: f32,
    world_transform: Matrix,
    alpha: f32,
    blend: BlendMode,
}

impl Default for Values {
    fn default() -> Self {
        Self {
            resolution: 1.0,
            world_transform: Matrix::IDENTITY,
            alpha: 1.0,
            blend: BlendMode::Normal,
        }
    }
}

impl Values {
    fn differ_in(&self, other: &Self, inputs: &ViewInputs) -> bool {
        inputs.resolution && self.resolution != other.resolution
            || inputs.world_transform && self.world_transform != other.world_transform
            || inputs.alpha && self.alpha != other.alpha
            || inputs.blend && self.blend != other.blend
    }
}

/// What a node passes on to its children.
#[derive(Clone, Copy)]
struct Inherited {
    world_transform: Matrix,
    /// Relative to the closest cached group or the root, see [`RenderGroup::transform`].
    surface_transform: Matrix,
    /// Relative to the render group.
    transform: Matrix,
    tint: [u8; 3],
    alpha: f32,
    /// Including what the render group inherits.
    total_tint: [u8; 3],
    total_alpha: f32,
    blend: BlendMode,
}

impl Default for Inherited {
    fn default() -> Self {
        Self {
            world_transform: Matrix::IDENTITY,
            surface_transform: Matrix::IDENTITY,
            transform: Matrix::IDENTITY,
            tint: [255; 3],
            alpha: 1.0,
            total_tint: [255; 3],
            total_alpha: 1.0,
            blend: BlendMode::Normal,
        }
    }
}

struct Node {
    kind: NodeKind,
    parent: Option<NodeId>,
    children: Vec<NodeId>,
    transform: Matrix,
    alpha: f32,
    tint: [u8; 3],
    blend: BlendMode,
    visible: bool,
    round_pixels: bool,
    effects: Effects,
    /// The nodes that use this one as their mask.
    masked: HashSet<NodeId>,
    /// Whether the instructions were written while its own mask took part in the frame.
    has_mask: bool,
    /// When it last took part in a frame.
    shown_in: Option<Revision>,
    on_render: Callback,
    /// Set by the view of the parent.
    placement: Placement,
    group: Option<RenderGroupId>,
    inherited: Inherited,
    view: ViewState,
}

impl Node {
    fn new(kind: NodeKind) -> Self {
        Self {
            kind,
            parent: None,
            children: Vec::new(),
            transform: Matrix::IDENTITY,
            alpha: 1.0,
            tint: [255; 3],
            blend: BlendMode::Inherit,
            visible: true,
            round_pixels: false,
            effects: Effects::default(),
            masked: HashSet::new(),
            has_mask: false,
            shown_in: None,
            on_render: Callback::None,
            placement: Placement::default(),
            group: None,
            inherited: Inherited::default(),
            view: ViewState::default(),
        }
    }

    const fn is_shown(&self) -> bool {
        self.visible && self.placement.visible
    }

    fn local_transform(&self) -> Matrix {
        let mut transform = self.placement.transform;
        transform.append(&self.transform);
        transform
    }
}

/// All nodes with the resources they share.
pub struct Scene {
    pub textures: TextureLibrary,
    pub resources: Resources,
    nodes: SlotMap<NodeId, Node>,
    groups: RenderGroups,
    /// Groups that have to be emitted again.
    outdated: HashSet<RenderGroupId>,
    queue: ChangeQueue,
    /// The version of every resource that views used, as of the last look for changes.
    versions: Vec<(ResourceKey, Option<ResourceVersion>)>,
    layouts: Revision,
    resolution: f32,
    /// Changes with every frame and query.
    current: Revision,
    frame: Option<CurrentFrame>,
    /// What queries between frames had to report. The next frame passes it on.
    pending: FrameReport,
}

impl Default for Scene {
    fn default() -> Self {
        let textures = TextureLibrary::default();
        Self {
            layouts: textures.layout_revision(),
            textures,
            resources: Resources::default(),
            nodes: SlotMap::with_key(),
            groups: RenderGroups::default(),
            outdated: HashSet::new(),
            queue: ChangeQueue::default(),
            versions: Vec::new(),
            resolution: 1.0,
            current: Revision::next(),
            frame: None,
            pending: FrameReport::default(),
        }
    }
}

/// Tree.
impl Scene {
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a node without a parent.
    pub fn create(&mut self, kind: impl Into<NodeKind>) -> NodeId {
        self.nodes.insert(Node::new(kind.into()))
    }

    pub fn create_view(&mut self, view: impl View) -> NodeId {
        self.create(NodeKind::Custom(Box::new(view)))
    }

    pub fn contains(&self, node: NodeId) -> bool {
        self.nodes.contains_key(node)
    }

    pub fn parent(&self, node: NodeId) -> Option<NodeId> {
        self.nodes.get(node)?.parent
    }

    pub fn children(&self, node: NodeId) -> &[NodeId] {
        self.nodes.get(node).map_or(&[], |node| &node.children)
    }

    /// Adds a node on top of the other children. A node that has a parent already changes to the new one
    /// without leaving the scene. Nothing can become a part of itself, not even through a mask.
    pub fn add_child(&mut self, parent: NodeId, child: NodeId) -> Result<(), SceneError> {
        self.node(child)?;
        if !self.node(parent)?.kind.accepts_children() {
            return Err(SceneError::NoChildrenAllowed(parent));
        }
        if self.is_part_of(parent, child) {
            return Err(SceneError::Cycle(child));
        }
        self.unlink(child);
        let entry = self.node_mut(parent)?;
        entry.children.push(child);
        entry.view.prepared = false;
        self.node_mut(child)?.parent = Some(parent);
        self.structure_changed(child);
        Ok(())
    }

    /// Removes a node from its parent. It stays usable.
    pub fn detach(&mut self, node: NodeId) -> Result<(), SceneError> {
        if self.node(node)?.parent.is_some() {
            self.unlink(node);
            self.notify_removed(node);
        }
        Ok(())
    }

    /// Deletes a node with everything below it.
    pub fn destroy(&mut self, node: NodeId) -> Result<(), SceneError> {
        self.node(node)?;
        self.unlink(node);
        self.notify_removed(node);
        for id in self.subtree(node) {
            let Some(node) = self.nodes.remove(id) else {
                continue;
            };
            self.release_mask(id, node.effects.mask);
            for user in node.masked {
                self.structure_changed(user);
            }
            if let Some(group) = node.group {
                self.remove_group(group);
            }
        }
        Ok(())
    }

    fn unlink(&mut self, node: NodeId) {
        self.structure_changed(node);
        let Some(entry) = self.nodes.get_mut(node) else {
            return;
        };
        entry.placement = Placement::default();
        if let Some(parent) = entry.parent.take()
            && let Some(parent) = self.nodes.get_mut(parent)
        {
            parent.children.retain(|child| *child != node);
            parent.view.prepared = false;
        }
    }

    /// Without another user, the mask is drawn like any other node.
    fn release_mask(&mut self, user: NodeId, mask: Option<Mask>) {
        if let Some(mask) = mask
            && let Some(entry) = self.nodes.get_mut(mask.node)
        {
            entry.masked.remove(&user);
            self.structure_changed(mask.node);
        }
    }

    fn notify_removed(&mut self, node: NodeId) {
        for id in self.subtree(node) {
            let Some(node) = self.nodes.get_mut(id) else {
                continue;
            };
            if node.view.in_use
                && let Some(view) = node.kind.view_mut()
            {
                view.removed(&mut RemoveContext::new(
                    id,
                    &mut self.textures,
                    &self.resources,
                    &self.queue,
                ));
            }
            // Its view starts over, even if the instructions around it stay.
            let state = std::mem::take(&mut node.view);
            self.outdated
                .extend(state.slots.into_iter().map(|(group, _)| group));
        }
    }

    /// The node and everything below it, parents first.
    fn subtree(&self, node: NodeId) -> Vec<NodeId> {
        let mut found = Vec::new();
        let mut stack = vec![node];
        while let Some(id) = stack.pop() {
            found.push(id);
            stack.extend(self.children(id).iter().rev());
        }
        found
    }

    fn is_inside(&self, node: NodeId, ancestor: NodeId) -> bool {
        std::iter::successors(Some(node), |node| self.parent(*node)).any(|node| node == ancestor)
    }

    /// Whether `whole` cannot be drawn without `part`, which is somewhere below it or in one of the masks.
    fn is_part_of(&self, part: NodeId, whole: NodeId) -> bool {
        let mut masks = HashSet::new();
        let mut users = Vec::new();
        // Goes upwards, because a node has only one parent.
        let mut next = Some(part);
        while let Some(id) = next.or_else(|| users.pop()) {
            if id == whole {
                return true;
            }
            let node = self.nodes.get(id);
            if let Some(node) = node.filter(|node| !node.masked.is_empty())
                && masks.insert(id)
            {
                users.extend(&node.masked);
            }
            next = node.and_then(|node| node.parent);
        }
        false
    }

    fn node(&self, node: NodeId) -> Result<&Node, SceneError> {
        self.nodes.get(node).ok_or(SceneError::UnknownNode(node))
    }

    fn node_mut(&mut self, node: NodeId) -> Result<&mut Node, SceneError> {
        self.nodes
            .get_mut(node)
            .ok_or(SceneError::UnknownNode(node))
    }
}

/// Properties of nodes.
impl Scene {
    pub fn set_transform(&mut self, node: NodeId, transform: Matrix) -> Result<(), SceneError> {
        self.node_mut(node)?.transform = transform;
        Ok(())
    }

    pub fn set_alpha(&mut self, node: NodeId, alpha: f32) -> Result<(), SceneError> {
        self.node_mut(node)?.alpha = alpha;
        Ok(())
    }

    pub fn set_tint(&mut self, node: NodeId, tint: [u8; 3]) -> Result<(), SceneError> {
        self.node_mut(node)?.tint = tint;
        Ok(())
    }

    pub fn set_round_pixels(&mut self, node: NodeId, round: bool) -> Result<(), SceneError> {
        self.node_mut(node)?.round_pixels = round;
        Ok(())
    }

    pub fn set_visible(&mut self, node: NodeId, visible: bool) -> Result<(), SceneError> {
        if self.node(node)?.visible != visible {
            self.node_mut(node)?.visible = visible;
            self.structure_changed(node);
        }
        Ok(())
    }

    pub fn set_blend(&mut self, node: NodeId, blend: BlendMode) -> Result<(), SceneError> {
        self.node_mut(node)?.blend = blend;
        Ok(())
    }

    pub fn set_mask(&mut self, node: NodeId, mask: Option<Mask>) -> Result<(), SceneError> {
        self.node(node)?;
        if let Some(mask) = &mask {
            self.node(mask.node)?;
            if self.is_part_of(node, mask.node) {
                return Err(SceneError::Cycle(mask.node));
            }
        }
        self.structure_changed(node);
        let old = std::mem::replace(&mut self.node_mut(node)?.effects.mask, mask);
        self.release_mask(node, old);
        if let Some(mask) = mask {
            self.node_mut(mask.node)?.masked.insert(node);
            self.structure_changed(mask.node);
        }
        Ok(())
    }

    /// Replaces the filters, the filter area and the color mask, but not the mask.
    pub fn set_effects(&mut self, node: NodeId, effects: Effects) -> Result<(), SceneError> {
        let current = &mut self.node_mut(node)?.effects;
        let sections = |effects: &Effects| (effects.has_filters(), effects.color_mask);
        let changed = sections(current) != sections(&effects);
        *current = Effects {
            mask: current.mask,
            ..effects
        };
        if changed {
            self.structure_changed(node);
        }
        Ok(())
    }

    pub fn set_on_render(
        &mut self,
        node: NodeId,
        callback: Option<OnRender>,
    ) -> Result<(), SceneError> {
        self.node_mut(node)?.on_render = callback.map_or(Callback::None, Callback::Set);
        Ok(())
    }

    /// Gives a node its own instructions, or merges them with those of the parent.
    pub fn set_render_group(&mut self, node: NodeId, enabled: bool) -> Result<(), SceneError> {
        let current = self.node(node)?.group;
        if current.is_some() == enabled {
            return Ok(());
        }
        match current {
            Some(group) => {
                self.remove_group(group);
                self.node_mut(node)?.group = None;
            }
            None => {
                let group = self.groups.insert(RenderGroup::default());
                self.node_mut(node)?.group = Some(group);
            }
        }
        self.structure_changed(node);
        Ok(())
    }

    /// Lets the renderer draw the node with everything below it from a texture, or ends that together with
    /// the render group. Every call with options asks for a new texture, whatever their revision is.
    pub fn set_cache(
        &mut self,
        node: NodeId,
        options: Option<CacheOptions>,
    ) -> Result<(), SceneError> {
        self.set_render_group(node, options.is_some())?;
        if let Some(group) = self.group_mut(node) {
            group.cache = options.map(|options| CacheOptions {
                revision: Revision::next(),
                ..options
            });
        }
        Ok(())
    }

    /// Asks for new textures of a cached node and of all cached nodes around it, because they do not follow
    /// their content. Does nothing for nodes without a render group.
    pub fn update_cache(&mut self, node: NodeId) -> Result<(), SceneError> {
        if self.node(node)?.group.is_none() {
            return Ok(());
        }
        let revision = Revision::next();
        let mut next = Some(node);
        while let Some(id) = next {
            if let Some(cache) = self.group_mut(id).and_then(|group| group.cache.as_mut()) {
                cache.revision = revision;
            }
            next = self.parent(id);
        }
        Ok(())
    }

    pub fn render_group(&self, node: NodeId) -> Option<RenderGroupId> {
        self.nodes.get(node)?.group
    }

    pub const fn render_groups(&self) -> &RenderGroups {
        &self.groups
    }

    fn remove_group(&mut self, id: RenderGroupId) {
        self.outdated.remove(&id);
        let Some(group) = self.groups.remove(id) else {
            return;
        };
        for state in group.instructions.nodes() {
            if let Some(node) = self.nodes.get_mut(state.node) {
                node.view.slots.retain(|(group, _)| *group != id);
            }
        }
    }

    fn group_mut(&mut self, node: NodeId) -> Option<&mut RenderGroup> {
        self.groups.get_mut(self.nodes.get(node)?.group?)
    }

    /// Marks the render groups that contain instructions of the node, or will contain them.
    fn structure_changed(&mut self, node: NodeId) {
        let mut masks = HashSet::new();
        let mut users = Vec::new();
        let mut next = Some(node);
        while let Some(id) = next.or_else(|| users.pop()) {
            next = None;
            let Some(entry) = self.nodes.get(id) else {
                continue;
            };
            // A mask is drawn wherever it is used.
            if !entry.masked.is_empty() && masks.insert(id) {
                users.extend(&entry.masked);
            }
            next = entry.parent;
            if let Some(group) = entry.group {
                self.outdated.insert(group);
                // What changes inside of a group does not concern those around it.
                next = next.filter(|_| id == node);
            }
        }
    }
}

/// Views.
impl Scene {
    /// The view of a node, if it has this type.
    pub fn view<T: View>(&self, node: NodeId) -> Option<&T> {
        let view: &dyn Any = self.nodes.get(node)?.kind.view()?;
        view.downcast_ref()
    }

    /// The view of a node, if it has this type. It runs again in the next frame.
    pub fn view_mut<T: View>(&mut self, node: NodeId) -> Option<&mut T> {
        let node = self.nodes.get_mut(node)?;
        let view: &mut dyn Any = node.kind.view_mut()?;
        let view = view.downcast_mut()?;
        node.view.prepared = false;
        Some(view)
    }

    /// Makes the view of a node run again in the next frame.
    pub fn mark_changed(&mut self, node: NodeId) -> Result<(), SceneError> {
        self.node_mut(node)?.view.prepared = false;
        Ok(())
    }

    /// Bounds of a node with everything below it, in its local coordinates.
    ///
    /// Views that changed are prepared before. What they report is part of the next [`FrameReport`].
    pub fn local_bounds(&mut self, node: NodeId) -> Result<Bounds, SceneError> {
        self.prepare_query(node)?;
        Ok(self.content_bounds(node, Matrix::IDENTITY))
    }

    /// Whether the view of a node contains a point in local coordinates. Views that changed are prepared
    /// before, as for [`Scene::local_bounds`].
    pub fn view_contains(&mut self, node: NodeId, point: Point) -> Result<bool, SceneError> {
        self.prepare_query(node)?;
        let view = self.node(node)?.kind.view();
        Ok(view.is_some_and(|view| view.contains_point(point)))
    }

    fn content_bounds(&self, node: NodeId, transform: Matrix) -> Bounds {
        let mut bounds = Bounds::default();
        let mut stack = vec![(node, transform)];
        while let Some((id, transform)) = stack.pop() {
            let Some(node) = self.nodes.get(id) else {
                continue;
            };
            if let Some(view) = node.kind.view() {
                let own = view.bounds();
                if !own.is_empty() {
                    bounds.add_bounds(&own, Some(&transform));
                }
            }
            for &child in &node.children {
                if let Some(node) = self.nodes.get(child).filter(|node| node.is_shown()) {
                    let mut transform = transform;
                    transform.append(&node.local_transform());
                    stack.push((child, transform));
                }
            }
        }
        bounds
    }

    /// From the local coordinates of a node to those around `top`, or around its topmost parent. The view
    /// around `top` has no say.
    fn world_transform(nodes: &SlotMap<NodeId, Node>, node: NodeId, top: Option<NodeId>) -> Matrix {
        let mut transform = Matrix::IDENTITY;
        let mut next = Some(node);
        while let Some(id) = next
            && let Some(node) = nodes.get(id)
        {
            let is_top = Some(id) == top;
            transform.prepend(&if is_top {
                node.transform
            } else {
                node.local_transform()
            });
            next = node.parent.filter(|_| !is_top);
        }
        transform
    }
}

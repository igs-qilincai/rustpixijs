use std::rc::{Rc, Weak};

use slotmap::SlotMap;

use super::{BlendMode, ContentId, InstructionSet, RenderGroupId, Revision, ScaleMode};
use crate::bounds::Bounds;
use crate::math::Matrix;

/// Lets the renderer keep a render group as a texture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CacheOptions {
    /// Pixels per logical unit. `None` takes the one of the target.
    pub resolution: Option<f32>,
    /// `None` takes the setting of the renderer.
    pub antialias: Option<bool>,
    pub scale_mode: ScaleMode,
    /// Changes when the application asks for a new texture. As in PixiJS, the texture is only drawn again when
    /// these options or the resolution changed, when there is none yet, or after the device was lost. Changes
    /// of the content alone do not count. Until then the renderer keeps the bounds with which it was drawn.
    /// The scene also renews the revision of all cached groups around it.
    pub revision: Revision,
}

impl Default for CacheOptions {
    fn default() -> Self {
        Self {
            resolution: None,
            antialias: None,
            scale_mode: ScaleMode::Linear,
            revision: Revision::next(),
        }
    }
}

/// A part of the scene with its own instructions. Moving, tinting or fading it as a whole changes none of them.
#[derive(Clone, Debug)]
pub struct RenderGroup {
    pub instructions: InstructionSet,
    /// From the coordinates of the group to those of the closest cached group around it, or else of the root.
    /// The transform of the root itself leads to the target, unless
    /// [`RenderOptions::transform`](super::RenderOptions::transform) replaces it.
    pub transform: Matrix,
    /// Applies to all elements, including what the group inherits.
    pub tint: [u8; 3],
    /// Applies to all elements, or to the texture of a cached group, including what the group inherits.
    pub alpha: f32,
    /// For drawing the texture of a cached group. The elements have their own.
    pub blend: BlendMode,
    pub cache: Option<CacheOptions>,
    /// Box around the content in the coordinates of the group. Only kept up to date for cached groups.
    pub bounds: Bounds,
}

impl Default for RenderGroup {
    fn default() -> Self {
        Self {
            instructions: InstructionSet::default(),
            transform: Matrix::IDENTITY,
            tint: [255; 3],
            alpha: 1.0,
            blend: BlendMode::Normal,
            cache: None,
            bounds: Bounds::default(),
        }
    }
}

/// Tells the owner of some ids apart from all others. Without `Clone`, so that nothing that contains one can be copied
/// together with its number.
#[derive(Debug)]
pub(super) struct Identity(Rc<ContentId>);

impl Default for Identity {
    fn default() -> Self {
        Self(Rc::new(ContentId::next()))
    }
}

impl Identity {
    pub fn id(&self) -> ContentId {
        *self.0
    }

    pub fn watch(&self) -> Weak<ContentId> {
        Rc::downgrade(&self.0)
    }
}

/// The render groups of a scene.
#[derive(Debug, Default)]
pub struct RenderGroups {
    identity: Identity,
    groups: SlotMap<RenderGroupId, RenderGroup>,
}

impl RenderGroups {
    /// Every instance has another one. The ids of its groups mean nothing to others, so renderers have to compare it
    /// before they use what they know about a group.
    pub fn id(&self) -> ContentId {
        self.identity.id()
    }

    /// Lets renderers notice that the instance is gone, and with it all of its groups.
    pub fn watch(&self) -> Weak<ContentId> {
        self.identity.watch()
    }

    pub fn insert(&mut self, group: RenderGroup) -> RenderGroupId {
        self.groups.insert(group)
    }

    pub fn remove(&mut self, id: RenderGroupId) -> Option<RenderGroup> {
        self.groups.remove(id)
    }

    pub fn get(&self, id: RenderGroupId) -> Option<&RenderGroup> {
        self.groups.get(id)
    }

    pub fn get_mut(&mut self, id: RenderGroupId) -> Option<&mut RenderGroup> {
        self.groups.get_mut(id)
    }

    /// Renderers use it to find out which groups they can forget.
    pub fn contains(&self, id: RenderGroupId) -> bool {
        self.groups.contains_key(id)
    }

    pub fn iter(&self) -> impl Iterator<Item = (RenderGroupId, &RenderGroup)> {
        self.groups.iter()
    }

    pub fn iter_mut(&mut self) -> impl Iterator<Item = (RenderGroupId, &mut RenderGroup)> {
        self.groups.iter_mut()
    }

    pub fn len(&self) -> usize {
        self.groups.len()
    }

    pub fn is_empty(&self) -> bool {
        self.groups.is_empty()
    }
}

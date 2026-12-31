use slotmap::SlotMap;

use super::{BlendMode, InstructionSet, RenderGroupId, Revision, ScaleMode};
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

/// The render groups of a scene.
#[derive(Debug, Default)]
pub struct RenderGroups(SlotMap<RenderGroupId, RenderGroup>);

impl RenderGroups {
    pub fn insert(&mut self, group: RenderGroup) -> RenderGroupId {
        self.0.insert(group)
    }

    pub fn remove(&mut self, id: RenderGroupId) -> Option<RenderGroup> {
        self.0.remove(id)
    }

    pub fn get(&self, id: RenderGroupId) -> Option<&RenderGroup> {
        self.0.get(id)
    }

    pub fn get_mut(&mut self, id: RenderGroupId) -> Option<&mut RenderGroup> {
        self.0.get_mut(id)
    }

    /// Renderers use it to find out which groups they can forget.
    pub fn contains(&self, id: RenderGroupId) -> bool {
        self.0.contains_key(id)
    }

    pub fn iter(&self) -> impl Iterator<Item = (RenderGroupId, &RenderGroup)> {
        self.0.iter()
    }

    pub fn iter_mut(&mut self) -> impl Iterator<Item = (RenderGroupId, &mut RenderGroup)> {
        self.0.iter_mut()
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

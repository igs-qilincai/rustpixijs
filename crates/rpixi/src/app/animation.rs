// AnimatedSprite playback follows PixiJS v8.24.0 src/scene/sprite-animated/AnimatedSprite.ts
// (MIT, see THIRD_PARTY_NOTICES.md).

use indexmap::IndexMap;
use rpixi_core::interface::{NodeId, Texture};
use rpixi_core::scene::Scene;

pub use rpixi_core::objects::animated_sprite::{
    AnimatedSprite, AnimatedSpriteOptions, AnimationError, AnimationFrames, FrameObject,
};

use super::Context;
use crate::assets::{AssetError, Assets};

/// Animations registered with the application. Their nodes belong to its scene.
#[derive(Default)]
pub struct Animations {
    sprites: IndexMap<NodeId, AnimatedSprite>,
}

impl Animations {
    /// Registers a sprite created in this application's scene. The node stays where it is.
    pub fn insert(&mut self, sprite: AnimatedSprite) -> NodeId {
        let node = sprite.node();
        self.sprites.insert(node, sprite);
        node
    }

    pub fn get(&self, node: NodeId) -> Option<&AnimatedSprite> {
        self.sprites.get(&node)
    }

    pub fn get_mut(&mut self, node: NodeId) -> Option<&mut AnimatedSprite> {
        self.sprites.get_mut(&node)
    }

    /// Takes back control of a sprite. Use [`AnimatedSprite::destroy`] to remove its node as well.
    pub fn remove(&mut self, node: NodeId) -> Option<AnimatedSprite> {
        self.sprites.shift_remove(&node)
    }

    pub(super) fn update(&mut self, scene: &mut Scene, delta_time: f64) {
        self.sprites.retain(|node, sprite| {
            if sprite.auto_update {
                sprite.update(scene, delta_time);
            }
            scene.contains(*node)
        });
    }
}

impl Context<'_> {
    /// Creates a sprite without a parent and registers its animation at HIGH priority.
    /// Change its playback through [`Services::animations`](super::Services::animations).
    pub fn animated_sprite(
        &mut self,
        frames: AnimationFrames,
        options: AnimatedSpriteOptions,
    ) -> NodeId {
        let sprite = AnimatedSprite::with_options(self.scene, frames, options);
        self.app.animations.insert(sprite)
    }
}

impl Assets {
    /// Looks up cached frames in order, like AnimatedSprite.fromFrames and fromImages.
    /// For a named spritesheet animation, pass its textures directly to [`AnimationFrames::new`].
    pub fn animation_frames(
        &self,
        names: impl IntoIterator<Item = impl AsRef<str>>,
    ) -> Result<AnimationFrames, AssetError> {
        let textures = names
            .into_iter()
            .map(|name| {
                let name = name.as_ref();
                self.get::<Texture>(name)
                    .ok_or_else(|| AssetError::Missing(name.to_owned()))
            })
            .collect::<Result<Vec<_>, _>>()?;
        AnimationFrames::new(textures).map_err(|error| AssetError::Invalid {
            kind: "animation",
            message: error.to_string(),
        })
    }
}

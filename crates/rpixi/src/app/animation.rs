// AnimatedSprite playback follows PixiJS v8.24.0 src/scene/sprite-animated/AnimatedSprite.ts
// (MIT, see THIRD_PARTY_NOTICES.md).

#[cfg(feature = "gif")]
mod gif;
#[cfg(feature = "gif")]
pub use gif::GifSprite;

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
    sprites: IndexMap<NodeId, Playback>,
}

// Both kinds run in registration order within the same HIGH ticker step.
enum Playback {
    Sprite(AnimatedSprite),
    #[cfg(feature = "gif")]
    Gif(Box<GifSprite>),
}

impl Animations {
    /// Registers a sprite created in this application's scene. The node stays where it is.
    pub fn insert(&mut self, sprite: AnimatedSprite) -> NodeId {
        let node = sprite.node();
        self.sprites.insert(node, Playback::Sprite(sprite));
        node
    }

    pub fn get(&self, node: NodeId) -> Option<&AnimatedSprite> {
        match self.sprites.get(&node)? {
            Playback::Sprite(sprite) => Some(sprite),
            #[cfg(feature = "gif")]
            Playback::Gif(_) => None,
        }
    }

    pub fn get_mut(&mut self, node: NodeId) -> Option<&mut AnimatedSprite> {
        match self.sprites.get_mut(&node)? {
            Playback::Sprite(sprite) => Some(sprite),
            #[cfg(feature = "gif")]
            Playback::Gif(_) => None,
        }
    }

    /// Takes back control of a sprite. Use [`AnimatedSprite::destroy`] to remove its node as well.
    pub fn remove(&mut self, node: NodeId) -> Option<AnimatedSprite> {
        self.get(node)?;
        match self.sprites.shift_remove(&node)? {
            Playback::Sprite(sprite) => Some(sprite),
            #[cfg(feature = "gif")]
            Playback::Gif(_) => None,
        }
    }

    pub(super) fn for_prepare(&self, node: NodeId) -> Option<&AnimatedSprite> {
        match self.sprites.get(&node)? {
            Playback::Sprite(sprite) => Some(sprite),
            #[cfg(feature = "gif")]
            Playback::Gif(gif) => gif.animation(),
        }
    }

    pub(super) fn update(&mut self, scene: &mut Scene, delta_time: f64) {
        self.sprites.retain(|node, sprite| {
            match sprite {
                Playback::Sprite(sprite) if sprite.auto_update => sprite.update(scene, delta_time),
                Playback::Sprite(_) => {}
                #[cfg(feature = "gif")]
                Playback::Gif(gif) => {
                    if !gif.attached(scene) {
                        return false;
                    }
                    if gif.options.auto_update {
                        gif.advance(scene, delta_time);
                    }
                }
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

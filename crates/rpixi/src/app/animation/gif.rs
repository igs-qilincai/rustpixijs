// Playback follows PixiJS v8.24.0 src/gif/GifSprite.ts (MIT, see THIRD_PARTY_NOTICES.md).

use std::rc::Rc;

use rpixi_core::interface::{NodeId, SceneError};
use rpixi_core::scene::{Scene, Sprite};

use super::{AnimatedSprite, AnimatedSpriteOptions, AnimationError, Animations, Context, Playback};
use crate::assets::GifSource;

#[derive(Clone, Default)]
struct Callbacks {
    frame: Option<Rc<dyn Fn(usize)>>,
    complete: Option<Rc<dyn Fn()>>,
    repeat: Option<Rc<dyn Fn()>>,
}

/// A sprite playing a shared GIF. Use its regular sprite node for placement and sizing.
/// The timed animation advances on the same clock as [`AnimatedSprite`].
pub struct GifSprite {
    sprite: AnimatedSprite,
    source: Rc<GifSource>,
    callbacks: Callbacks,
    completed: bool,
    rewind: bool,
    /// Settings for playback. `auto_play` controls construction and cloning only.
    pub options: AnimatedSpriteOptions,
}

impl GifSprite {
    /// Starts playing immediately. An unloaded source or one from another scene returns [`AnimationError::Empty`].
    pub fn new(scene: &mut Scene, source: Rc<GifSource>) -> Result<Self, AnimationError> {
        Self::with_options(
            scene,
            source,
            AnimatedSpriteOptions {
                auto_play: true,
                ..Default::default()
            },
        )
    }

    /// Explicit options use [`AnimatedSpriteOptions`], which default to paused.
    pub fn with_options(
        scene: &mut Scene,
        source: Rc<GifSource>,
        options: AnimatedSpriteOptions,
    ) -> Result<Self, AnimationError> {
        if !source.belongs_to(&scene.textures) {
            return Err(AnimationError::Empty);
        }
        let frames = source.frames().ok_or(AnimationError::Empty)?;
        Ok(Self {
            sprite: AnimatedSprite::with_options(scene, frames.clone(), options),
            source,
            callbacks: Callbacks::default(),
            completed: false,
            rewind: false,
            options,
        })
    }

    /// Creates an independent sprite on frame zero with the same source, callbacks and settings.
    /// Both sprites must use the same scene's texture library.
    pub fn clone_in(&self, scene: &mut Scene) -> Result<Self, AnimationError> {
        let mut sprite = Self::with_options(scene, self.source.clone(), self.options)?;
        sprite.callbacks = self.callbacks.clone();
        Ok(sprite)
    }

    pub fn node(&self) -> NodeId {
        self.sprite.node()
    }

    pub fn source(&self) -> &Rc<GifSource> {
        &self.source
    }

    pub fn total_frames(&self) -> usize {
        self.source.total_frames()
    }

    pub fn duration_ms(&self) -> f64 {
        self.source.duration_ms()
    }

    pub fn current_frame(&self) -> usize {
        self.sprite.current_frame()
    }

    /// Fraction of this cycle, including elapsed time within the current frame.
    pub fn progress(&self) -> f64 {
        if self.rewind || self.source.frames().is_none() {
            0.
        } else if self.completed {
            1.
        } else {
            self.sprite.current_time_ms().unwrap_or_default() / self.duration_ms()
        }
    }

    pub fn set_current_frame(
        &mut self,
        scene: &mut Scene,
        frame: usize,
    ) -> Result<(), AnimationError> {
        if !self.attached(scene) {
            return Err(AnimationError::Empty);
        }
        let previous = self.current_frame();
        self.sprite.update_anchor = self.options.update_anchor;
        self.sprite.set_current_frame(scene, frame)?;
        self.completed = false;
        self.rewind = false;
        self.notify_change(previous);
        Ok(())
    }

    pub fn playing(&self) -> bool {
        self.sprite.playing() && self.source.frames().is_some()
    }

    pub fn play(&mut self) {
        if !self.playing() && self.source.frames().is_some() {
            // Pixi restarts a non-looping GIF from zero on the next update.
            if !self.options.looping && self.current_frame() + 1 == self.total_frames() {
                self.rewind = true;
                self.completed = false;
            }
            self.sprite.play();
        }
    }

    pub fn stop(&mut self) {
        self.sprite.stop();
    }

    /// Called after the displayed frame changes, including changes made by hand.
    pub fn on_frame_change(&mut self, callback: impl Fn(usize) + 'static) {
        self.callbacks.frame = Some(Rc::new(callback));
    }

    /// Called once per update that wraps, after the frame-change callback.
    pub fn on_loop(&mut self, callback: impl Fn() + 'static) {
        self.callbacks.repeat = Some(Rc::new(callback));
    }

    pub fn on_complete(&mut self, callback: impl Fn() + 'static) {
        self.callbacks.complete = Some(Rc::new(callback));
    }

    fn notify_change(&self, previous: usize) {
        let frame = self.current_frame();
        if frame != previous
            && let Some(callback) = &self.callbacks.frame
        {
            callback(frame);
        }
    }

    /// Advances by a ticker delta in units of 1/60 s, even when automatic updates are off.
    pub fn update(&mut self, scene: &mut Scene, delta_time: f64) {
        if self.attached(scene) {
            self.advance(scene, delta_time);
        }
    }

    pub(super) fn advance(&mut self, scene: &mut Scene, delta_time: f64) {
        if !self.sprite.playing() {
            return;
        }
        let step = delta_time * self.options.animation_speed;
        if !(step * 1000.).is_finite() {
            return;
        }
        let previous = self.current_frame();
        self.sprite.animation_speed = self.options.animation_speed;
        self.sprite.looping = self.options.looping;
        self.sprite.update_anchor = self.options.update_anchor;
        // AnimatedSprite stops at the start of the last frame. A completed
        // GIF is at the end of that frame. Enabling looping at this point
        // must report the pending wrap on the next update.
        let at_end = self.completed;
        if at_end && !self.options.looping && step >= 0. {
            self.stop();
            if let Some(callback) = &self.callbacks.complete {
                callback();
            }
            return;
        }
        if self.rewind || at_end {
            self.completed = false;
            self.rewind = false;
            let _ = self.sprite.set_current_frame(scene, 0);
        }
        let before = self.sprite.current_time_ms().unwrap_or_default();
        self.sprite.update(scene, delta_time);
        self.notify_change(previous);
        if !self.sprite.playing() {
            self.completed = step > 0.;
            if let Some(callback) = &self.callbacks.complete {
                callback();
            }
        } else if let Some(callback) = &self.callbacks.repeat {
            let after = self.sprite.current_time_ms().unwrap_or_default();
            if (at_end && step >= 0.)
                || step.abs() * 1000. >= self.duration_ms() * 60.
                || (step > 0. && after < before)
                || (!at_end && step < 0. && after > before)
            {
                callback();
            }
        }
    }

    pub(super) fn animation(&self) -> Option<&AnimatedSprite> {
        self.source.frames().map(|_| &self.sprite)
    }

    pub(super) fn attached(&mut self, scene: &mut Scene) -> bool {
        if !self.source.belongs_to(&scene.textures) {
            return false;
        }
        if self.source.frames().is_none() {
            self.stop();
            if let Some(sprite) = scene.view_mut::<Sprite>(self.node())
                && let Some(texture) = sprite.texture()
                && self
                    .sprite
                    .textures()
                    .iter()
                    .any(|frame| frame.same_as(texture))
            {
                sprite.clear_texture();
            }
            return false;
        }
        scene.contains(self.node())
    }

    /// Removes the sprite. Destroying the source releases the frames for every clone.
    pub fn destroy(self, scene: &mut Scene, destroy_source: bool) -> Result<(), SceneError> {
        if !self.source.belongs_to(&scene.textures) {
            return Err(SceneError::UnknownNode(self.node()));
        }
        if destroy_source {
            self.source.destroy(&mut scene.textures);
        }
        self.sprite.destroy(scene, false)
    }
}

impl Animations {
    /// Registers a GIF in this application. The node stays where it is.
    pub fn insert_gif(&mut self, sprite: GifSprite) -> NodeId {
        let node = sprite.node();
        self.sprites.insert(node, Playback::Gif(Box::new(sprite)));
        node
    }

    pub fn gif(&self, node: NodeId) -> Option<&GifSprite> {
        match self.sprites.get(&node)? {
            Playback::Gif(sprite) => Some(sprite),
            Playback::Sprite(_) => None,
        }
    }

    pub fn gif_mut(&mut self, node: NodeId) -> Option<&mut GifSprite> {
        match self.sprites.get_mut(&node)? {
            Playback::Gif(sprite) => Some(sprite),
            Playback::Sprite(_) => None,
        }
    }

    /// Takes back control of a GIF, leaving its node in the scene.
    pub fn remove_gif(&mut self, node: NodeId) -> Option<GifSprite> {
        self.gif(node)?;
        match self.sprites.shift_remove(&node)? {
            Playback::Gif(sprite) => Some(*sprite),
            Playback::Sprite(_) => None,
        }
    }
}

impl Context<'_> {
    /// Creates a GIF without a parent and registers it at HIGH priority.
    /// Use [`Animations::gif_mut`] to change playback.
    pub fn gif_sprite(
        &mut self,
        source: Rc<GifSource>,
        options: AnimatedSpriteOptions,
    ) -> Result<NodeId, AnimationError> {
        let sprite = GifSprite::with_options(self.scene, source, options)?;
        Ok(self.app.animations.insert_gif(sprite))
    }
}

// Ported from PixiJS v8.24.0 src/scene/sprite-animated/AnimatedSprite.ts (MIT, see THIRD_PARTY_NOTICES.md).

//! Sprite animation, either stepped by hand or registered with the application ticker.

mod frames;

pub use frames::{AnimationError, AnimationFrames, FrameObject};

use crate::interface::{NodeId, SceneError, Texture};
use crate::scene::{Scene, Sprite};

#[derive(Clone, Copy, Debug)]
pub struct AnimatedSpriteOptions {
    /// Frames per tick at 60 Hz, or a multiple of the speed of timed frames. Negative plays backwards.
    pub animation_speed: f64,
    pub auto_play: bool,
    pub auto_update: bool,
    pub looping: bool,
    pub update_anchor: bool,
}

impl Default for AnimatedSpriteOptions {
    fn default() -> Self {
        Self {
            animation_speed: 1.0,
            auto_play: false,
            auto_update: true,
            looping: true,
            update_anchor: false,
        }
    }
}

type Handler = Box<dyn FnMut(&mut AnimatedSprite, &mut Scene)>;

#[derive(Default)]
enum Callback {
    #[default]
    None,
    Listening(Handler),
    Running,
}

/// Playback state of a regular [`Sprite`]. Use [`Self::node`] for positioning, sizing, masks and other sprite options.
///
/// The sprite starts without a parent. Dropping the animation leaves the node showing the last frame.
/// Use [`Self::destroy`] to remove it as well.
pub struct AnimatedSprite {
    node: NodeId,
    frames: AnimationFrames,
    time: f64,
    shown: usize,
    playing: bool,
    /// Non-finite steps are ignored.
    pub animation_speed: f64,
    /// When registered with an application, follow its ticker. Manual updates work either way.
    pub auto_update: bool,
    pub looping: bool,
    /// Take over the texture's default anchor on frame changes, if it has one.
    pub update_anchor: bool,
    on_complete: Callback,
    on_loop: Callback,
    on_frame_change: Callback,
}

impl AnimatedSprite {
    pub fn new(scene: &mut Scene, frames: AnimationFrames) -> Self {
        Self::with_options(scene, frames, AnimatedSpriteOptions::default())
    }

    pub fn with_options(
        scene: &mut Scene,
        frames: AnimationFrames,
        options: AnimatedSpriteOptions,
    ) -> Self {
        Self {
            node: scene.create(Sprite::new(frames.textures()[0].clone())),
            frames,
            time: 0.0,
            shown: 0,
            playing: options.auto_play,
            animation_speed: options.animation_speed,
            auto_update: options.auto_update,
            looping: options.looping,
            update_anchor: options.update_anchor,
            on_complete: Callback::None,
            on_loop: Callback::None,
            on_frame_change: Callback::None,
        }
    }

    pub const fn node(&self) -> NodeId {
        self.node
    }

    pub fn textures(&self) -> &[Texture] {
        self.frames.textures()
    }

    pub fn total_frames(&self) -> usize {
        self.textures().len()
    }

    pub fn current_frame(&self) -> usize {
        self.frames.index(self.time)
    }

    pub const fn playing(&self) -> bool {
        self.playing
    }

    pub const fn play(&mut self) {
        self.playing = true;
    }

    pub const fn stop(&mut self) {
        self.playing = false;
    }

    /// Stops and shows the first texture, even when another sequence was at its first frame.
    pub fn set_frames(&mut self, scene: &mut Scene, frames: AnimationFrames) {
        self.stop();
        self.time = 0.0;
        self.frames = frames;
        self.show(scene, 0);
    }

    pub fn set_current_frame(
        &mut self,
        scene: &mut Scene,
        frame: usize,
    ) -> Result<(), AnimationError> {
        let total = self.total_frames();
        if frame >= total {
            return Err(AnimationError::InvalidFrame { frame, total });
        }
        self.time = frame as f64;
        if frame != self.shown {
            self.show(scene, frame);
        }
        Ok(())
    }

    pub fn goto_and_play(&mut self, scene: &mut Scene, frame: usize) -> Result<(), AnimationError> {
        self.set_current_frame(scene, frame)?;
        self.play();
        Ok(())
    }

    pub fn goto_and_stop(&mut self, scene: &mut Scene, frame: usize) -> Result<(), AnimationError> {
        self.stop();
        self.set_current_frame(scene, frame)
    }

    /// Advances by a ticker delta in units of 1/60 s. Skipped frames have no callbacks.
    pub fn update(&mut self, scene: &mut Scene, delta_time: f64) {
        let elapsed = delta_time * self.animation_speed;
        if !self.playing || elapsed == 0.0 || !elapsed.is_finite() || !scene.contains(self.node) {
            return;
        }
        let previous = self.current_frame();
        let next = self.frames.advance(self.time, elapsed, self.looping);
        let total = self.total_frames() as f64;
        if !self.looping && !(0.0..total).contains(&next) {
            self.stop();
            let last = if next < 0.0 {
                0
            } else {
                self.total_frames() - 1
            };
            self.time = last as f64;
            if last != self.shown {
                self.show(scene, last);
            }
            self.notify(scene, |sprite| &mut sprite.on_complete);
            return;
        }

        // Retain PixiJS rounding for normal steps. Huge jumps must not leave the playhead too large
        // to advance by a single frame on the next update.
        self.time = if next.abs() > (1_u64 << 40) as f64 {
            next % total
        } else {
            next
        };
        let frame = self.current_frame();
        if frame == previous {
            return;
        }
        if self.looping
            && ((self.animation_speed > 0.0 && frame < previous)
                || (self.animation_speed < 0.0 && frame > previous))
        {
            self.notify(scene, |sprite| &mut sprite.on_loop);
        }
        // A loop callback can seek or change sequences.
        let frame = self.current_frame();
        if frame != self.shown {
            self.show(scene, frame);
        }
    }

    fn show(&mut self, scene: &mut Scene, frame: usize) {
        let Some(sprite) = scene.view_mut::<Sprite>(self.node) else {
            return;
        };
        self.shown = frame;
        let texture = &self.textures()[frame];
        sprite.set_texture(texture.clone());
        if self.update_anchor
            && let Some(anchor) = texture.default_anchor()
        {
            sprite.set_anchor(anchor);
        }
        self.notify(scene, |sprite| &mut sprite.on_frame_change);
    }

    /// Called after the animation has stopped at the end, or at the beginning when playing backwards.
    pub fn on_complete(&mut self, callback: impl FnMut(&mut Self, &mut Scene) + 'static) {
        self.on_complete = Callback::Listening(Box::new(callback));
    }

    /// Called on wrapping, before changing the texture.
    pub fn on_loop(&mut self, callback: impl FnMut(&mut Self, &mut Scene) + 'static) {
        self.on_loop = Callback::Listening(Box::new(callback));
    }

    /// Called after setting the texture and anchor, including when seeking by hand.
    pub fn on_frame_change(
        &mut self,
        mut callback: impl FnMut(&mut Self, &mut Scene, usize) + 'static,
    ) {
        self.on_frame_change = Callback::Listening(Box::new(move |sprite, scene| {
            callback(sprite, scene, sprite.current_frame());
        }));
    }

    pub fn clear_on_complete(&mut self) {
        self.on_complete = Callback::None;
    }

    pub fn clear_on_loop(&mut self) {
        self.on_loop = Callback::None;
    }

    pub fn clear_on_frame_change(&mut self) {
        self.on_frame_change = Callback::None;
    }

    fn notify(&mut self, scene: &mut Scene, select: fn(&mut Self) -> &mut Callback) {
        if !matches!(select(self), Callback::Listening(_)) || !scene.contains(self.node) {
            return;
        }
        if let Callback::Listening(mut callback) =
            std::mem::replace(select(self), Callback::Running)
        {
            callback(self, scene);
            // Do not re-enter a running callback or restore one that was removed or replaced.
            if matches!(select(self), Callback::Running) {
                *select(self) = Callback::Listening(callback);
            }
        }
    }

    /// Removes the node. Destroying the texture sources affects other users of the same images.
    pub fn destroy(self, scene: &mut Scene, destroy_sources: bool) -> Result<(), SceneError> {
        if destroy_sources {
            let current = scene
                .view::<Sprite>(self.node)
                .and_then(Sprite::texture)
                .map(Texture::source);
            for source in self.textures().iter().map(Texture::source).chain(current) {
                scene.textures.destroy(source);
            }
        }
        scene.destroy(self.node)
    }
}

#[cfg(test)]
mod tests;

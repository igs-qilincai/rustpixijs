//! Bind groups for the textures of batches.

use super::BindingKey;
use crate::hash::IdMap;

/// After this many new ones, bind groups that nobody asks for are forgotten without waiting for the next call of
/// [`TextureBindGroups::release_idle`]. Some textures are made again for every frame, such as those of texts whose
/// letters change and have filters. Each of them needs another bind group, which keeps what wgpu knows about the texture.
const MIN_NEW: usize = 256;

struct Cached<G> {
    bind_group: G,
    last_asked: u32,
}

/// Batches with the same textures share a bind group. Tests use something simpler than bind groups.
pub(crate) struct TextureBindGroups<G = wgpu::BindGroup> {
    cached: IdMap<Vec<BindingKey>, Cached<G>>,
    /// How many were added in this round.
    added: usize,
    /// Counts the calls of [`TextureBindGroups::release_idle`].
    round: u32,
}

impl<G> Default for TextureBindGroups<G> {
    fn default() -> Self {
        Self {
            cached: IdMap::default(),
            added: 0,
            round: 0,
        }
    }
}

impl<G: Clone> TextureBindGroups<G> {
    pub fn get(&mut self, keys: &[BindingKey], create: impl FnOnce() -> G) -> G {
        if let Some(cached) = self.cached.get_mut(keys) {
            cached.last_asked = self.round;
            return cached.bind_group.clone();
        }
        self.added += 1;
        let bind_group = create();
        let cached = Cached {
            bind_group: bind_group.clone(),
            last_asked: self.round,
        };
        self.cached.insert(keys.to_vec(), cached);
        bind_group
    }

    /// Ends a call of the renderer, and forgets what nobody asks for if there is much that is new.
    ///
    /// Never in the middle of a call: one that needs more than a few hundred would forget the first of them before it
    /// has all, and create everything again every time. For the same reason, and to look at each of them only a few
    /// times, this waits longer the more there are.
    pub fn end_call(&mut self) {
        if self.added >= MIN_NEW.max(self.cached.len() / 4) {
            self.release_idle();
        }
    }

    /// Forgets bind groups that nobody asked for since the last call but one. Batches keep their own.
    pub fn release_idle(&mut self) {
        let round = self.round;
        self.cached
            .retain(|_, cached| round.wrapping_sub(cached.last_asked) < 2);
        self.round = round.wrapping_add(1);
        self.added = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test as test;

    #[test]
    fn textures_that_are_new_every_time_do_not_pile_up() {
        let mut groups = TextureBindGroups::<u32>::default();
        let mut created = 0;
        let mut most = 0;
        for frame in 1..=10_000 {
            // One texture is always there, and another one is new.
            groups.get(&[BindingKey(0)], || {
                created += 1;
                0
            });
            assert_eq!(groups.get(&[BindingKey(frame)], || frame), frame);
            groups.end_call();
            most = most.max(groups.cached.len());
        }
        assert_eq!(created, 1);
        assert!(most <= 3 * MIN_NEW + 1, "{most}");
        for _ in 0..3 {
            groups.release_idle();
        }
        assert!(groups.cached.is_empty());

        // The next frame needs just one of the swept bindings, twice.
        for _ in 0..2 {
            let group = groups.get(&[BindingKey(0)], || {
                created += 1;
                created
            });
            assert_eq!(group, 2);
        }
        assert_eq!(created, 2);
        assert_eq!(groups.cached.len(), 1);
    }

    #[test]
    fn what_every_frame_needs_is_created_once() {
        const ALWAYS: u32 = 5_000;
        // How many textures are new in each frame. Each one comes with a call of its own, like those of texts.
        for new in [0, 1, 700] {
            let mut groups = TextureBindGroups::<u32>::default();
            let mut created = 0;
            let mut most = 0;
            for frame in 0..100 {
                for index in 0..new {
                    let key = BindingKey(ALWAYS + frame * new + index);
                    groups.get(&[key], || 0);
                    groups.end_call();
                }
                for key in 0..ALWAYS {
                    groups.get(&[BindingKey(key)], || {
                        created += 1;
                        0
                    });
                }
                groups.end_call();
                most = most.max(groups.cached.len());
            }
            assert_eq!(created, ALWAYS, "{new}");
            assert!(most <= 4 * ALWAYS as usize, "{new}: {most}");
        }
    }
}

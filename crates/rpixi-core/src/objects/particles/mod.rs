// Ported from PixiJS v8.24.0 src/scene/particle-container/shared/ParticleContainer.ts
// (MIT, see THIRD_PARTY_NOTICES.md).

//! Particles in draw order, with one transform and one texture source per container.

use std::collections::HashMap;
use std::ops::Range;

use slotmap::{SlotMap, new_key_type};

use crate::bounds::Bounds;
use crate::interface::{
    BlendMode, ChangeNotifier, ElementKey, EmitContext, Payload, PipeId, PrepareContext,
    RemoveContext, Revision, Structure, Texture, UpdateContext, ValidateContext, View,
};

mod buffer;
mod particle;
#[cfg(test)]
mod tests;

pub use buffer::ParticleDraw;
pub use particle::Particle;

pub const PIPE: PipeId = PipeId("particle");

new_key_type! { struct Key; }

/// Identifies a particle in its container, independently of how often it occurs in the draw order.
/// Removing the last occurrence invalidates the handle.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ParticleId {
    owner: Revision,
    key: Key,
}

struct Entry {
    particle: Particle,
    occurrences: usize,
}

/// Dynamic fields are uploaded whenever the view changes. Only position is dynamic by default.
/// Call [`ParticleContainer::update`] after changing a static field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DynamicProperties {
    /// Scale, anchor, original size and trim.
    pub vertex: bool,
    pub position: bool,
    pub rotation: bool,
    pub uvs: bool,
    /// Tint and opacity.
    pub color: bool,
}

impl Default for DynamicProperties {
    fn default() -> Self {
        Self {
            vertex: false,
            position: true,
            rotation: false,
            uvs: false,
            color: false,
        }
    }
}

/// Add it with [`Scene::create_view`](crate::scene::Scene::create_view). Its bounds are empty
/// until a call to [`Scene::set_bounds_area`](crate::scene::Scene::set_bounds_area).
///
/// All particles must have the same texture source. Once the container is drawn, that
/// source sticks until you select another with [`Self::texture`]. Dynamic vertices
/// and UVs follow atlas frame changes. Call [`Self::update`] for static fields.
///
/// ```
/// use rpixi_core::interface::TextureDescriptor;
/// use rpixi_core::objects::{Particle, ParticleContainer};
/// use rpixi_core::scene::Scene;
///
/// let mut scene = Scene::new();
/// let image = scene.textures.create(TextureDescriptor::new(1, 1), vec![255; 4]).unwrap();
/// let mut group = ParticleContainer::new();
/// let dot = group.add_particle(Particle::new(image));
/// let node = scene.create_view(group);
/// let group = scene.view_mut::<ParticleContainer>(node).unwrap();
/// group.particle_mut(dot).unwrap().position.x += 1.0;
/// group.particle_mut(dot).unwrap().set_alpha(0.5);
/// group.update(); // Alpha is static by default.
/// ```
pub struct ParticleContainer {
    /// The image whose source to bind. Defaults to the first particle's on first use.
    pub texture: Option<Texture>,
    pub dynamic_properties: DynamicProperties,
    owner: Revision,
    entries: SlotMap<Key, Entry>,
    order: Vec<ParticleId>,
    dirty: bool,
    observed: Option<(ChangeNotifier, Vec<Texture>)>,
    buffers: Option<buffer::Buffers>,
    payload: Option<Payload>,
}

impl Default for ParticleContainer {
    fn default() -> Self {
        Self::new()
    }
}

impl ParticleContainer {
    pub fn new() -> Self {
        Self {
            texture: None,
            dynamic_properties: DynamicProperties::default(),
            owner: Revision::next(),
            entries: SlotMap::with_key(),
            order: Vec::new(),
            dirty: true,
            observed: None,
            buffers: None,
            payload: None,
        }
    }

    /// An entry for every occurrence in draw order.
    pub fn particles(&self) -> &[ParticleId] {
        &self.order
    }

    pub fn particle(&self, id: ParticleId) -> Option<&Particle> {
        if id.owner != self.owner {
            return None;
        }
        Some(&self.entries.get(id.key)?.particle)
    }

    pub fn particle_mut(&mut self, id: ParticleId) -> Option<&mut Particle> {
        if id.owner != self.owner {
            return None;
        }
        Some(&mut self.entries.get_mut(id.key)?.particle)
    }

    pub fn add_particle(&mut self, particle: Particle) -> ParticleId {
        let id = self.create(particle);
        self.order.push(id);
        id
    }

    fn create(&mut self, particle: Particle) -> ParticleId {
        self.dirty = true;
        let key = self.entries.insert(Entry {
            particle,
            occurrences: 1,
        });
        ParticleId {
            owner: self.owner,
            key,
        }
    }

    /// Inserts before the particle at the index. An index equal to the length appends.
    pub fn add_particle_at(&mut self, index: usize, particle: Particle) -> Option<ParticleId> {
        if index > self.order.len() {
            return None;
        }
        let id = self.create(particle);
        self.order.insert(index, id);
        Some(id)
    }

    /// Draws the same particle a second time. Edits through the handle affect all occurrences.
    pub fn add_existing(&mut self, id: ParticleId) -> bool {
        if id.owner != self.owner {
            return false;
        }
        let Some(entry) = self.entries.get_mut(id.key) else {
            return false;
        };
        entry.occurrences += 1;
        self.order.push(id);
        self.dirty = true;
        true
    }

    /// Removes the first remaining occurrence of each handle and returns the number removed.
    pub fn remove_particles(&mut self, ids: &[ParticleId]) -> usize {
        if let [id] = ids {
            return usize::from(self.remove_particle(*id));
        }
        let mut counts = HashMap::new();
        for &id in ids {
            if id.owner == self.owner && self.entries.contains_key(id.key) {
                *counts.entry(id.key).or_insert(0usize) += 1;
            }
        }
        if counts.is_empty() {
            return 0;
        }
        let old = self.order.len();
        self.order.retain(|id| {
            let Some(n) = counts.get_mut(&id.key) else {
                return true;
            };
            if *n == 0 {
                return true;
            }
            *n -= 1;
            release(&mut self.entries, id.key);
            false
        });
        self.dirty = true;
        old - self.order.len()
    }

    pub fn remove_particle(&mut self, id: ParticleId) -> bool {
        let Some(index) = self.order.iter().position(|&child| child == id) else {
            return false;
        };
        self.remove_particle_at(index).is_some()
    }

    pub fn remove_particle_at(&mut self, index: usize) -> Option<ParticleId> {
        if index >= self.order.len() {
            return None;
        }
        let id = self.order.remove(index);
        release(&mut self.entries, id.key);
        self.dirty = true;
        Some(id)
    }

    /// Removes a range in draw order. Invalid ranges leave the container unchanged.
    pub fn remove_range(&mut self, range: Range<usize>) -> bool {
        if range.start > range.end || range.end > self.order.len() {
            return false;
        }
        self.dirty |= !range.is_empty();
        for id in self.order.drain(range) {
            release(&mut self.entries, id.key);
        }
        true
    }

    /// Uploads static fields again on the next frame.
    pub fn update(&mut self) {
        self.dirty = true;
    }

    fn stop_observing(&mut self) {
        if let Some((notifier, textures)) = self.observed.take() {
            for texture in textures {
                texture.stop_observing(&notifier);
            }
        }
    }
}

fn release(entries: &mut SlotMap<Key, Entry>, key: Key) {
    entries[key].occurrences -= 1;
    if entries[key].occurrences == 0 {
        entries.remove(key);
    }
}

impl View for ParticleContainer {
    fn refuses_children(&self) -> bool {
        true
    }

    fn prepare(&mut self, ctx: &mut PrepareContext<'_>) {
        let props = self.dynamic_properties;
        if !(props.vertex || props.uvs) || self.entries.is_empty() {
            self.stop_observing();
            return;
        }
        // Only inspect particle textures when atlas data is dynamic. The usual position-only
        // updates need no subscriptions, even with a million particles.
        if let Some((_, textures)) = &self.observed
            && textures.len() == self.entries.len()
            && textures
                .iter()
                .zip(self.entries.values())
                .all(|(t, e)| t.same_as(&e.particle.texture))
        {
            return;
        }
        self.stop_observing();
        let notifier = ctx.notifier();
        let textures = self
            .entries
            .values()
            .map(|e| {
                e.particle.texture.observe(&notifier);
                e.particle.texture.clone()
            })
            .collect();
        self.observed = Some((notifier, textures));
    }

    fn removed(&mut self, _: &mut RemoveContext<'_>) {
        self.stop_observing();
    }

    fn default_label(&self) -> Option<&'static str> {
        Some("ParticleContainer")
    }

    fn bounds(&self) -> Bounds {
        Bounds::default()
    }

    fn validate(&mut self, ctx: &mut ValidateContext<'_>) -> Structure {
        let before = self.payload.is_some();
        let result = self.refresh(ctx.textures());
        match result {
            Ok(draw) => {
                self.payload = draw;
                self.dirty = false;
            }
            Err(error) => {
                self.payload = None;
                self.dirty = true;
                ctx.report(error);
            }
        }
        if self.payload.is_some() == before {
            Structure::Unchanged
        } else {
            Structure::Changed
        }
    }

    fn emit(&self, ctx: &mut EmitContext<'_>) {
        if let Some(payload) = &self.payload {
            ctx.custom(ElementKey(0), PIPE, BlendMode::Inherit, payload.clone());
        }
    }

    fn update(&self, ctx: &mut UpdateContext<'_>) {
        if let Some(payload) = &self.payload {
            ctx.custom(ElementKey(0), payload.clone());
        }
    }
}

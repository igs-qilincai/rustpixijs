use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};

use slotmap::{Key as _, SlotMap};

use super::node::{Inputs, Node, SpriteInput};
use crate::interface::{
    ChangeNotifier, ChangeQueue, NodeId, Texture, TextureLayout, TextureLibrary,
};

/// Identifies an entry. This is no node, but [`ChangeQueue`] reports ids of this type.
pub(super) type SpriteTextureId = NodeId;

struct Entry {
    texture: Texture,
    /// Tells the scene when somebody gives the texture another frame.
    notifier: ChangeNotifier,
    /// `None` if the source is gone.
    layout: Option<TextureLayout>,
    key: Key,
    sprites: Vec<NodeId>,
}

/// The textures that sprites show. Each of them is observed and measured once, not for every sprite, so that sprites can
/// take turns with them at little cost.
#[derive(Default)]
pub(super) struct SpriteTextures {
    entries: SlotMap<SpriteTextureId, Entry>,
    /// The last entry with a source and frame. There can be others, because equal textures are not the same.
    known: HashMap<Key, SpriteTextureId, BuildHasherDefault<KeyHasher>>,
    /// Animations often give the same texture to many sprites.
    last: SpriteTextureId,
    queue: ChangeQueue,
    /// Entries from the queue that were looked at too early.
    changed: Vec<SpriteTextureId>,
    /// Entries without a sprite. They stay for a while, because animations come back to them.
    unused: usize,
}

impl SpriteTextures {
    /// Finds the entry of a texture, or makes one, which has to be passed on to the users of the source.
    pub fn find(
        &mut self,
        texture: &Texture,
        current: Option<SpriteTextureId>,
        textures: &TextureLibrary,
    ) -> (SpriteTextureId, bool) {
        let is_same = |id: &SpriteTextureId| {
            let entry = self.entries.get(*id);
            entry.is_some_and(|entry| entry.texture.same_as(texture))
        };
        if is_same(&self.last) {
            return (self.last, false);
        }
        if let Some(id) = current.filter(is_same) {
            return (id, false);
        }
        let key = Key::new(texture);
        if let Some(id) = self.known.get(&key).copied().filter(is_same) {
            self.last = id;
            return (id, false);
        }

        self.forget_unused();
        let id = self.entries.insert_with_key(|id| {
            let notifier = self.queue.notifier(id);
            texture.observe(&notifier);
            Entry {
                texture: texture.clone(),
                notifier,
                layout: textures.layout(texture),
                key,
                sprites: Vec::new(),
            }
        });
        self.unused += 1;
        self.known.insert(key, id);
        self.last = id;
        (id, true)
    }

    fn forget_unused(&mut self) {
        if self.unused <= self.entries.len() / 2 + 64 {
            return;
        }
        self.entries.retain(|_, entry| {
            let is_used = !entry.sprites.is_empty();
            if !is_used {
                entry.texture.stop_observing(&entry.notifier);
            }
            is_used
        });
        self.known.retain(|_, id| self.entries.contains_key(*id));
        self.unused = 0;
    }

    pub fn contains(&self, id: SpriteTextureId) -> bool {
        self.entries.contains_key(id)
    }

    pub fn layout(&self, id: SpriteTextureId) -> Option<&TextureLayout> {
        self.entries.get(id)?.layout.as_ref()
    }

    /// Returns what the sprite has to remember.
    pub fn add_sprite(&mut self, id: SpriteTextureId, node: NodeId) -> SpriteInput {
        let mut position = 0;
        if let Some(entry) = self.entries.get_mut(id) {
            self.unused -= usize::from(entry.sprites.is_empty());
            position = entry.sprites.len() as u32;
            entry.sprites.push(node);
        }
        SpriteInput {
            texture: id,
            position,
        }
    }

    pub fn remove_sprite(&mut self, input: SpriteInput, nodes: &mut SlotMap<NodeId, Node>) {
        let position = input.position as usize;
        let Some(entry) = self.entries.get_mut(input.texture) else {
            return;
        };
        if position >= entry.sprites.len() {
            return;
        }
        entry.sprites.swap_remove(position);
        self.unused += usize::from(entry.sprites.is_empty());
        let moved = entry.sprites.get(position);
        if let Some(moved) = moved.and_then(|moved| nodes.get_mut(*moved))
            && let Inputs::Sprite(moved) = &mut moved.inputs
        {
            moved.position = input.position;
        }
    }

    /// Whether a texture got another frame.
    pub fn have_changes(&self) -> bool {
        !self.changed.is_empty() || !self.queue.is_empty()
    }

    /// Whether a texture that is shown got another frame.
    pub fn have_shown_changes(&mut self, textures: &TextureLibrary) -> bool {
        for id in self.queue.take() {
            let entry = self.entries.get(id);
            if entry.is_some_and(|entry| !entry.sprites.is_empty()) {
                self.changed.push(id);
            } else {
                self.refresh(id, textures);
            }
        }
        !self.changed.is_empty()
    }

    pub fn take_changes(&mut self) -> Vec<SpriteTextureId> {
        let mut changed = std::mem::take(&mut self.changed);
        changed.extend(self.queue.take());
        changed
    }

    /// Measures a texture again. Returns the nodes that show it.
    pub fn refresh(&mut self, id: SpriteTextureId, textures: &TextureLibrary) -> &[NodeId] {
        let Some(entry) = self.entries.get_mut(id) else {
            return &[];
        };
        entry.layout = textures.layout(&entry.texture);
        let key = Key::new(&entry.texture);
        if key != entry.key {
            if self.known.get(&entry.key) == Some(&id) {
                self.known.remove(&entry.key);
            }
            self.known.insert(key, id);
            entry.key = key;
        }
        &entry.sprites
    }
}

/// Finds textures again, by source and frame. What it leaves out only makes that slower. Processors have to wait when
/// they compare several small fields at once that were just written, so these are large.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Key(u64, u64, u64);

impl Key {
    fn new(texture: &Texture) -> Self {
        let frame = texture.frame().frame.unwrap_or_default();
        let pair = |a: f32, b: f32| u64::from(a.to_bits()) << 32 | u64::from(b.to_bits());
        Self(
            texture.source().data().as_ffi(),
            pair(frame.x, frame.y),
            pair(frame.width, frame.height),
        )
    }
}

/// Much faster than the hasher of the standard library, which protects from keys that somebody chose to collide.
#[derive(Default)]
struct KeyHasher(u64);

impl Hasher for KeyHasher {
    fn finish(&self) -> u64 {
        // The map looks at the lowest and the highest bits.
        self.0 ^ self.0 >> 32
    }

    fn write(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.write_u64(u64::from(byte));
        }
    }

    fn write_u64(&mut self, value: u64) {
        self.0 = (self.0.rotate_left(5) ^ value).wrapping_mul(0x517C_C1B7_2722_0A95);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::interface::{NodeKind, TextureDescriptor, TextureFrame, TextureId};
    use crate::shapes::Rectangle;

    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test as test;

    fn sprites<const N: usize>() -> (SlotMap<NodeId, Node>, [NodeId; N]) {
        let mut nodes = SlotMap::default();
        let ids = std::array::from_fn(|_| nodes.insert(Node::new(NodeKind::Container)));
        (nodes, ids)
    }

    #[test]
    fn textures_that_nobody_shows_are_forgotten() {
        let library = TextureLibrary::default();
        let mut textures = SpriteTextures::default();
        let (mut nodes, [node]) = sprites();
        let mut old = None;
        for _ in 0..1000 {
            let texture = Texture::from(TextureId::default());
            let (id, is_new) = textures.find(&texture, None, &library);
            assert!(is_new);
            let new = textures.add_sprite(id, node);
            if let Some(old) = old.replace(new) {
                textures.remove_sprite(old, &mut nodes);
            }
            let used = textures.entries.values();
            let unused = used.filter(|entry| entry.sprites.is_empty()).count();
            assert_eq!(textures.unused, unused);
            assert!(textures.entries.len() < 200 && textures.known.len() < 200);
        }
    }

    #[test]
    fn a_forgotten_texture_tells_nobody() {
        let library = TextureLibrary::default();
        let mut textures = SpriteTextures::default();
        let [first, second] = [(); 2].map(|()| Texture::from(TextureId::default()));
        textures.find(&first, None, &library);
        for texture in [&first, &second] {
            texture.set_frame(TextureFrame::default());
            assert_eq!(textures.have_changes(), texture.same_as(&first));
            textures.take_changes();
        }
        for _ in 0..200 {
            textures.find(&Texture::from(TextureId::default()), None, &library);
        }
        first.set_frame(TextureFrame::default());
        assert!(!textures.have_changes());
    }

    #[test]
    fn textures_are_found_again() {
        let mut library = TextureLibrary::default();
        let descriptor = TextureDescriptor::new(8, 8);
        let source = library.create(descriptor, vec![0; 256]).unwrap();
        let mut textures = SpriteTextures::default();
        let part = |x| TextureFrame {
            frame: Some(Rectangle::new(x, 0.0, 4.0, 8.0)),
            ..TextureFrame::default()
        };
        let [a, b, c] = [0.0, 4.0, 4.0].map(|x| Texture::new(source, part(x)));
        let ids = [&a, &b].map(|texture| textures.find(texture, None, &library).0);
        for (texture, id) in [(&a, ids[0]), (&b, ids[1]), (&b, ids[1]), (&a, ids[0])] {
            assert_eq!(textures.find(texture, None, &library), (id, false));
        }

        // Another texture that looks the same can become different.
        let (other, is_new) = textures.find(&c, None, &library);
        assert!(is_new && other != ids[1]);
        assert_eq!(textures.find(&b, Some(ids[1]), &library), (ids[1], false));

        a.set_frame(part(2.0));
        assert_eq!(textures.take_changes(), [ids[0]]);
        textures.refresh(ids[0], &library);
        assert_eq!(textures.layout(ids[0]).unwrap().frame.x, 2.0);
        textures.find(&c, None, &library);
        assert_eq!(textures.find(&a, None, &library), (ids[0], false));

        // A window that moves over its source is still one texture.
        let count = textures.known.len();
        for step in 0..100 {
            a.set_frame(part(step as f32 / 32.0));
            textures.refresh(ids[0], &library);
        }
        assert_eq!(textures.known.len(), count);
    }

    #[test]
    fn sprites_know_their_positions() {
        let library = TextureLibrary::default();
        let mut textures = SpriteTextures::default();
        let (mut nodes, ids) = sprites::<4>();
        let texture = Texture::from(TextureId::default());
        let (id, _) = textures.find(&texture, None, &library);
        for node in ids {
            nodes[node].inputs = Inputs::Sprite(textures.add_sprite(id, node));
        }
        for node in [ids[1], ids[3], ids[0], ids[2]] {
            let Inputs::Sprite(input) = std::mem::take(&mut nodes[node].inputs) else {
                panic!("the sprite has lost its texture");
            };
            textures.remove_sprite(input, &mut nodes);
            for (position, node) in textures.entries[id].sprites.iter().enumerate() {
                let Inputs::Sprite(input) = nodes[*node].inputs else {
                    panic!("the sprite does not have the texture any more");
                };
                assert_eq!(input.position as usize, position);
            }
        }
        assert!(textures.entries[id].sprites.is_empty());
    }
}

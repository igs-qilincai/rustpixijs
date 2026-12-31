use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};

use slotmap::SlotMap;

use super::node::{Flags, Inputs, Node, SpriteInput};
use super::sprite_textures::{SpriteTextureId, SpriteTextures};
use crate::interface::{
    NodeId, Pending, ResourceKey, ResourceVersion, Resources, Revision, Texture, TextureId,
    TextureLayout, TextureLibrary, ViewInputs,
};

/// Nodes whose views have read something. Nodes that left stay on the list until it is cleaned up.
#[derive(Default)]
struct Users {
    nodes: Vec<NodeId>,
    /// How often it was read, which can be twice per node: in `prepare` and in `validate`.
    count: usize,
}

impl Users {
    /// `reads` tells how often the inputs that are stored for a node contain this. Those of the new node are not
    /// stored yet.
    fn add(&mut self, node: NodeId, reads: impl Fn(NodeId) -> [bool; 2]) {
        if self.nodes.len() > 2 * self.count + 64 {
            let mut seen = HashSet::new();
            self.count = 0;
            self.nodes.retain(|node| {
                let reads = reads(*node).into_iter().filter(|read| *read).count();
                let stays = reads > 0 && seen.insert(*node);
                if stays {
                    self.count += reads;
                }
                stays
            });
        }
        self.nodes.push(node);
        self.count += 1;
    }
}

struct ResourceUsers {
    key: ResourceKey,
    /// As of the last look for changes.
    version: Option<ResourceVersion>,
    users: Users,
}

/// What views see of a texture: width, height and resolution. `None` if it is gone.
type Layout = Option<(u32, u32, f32)>;

struct TextureUsers {
    /// As of the last look for changes.
    layout: Layout,
    users: Users,
    /// Those of [`SpriteTextures`] with this source. All of them count.
    for_sprites: Vec<SpriteTextureId>,
}

impl TextureUsers {
    fn new(textures: &TextureLibrary, id: TextureId) -> Self {
        Self {
            layout: layout(textures, id),
            users: Users::default(),
            for_sprites: Vec::new(),
        }
    }
}

fn layout(textures: &TextureLibrary, id: TextureId) -> Layout {
    let descriptor = textures.get(id)?.descriptor();
    Some((descriptor.width, descriptor.height, descriptor.resolution))
}

/// Knows which views depend on which resources and textures, so that a change does not have to look at all nodes.
pub(super) struct Dependencies {
    resources: Vec<ResourceUsers>,
    textures: HashMap<TextureId, TextureUsers>,
    sprite_textures: SpriteTextures,
    layouts: Revision,
}

impl Dependencies {
    pub fn new(textures: &TextureLibrary) -> Self {
        Self {
            resources: Vec::new(),
            textures: HashMap::new(),
            sprite_textures: SpriteTextures::default(),
            layouts: textures.layout_revision(),
        }
    }

    #[cfg(test)]
    pub fn notes(&self) -> usize {
        let users = self.textures.values();
        users.map(|users| users.for_sprites.len()).sum()
    }

    pub fn add_resource(
        &mut self,
        key: ResourceKey,
        node: NodeId,
        nodes: &SlotMap<NodeId, Node>,
        resources: &Resources,
    ) {
        let position = self.resources.iter().position(|entry| entry.key == key);
        let position = position.unwrap_or_else(|| {
            self.resources.push(ResourceUsers {
                key,
                version: resources.version(key),
                users: Users::default(),
            });
            self.resources.len() - 1
        });
        self.resources[position].users.add(node, |node| {
            nodes
                .get(node)
                .map_or([false; 2], |node| node.inputs.contain_resource(&key))
        });
    }

    pub fn add_texture(
        &mut self,
        id: TextureId,
        node: NodeId,
        nodes: &SlotMap<NodeId, Node>,
        textures: &TextureLibrary,
    ) {
        let entry = match self.textures.entry(id) {
            Entry::Occupied(entry) => entry.into_mut(),
            Entry::Vacant(entry) => entry.insert(TextureUsers::new(textures, id)),
        };
        entry.users.add(node, |node| {
            nodes
                .get(node)
                .map_or([false; 2], |node| node.inputs.contain_texture(id))
        });
    }

    /// The inputs of a view do not count any more.
    pub fn release(&mut self, inputs: &Inputs, nodes: &mut SlotMap<NodeId, Node>) {
        inputs.for_each(
            |key| {
                let mut entries = self.resources.iter_mut();
                if let Some(entry) = entries.find(|entry| entry.key == *key) {
                    entry.users.count = entry.users.count.saturating_sub(1);
                }
            },
            |id| {
                if let Some(entry) = self.textures.get_mut(&id) {
                    entry.users.count = entry.users.count.saturating_sub(1);
                    if entry.users.count == 0 && entry.for_sprites.is_empty() {
                        self.textures.remove(&id);
                    }
                }
            },
        );
        if let Inputs::Sprite(input) = inputs {
            self.sprite_textures.remove_sprite(*input, nodes);
        }
    }

    /// Finds what a sprite needs to know about its texture. `current` is what it has at present.
    pub fn sprite_texture(
        &mut self,
        texture: &Texture,
        current: Option<SpriteTextureId>,
        textures: &TextureLibrary,
    ) -> SpriteTextureId {
        let (id, is_new) = self.sprite_textures.find(texture, current, textures);
        if textures.layout_revision() != self.layouts || self.sprite_textures.have_changes() {
            // A view that ran before may have changed this texture.
            self.sprite_textures.refresh(id, textures);
        }
        if is_new && textures.contains(texture.source()) {
            let source = texture.source();
            let users = self.textures.entry(source);
            let users = users.or_insert_with(|| TextureUsers::new(textures, source));
            let list = &mut users.for_sprites;
            // Waiting until the list has doubled keeps the average cost constant.
            if list.len() == list.capacity() {
                list.retain(|id| self.sprite_textures.contains(*id));
                list.reserve(list.len() + 1);
            }
            list.push(id);
        }
        id
    }

    /// Where a sprite with this texture draws what. `None` if the source is gone.
    pub fn sprite_layout(&self, id: SpriteTextureId) -> Option<&TextureLayout> {
        self.sprite_textures.layout(id)
    }

    pub fn add_sprite(&mut self, id: SpriteTextureId, node: NodeId) -> SpriteInput {
        self.sprite_textures.add_sprite(id, node)
    }

    /// Finds the nodes whose views have read something that changed since the last time, and forgets textures that
    /// are gone. The flags are those that do not hold any more.
    pub fn collect(
        &mut self,
        nodes: &mut SlotMap<NodeId, Node>,
        resources: &Resources,
        textures: &TextureLibrary,
        found: &mut Vec<NodeId>,
    ) {
        for entry in &mut self.resources {
            let version = resources.version(entry.key);
            if entry.version != version {
                entry.version = version;
                for &id in &entry.users.nodes {
                    let node = nodes.get(id);
                    let read = node.map(|node| node.inputs.contain_resource(&entry.key));
                    mark(nodes, id, read, found);
                }
            }
        }
        for id in self.sprite_textures.take_changes() {
            for &node in self.sprite_textures.refresh(id, textures) {
                mark(nodes, node, Some([true, false]), found);
            }
        }
        let changed: Vec<TextureId> = match textures.pending_layouts(self.layouts) {
            Pending::Nothing => return,
            Pending::Parts(parts) => parts.iter().map(|(_, id)| *id).collect(),
            Pending::Everything => self.textures.keys().copied().collect(),
        };
        self.layouts = textures.layout_revision();
        for id in changed {
            let Some(entry) = self.textures.get_mut(&id) else {
                continue;
            };
            let layout = layout(textures, id);
            if entry.layout == layout {
                continue;
            }
            entry.layout = layout;
            let is_gone = layout.is_none();
            for &node in &entry.users.nodes {
                let read = nodes.get(node).map(|node| node.inputs.contain_texture(id));
                mark(nodes, node, read, found);
                if is_gone && let Some(node) = nodes.get_mut(node) {
                    node.inputs.forget_texture(id);
                }
            }
            for &id in &entry.for_sprites {
                for &node in self.sprite_textures.refresh(id, textures) {
                    mark(nodes, node, Some([true, false]), found);
                }
            }
            if is_gone {
                self.textures.remove(&id);
            }
        }
    }

    /// The names of resources that changed since the last look.
    pub fn late_resources<'a>(
        &'a self,
        resources: &'a Resources,
    ) -> impl Iterator<Item = &'static str> + 'a {
        let entries = self.resources.iter();
        let late = entries.filter(|entry| resources.version(entry.key) != entry.version);
        late.map(|entry| entry.key.name())
    }

    /// Whether a view has looked at a texture that got another size or frame since the last look, or is gone.
    pub fn has_late_textures(&mut self, textures: &TextureLibrary) -> bool {
        if self.sprite_textures.have_shown_changes(textures) {
            return true;
        }
        let is_late = |id: &TextureId| {
            let entry = self.textures.get(id);
            entry.is_some_and(|entry| entry.layout != layout(textures, *id))
        };
        match textures.pending_layouts(self.layouts) {
            Pending::Nothing => false,
            Pending::Parts(parts) => parts.iter().any(|(_, id)| is_late(id)),
            Pending::Everything => self.textures.keys().any(is_late),
        }
    }

    /// Whether there is anything to collect.
    pub fn have_changes(&self, resources: &Resources, textures: &TextureLibrary) -> bool {
        textures.layout_revision() != self.layouts
            || self.sprite_textures.have_changes()
            || self.late_resources(resources).next().is_some()
    }
}

fn mark(
    nodes: &mut SlotMap<NodeId, Node>,
    id: NodeId,
    read: Option<[bool; 2]>,
    found: &mut Vec<NodeId>,
) {
    let Some(([prepare, validate], node)) = read.zip(nodes.get_mut(id)) else {
        return;
    };
    let mut flags = Flags::empty();
    flags.set(Flags::PREPARED, prepare);
    flags.set(Flags::VALIDATED, validate);
    if node.flags.intersects(flags) {
        node.flags.remove(flags);
        found.push(id);
    }
}

impl Inputs {
    /// Whether it was read in `prepare` and in `validate`.
    fn contain_resource(&self, key: &ResourceKey) -> [bool; 2] {
        match self {
            Self::Many(inputs) => {
                [&inputs.prepare, &inputs.validate].map(|inputs| inputs.resources.contains(key))
            }
            _ => [false; 2],
        }
    }

    fn contain_texture(&self, id: TextureId) -> [bool; 2] {
        match self {
            Self::None | Self::Sprite(_) => [false; 2],
            Self::Texture(texture) => [*texture == id, false],
            Self::Many(inputs) => {
                [&inputs.prepare, &inputs.validate].map(|inputs| inputs.textures.contains(&id))
            }
        }
    }

    fn forget_texture(&mut self, id: TextureId) {
        match self {
            Self::Texture(texture) if *texture == id => *self = Self::None,
            Self::Many(inputs) => {
                inputs.prepare.textures.retain(|texture| *texture != id);
                inputs.validate.textures.retain(|texture| *texture != id);
            }
            _ => {}
        }
    }

    fn for_each(&self, mut resource: impl FnMut(&ResourceKey), mut texture: impl FnMut(TextureId)) {
        match self {
            Self::None | Self::Sprite(_) => {}
            Self::Texture(id) => texture(*id),
            Self::Many(inputs) => {
                for ViewInputs {
                    resources,
                    textures,
                    ..
                } in [&inputs.prepare, &inputs.validate]
                {
                    resources.iter().for_each(&mut resource);
                    textures.iter().copied().for_each(&mut texture);
                }
            }
        }
    }
}

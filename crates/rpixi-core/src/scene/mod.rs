//! The scene graph: a tree of nodes that views turn into drawing instructions.

mod bounds;
mod children;
mod dependencies;
mod emit;
mod frame;
mod layer;
mod lifecycle;
mod masks;
mod node;
mod portals;
mod properties;
mod query;
mod sections;
mod sort;
mod space;
mod sprite;
mod sprite_textures;
#[cfg(test)]
mod tests;
mod tree;

use std::collections::HashMap;

use slotmap::SlotMap;

pub use self::layer::{LayerOrder, RenderLayer};
pub use self::lifecycle::{NodeEvent, NodeEventHandler, NodeEventKind, NodeListenerId};
pub use self::sprite::Sprite;
pub use self::tree::{MAX_DEPTH, MAX_NESTED};

use self::dependencies::Dependencies;
use self::emit::Place;
use self::frame::CurrentFrame;
use self::masks::Hidden;
use self::node::Node;
use self::space::Spaces;
use crate::interface::{
    ChangeQueue, FrameReport, NodeId, RenderGroups, Resources, SceneError, TextureLibrary,
    ViewInputs,
};

/// A change of a list of children that is not possible. The scene stays as it was.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum ChildError {
    #[error(transparent)]
    Scene(#[from] SceneError),
    #[error("there is no index {index} with {count} children")]
    Index { index: usize, count: usize },
    #[error("{0:?} is not a child of the node, or was given twice")]
    NotAChild(NodeId),
}

/// All nodes of an application, and the instructions for drawing them.
///
/// Changes only take note of what has to be done. [`Scene::update`] does it, and what did not change costs nothing.
pub struct Scene {
    pub textures: TextureLibrary,
    pub resources: Resources,

    nodes: SlotMap<NodeId, Node>,
    groups: RenderGroups,
    spaces: Spaces,
    /// Where nodes are drawn besides their own place.
    copies: HashMap<NodeId, Vec<Place>>,

    queue: ChangeQueue,
    dependencies: Dependencies,
    /// What views reported outside of frames.
    pending: FrameReport,
    /// Memory for what a view reads.
    read: ViewInputs,

    /// The last frame.
    frame: Option<CurrentFrame>,
    root: Option<NodeId>,
    resolution: f32,
    /// Counts the frames that had something to do.
    run: u64,
    /// Whether anything changed since the last frame.
    work: bool,
    root_changed: bool,

    /// Counts the changes of the tree and of the spaces.
    tree_revision: u64,
    /// For what root and tree `below_root` was found.
    spaces_of: Option<(NodeId, u64)>,
    /// Spaces that can be shown in the current frame, starting with the one of the root. Those around others come
    /// first, those of masks without a parent last.
    below_root: Vec<u32>,
    /// Something was shown or hidden, so masks and layers have to be looked at.
    reach_changed: bool,
    reach_revision: u64,
    /// The `reach_revision` that masks and layers know.
    portals_seen: u64,
    /// Whether some render group is drawn in several places.
    has_inlined: bool,
    /// Sprites that are used as masks although they are not drawn.
    hidden_masks: HashMap<NodeId, Hidden>,

    // Nodes that wait for something in the next frame.
    restructured: Vec<NodeId>,
    unsorted: Vec<NodeId>,
    with_gaps: Vec<NodeId>,
    remeasured: Vec<NodeId>,
    /// Sprites that may have to be scaled for another texture.
    unfitted: Vec<NodeId>,

    // Nodes that every frame may have to look at. They can be outdated or contain a node twice until they are
    // cleaned up.
    masked_nodes: Vec<NodeId>,
    layered_nodes: Vec<NodeId>,
    /// Those of `masked_nodes` whose masks are sprites that are not drawn.
    unseen_masks: Vec<NodeId>,
    layers: Vec<NodeId>,
    readers: Vec<NodeId>,
    /// Nodes with filters that follow other nodes.
    following: Vec<NodeId>,
    callbacks: Vec<NodeId>,
    lists_outdated: bool,

    callback_revision: u64,
    /// The callbacks of a root in the order of the tree, for a revision of the tree and one of the callbacks.
    ordered_callbacks: Option<(NodeId, (u64, u64), Vec<NodeId>)>,
    in_callbacks: bool,
    listening_nodes: usize,
    last_listener: u64,

    /// Whether any view that may place its children has or had some.
    nests_views: bool,
    warned_of_children: bool,
    /// Whether the heights of all nodes are as small as possible.
    heights_exact: bool,

    /// Memory for walks through the tree.
    stack: Vec<NodeId>,
    todo: Vec<NodeId>,
}

impl Default for Scene {
    fn default() -> Self {
        let textures = TextureLibrary::default();
        Self {
            dependencies: Dependencies::new(&textures),
            textures,
            resources: Resources::default(),
            nodes: SlotMap::default(),
            groups: RenderGroups::default(),
            spaces: Spaces::default(),
            copies: HashMap::new(),
            queue: ChangeQueue::default(),
            pending: FrameReport::default(),
            read: ViewInputs::default(),
            frame: None,
            root: None,
            resolution: 1.0,
            run: 0,
            work: true,
            root_changed: false,
            tree_revision: 0,
            spaces_of: None,
            below_root: Vec::new(),
            reach_changed: true,
            reach_revision: 0,
            portals_seen: 0,
            has_inlined: false,
            hidden_masks: HashMap::new(),
            restructured: Vec::new(),
            unsorted: Vec::new(),
            with_gaps: Vec::new(),
            remeasured: Vec::new(),
            unfitted: Vec::new(),
            masked_nodes: Vec::new(),
            unseen_masks: Vec::new(),
            layered_nodes: Vec::new(),
            layers: Vec::new(),
            readers: Vec::new(),
            following: Vec::new(),
            callbacks: Vec::new(),
            lists_outdated: false,
            callback_revision: 0,
            ordered_callbacks: None,
            in_callbacks: false,
            listening_nodes: 0,
            last_listener: 0,
            nests_views: false,
            warned_of_children: false,
            heights_exact: false,
            stack: Vec::new(),
            todo: Vec::new(),
        }
    }
}
